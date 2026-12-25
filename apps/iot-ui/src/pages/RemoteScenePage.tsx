import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { RemoteScreenShell } from '../components/RemoteScreenShell';
import { useRemoteChannel } from '../remoteChannel';
import { decodeJpegImage, imageDataToCanvas, toDevicePoint } from '../remoteImage';
import {
  CAP_BITMAP_FALLBACK,
  CAP_GLYPH_REF,
  CAP_SCENE,
  argbToCss,
  decodeJpegKeyframe,
  decodeResourceFrame,
  decodeScenePatch,
  decodeUtf8,
  rgb565ToRgba,
  type DrawOp,
  type PointerPhase,
  type SceneNode,
  type ScenePatch,
  type SceneResource,
  type TextRun,
} from '../remoteProtocol';
import { openRemoteWindow } from '../remoteWindow';

interface SceneState {
  nodes: Map<number, SceneNode>;
  resources: Map<number, SceneResource>;
  images: Map<number, CanvasImageSource>;
  pendingBytes: Map<number, Uint8Array>;
}

const MAX_NODES = 4096;
const MAX_RESOURCE_IMAGES = 64;
const MAX_PENDING_BYTES = 64;
const DEFAULT_WIDTH = 320;
const DEFAULT_HEIGHT = 240;

function trimMap<K, V>(map: Map<K, V>, limit: number) {
  while (map.size > limit) {
    const first = map.keys().next();
    if (first.done) {
      break;
    }
    map.delete(first.value);
  }
}

async function decodeResourceImage(
  resource: SceneResource,
  bytes: Uint8Array,
): Promise<CanvasImageSource | null> {
  if (bytes[0] === 0xff && bytes[1] === 0xd8) {
    if (!decodeJpegKeyframe(bytes)) {
      return null;
    }
    const image = await decodeJpegImage(bytes);
    return image ? imageDataToCanvas(image) : null;
  }
  if (resource.kind !== 2 && resource.kind !== 3) {
    return null;
  }
  const width = resource.width;
  const height = resource.height;
  if (width <= 0 || height <= 0 || bytes.length < width * height * 2) {
    return null;
  }
  if (typeof ImageData === 'undefined') {
    return null;
  }
  const rgba = rgb565ToRgba(bytes.subarray(0, width * height * 2), width, height);
  return imageDataToCanvas(new ImageData(rgba, width, height));
}

/** Form 4: display lists, text runs, incrementally patched nodes and bitmap fallback resources. */
export function RemoteScenePage({
  entry,
  screenId = 0,
  onOpenWindow,
}: {
  entry: DeviceEntry;
  screenId?: number;
  onOpenWindow?: () => void;
}) {
  const { t } = useTranslation();
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const stateRef = useRef<SceneState>({
    nodes: new Map(),
    resources: new Map(),
    images: new Map(),
    pendingBytes: new Map(),
  });
  const sizeRef = useRef({ width: DEFAULT_WIDTH, height: DEFAULT_HEIGHT });
  const hasSceneRef = useRef(false);
  const activePointerRef = useRef<number | null>(null);
  const [decodeError, setDecodeError] = useState<string | null>(null);

  const drawText = (context: CanvasRenderingContext2D, rect: SceneNode['rect'], run: TextRun) => {
    const text = decodeUtf8(run.bytes);
    if (!text) {
      return;
    }
    context.save();
    context.fillStyle = argbToCss(run.color);
    const size = Math.max(1, run.size_px);
    context.font = `${size}px sans-serif`;
    context.textBaseline = 'top';
    context.fillText(text, rect.x, rect.y);
    context.restore();
  };

  const drawImageResource = (
    context: CanvasRenderingContext2D,
    resourceHash: number,
    rect: SceneNode['rect'],
  ) => {
    const image = stateRef.current.images.get(resourceHash);
    if (image) {
      try {
        context.drawImage(image, rect.x, rect.y, rect.w, rect.h);
        return;
      } catch {
        // Fall through to the visible placeholder when an image cannot be drawn.
      }
    }
    context.save();
    context.strokeStyle = 'rgba(148, 163, 184, 0.55)';
    context.lineWidth = 1;
    context.strokeRect(rect.x + 0.5, rect.y + 0.5, Math.max(0, rect.w - 1), Math.max(0, rect.h - 1));
    context.restore();
  };

  const drawOps = (context: CanvasRenderingContext2D, ops: DrawOp[]) => {
    context.save();
    for (const op of ops) {
      switch (op.op) {
        case 'fillRect':
          context.fillStyle = argbToCss(op.color);
          context.fillRect(op.rect.x, op.rect.y, op.rect.w, op.rect.h);
          break;
        case 'strokeRect':
          context.strokeStyle = argbToCss(op.color);
          context.lineWidth = Math.max(1, op.width);
          context.strokeRect(op.rect.x, op.rect.y, op.rect.w, op.rect.h);
          break;
        case 'clip':
          context.beginPath();
          context.rect(op.rect.x, op.rect.y, op.rect.w, op.rect.h);
          context.clip();
          break;
        case 'resetClip':
          context.restore();
          context.save();
          break;
        case 'image':
          drawImageResource(context, op.resource, op.rect);
          break;
        case 'text':
          drawText(context, op.rect, op.run);
          break;
      }
    }
    context.restore();
  };

  const paintScene = () => {
    const canvas = canvasRef.current;
    if (!canvas) {
      return;
    }
    const state = stateRef.current;
    if (!hasSceneRef.current) {
      return;
    }
    let maxX = 0;
    let maxY = 0;
    for (const node of state.nodes.values()) {
      maxX = Math.max(maxX, node.rect.x + node.rect.w);
      maxY = Math.max(maxY, node.rect.y + node.rect.h);
    }
    const width = Math.max(1, Math.min(4096, Math.ceil(maxX) || DEFAULT_WIDTH));
    const height = Math.max(1, Math.min(4096, Math.ceil(maxY) || DEFAULT_HEIGHT));
    sizeRef.current = { width, height };
    if (canvas.width !== width) {
      canvas.width = width;
    }
    if (canvas.height !== height) {
      canvas.height = height;
    }
    const context = canvas.getContext('2d');
    if (!context) {
      return;
    }
    context.clearRect(0, 0, width, height);
    const childIds = new Set<number>();
    for (const node of state.nodes.values()) {
      if (node.kind.kind === 'group') {
        for (const child of node.kind.children) {
          childIds.add(child);
        }
      }
    }
    const roots = [...state.nodes.values()]
      .filter((node) => !childIds.has(node.id))
      .sort((a, b) => a.id - b.id);
    const ordered = roots.length > 0 ? roots : [...state.nodes.values()].sort((a, b) => a.id - b.id);
    const visited = new Set<number>();
    const renderNode = (node: SceneNode, depth: number) => {
      if (depth > 64 || visited.has(node.id)) {
        return;
      }
      visited.add(node.id);
      switch (node.kind.kind) {
        case 'group':
          for (const childId of node.kind.children) {
            const child = state.nodes.get(childId);
            if (child) {
              renderNode(child, depth + 1);
            }
          }
          break;
        case 'displayList':
          drawOps(context, node.kind.ops);
          break;
        case 'text':
          drawText(context, node.rect, node.kind.run);
          break;
        case 'image':
          drawImageResource(context, node.kind.resource, node.rect);
          break;
        case 'bitmap':
          drawImageResource(context, node.kind.resource, node.rect);
          break;
      }
    };
    for (const node of ordered) {
      renderNode(node, 0);
    }
  };

  const channel = useRemoteChannel({
    form: 'scene',
    entry,
    screenId,
    capabilities: CAP_SCENE | CAP_GLYPH_REF | CAP_BITMAP_FALLBACK,
    onReady: () => {
      const state = stateRef.current;
      state.nodes.clear();
      state.resources.clear();
      state.images.clear();
      state.pendingBytes.clear();
      hasSceneRef.current = false;
      activePointerRef.current = null;
      setDecodeError(null);
      const canvas = canvasRef.current;
      const context = canvas?.getContext('2d');
      if (canvas && context) {
        context.clearRect(0, 0, canvas.width, canvas.height);
      }
    },
    onFrame: async (frame) => {
      const state = stateRef.current;
      if (frame.type === 'baseline' || frame.type === 'patch') {
        const patch: ScenePatch | null = decodeScenePatch(frame.payload);
        if (!patch) {
          setDecodeError('invalid-scene');
          return;
        }
        if (patch.full) {
          state.nodes.clear();
        }
        for (const id of patch.removed) {
          state.nodes.delete(id);
        }
        for (const node of patch.nodes) {
          state.nodes.set(node.id, node);
        }
        trimMap(state.nodes, MAX_NODES);
        for (const resource of patch.resources) {
          state.resources.set(resource.hash, resource);
          trimMap(state.resources, MAX_RESOURCE_IMAGES * 2);
          const pending = state.pendingBytes.get(resource.hash);
          if (pending) {
            state.pendingBytes.delete(resource.hash);
            const image = await decodeResourceImage(resource, pending);
            if (image) {
              state.images.set(resource.hash, image);
              trimMap(state.images, MAX_RESOURCE_IMAGES);
            }
          }
        }
        hasSceneRef.current = true;
        setDecodeError(null);
        paintScene();
        return;
      }
      if (frame.type === 'resource') {
        const blob = decodeResourceFrame(frame.payload);
        if (!blob) {
          setDecodeError('invalid-resource');
          return;
        }
        const resource = state.resources.get(blob.hash);
        if (!resource) {
          state.pendingBytes.set(blob.hash, blob.bytes);
          trimMap(state.pendingBytes, MAX_PENDING_BYTES);
          return;
        }
        const image = await decodeResourceImage(resource, blob.bytes);
        if (!image) {
          setDecodeError('invalid-resource');
          return;
        }
        state.images.set(blob.hash, image);
        trimMap(state.images, MAX_RESOURCE_IMAGES);
        setDecodeError(null);
        paintScene();
      }
    },
  });

  useEffect(() => {
    paintScene();
    // The first scene chunk may arrive before the canvas is committed.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const pointer = (event: ReactPointerEvent<HTMLCanvasElement>, phase: PointerPhase) => {
    const canvas = canvasRef.current;
    if (!canvas) {
      return;
    }
    const { width, height } = sizeRef.current;
    const point = toDevicePoint(
      event.clientX,
      event.clientY,
      canvas.getBoundingClientRect(),
      width,
      height,
    );
    channel.sendPointer(point.x, point.y, phase, event.pointerId);
  };

  const onPointerDown = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    activePointerRef.current = event.pointerId;
    if (typeof event.currentTarget.setPointerCapture === 'function') {
      try {
        event.currentTarget.setPointerCapture(event.pointerId);
      } catch {
        // Capture is optional; pointerup still reaches the canvas normally.
      }
    }
    pointer(event, 'down');
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    if (activePointerRef.current === event.pointerId) {
      pointer(event, 'move');
    }
  };

  const finishPointer = (event: ReactPointerEvent<HTMLCanvasElement>, phase: PointerPhase) => {
    if (activePointerRef.current !== event.pointerId) {
      return;
    }
    activePointerRef.current = null;
    pointer(event, phase);
  };

  const openWindow = () => {
    if (onOpenWindow) {
      onOpenWindow();
      return;
    }
    void openRemoteWindow(entry.id, 'scene');
  };

  return (
    <RemoteScreenShell
      title={t('remote.scene.title')}
      description={t('remote.scene.description')}
      channel={channel}
      localError={decodeError ? t(`remote.errors.${decodeError}`) : null}
      onOpenWindow={openWindow}
    >
      <div className="remote-viewport remote-scene-viewport">
        <canvas
          ref={canvasRef}
          width={DEFAULT_WIDTH}
          height={DEFAULT_HEIGHT}
          className="remote-canvas remote-scene-canvas"
          aria-label={t('remote.scene.canvas')}
          data-testid="remote-scene-canvas"
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={(event) => finishPointer(event, 'up')}
          onPointerCancel={(event) => finishPointer(event, 'cancel')}
        />
      </div>
      <Text size="xs" c="dimmed">
        {t('remote.scene.hint')}
      </Text>
    </RemoteScreenShell>
  );
}
