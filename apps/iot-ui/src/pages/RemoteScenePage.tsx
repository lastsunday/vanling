import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { RemoteScreenShell } from '../components/RemoteScreenShell';
import { RemoteViewport } from '../components/RemoteViewport';
import { useRemoteChannel } from '../remoteChannel';
import { toDevicePoint } from '../remoteImage';
import {
  CAP_SCENE,
  decodeResourceChunk,
  decodeSnapshotChunk,
  type PointerPhase,
} from '../remoteProtocol';
import { openRemoteWindow } from '../remoteWindow';
import { SceneRenderer, type RenderedFrame } from '../sceneWasm';

const DEFAULT_WIDTH = 320;
const DEFAULT_HEIGHT = 240;

interface SnapshotAssembly {
  kind: 'baseline' | 'patch';
  count: number;
  parts: Array<Uint8Array | undefined>;
  received: number;
}

interface ResourceAssembly {
  hash: number;
  kind: number;
  width: number;
  height: number;
  count: number;
  parts: Array<Uint8Array | undefined>;
  received: number;
}

function concatParts(parts: Array<Uint8Array | undefined>): Uint8Array | null {
  const total = parts.reduce((sum, part) => sum + (part?.length ?? 0), 0);
  const out = new Uint8Array(total);
  let at = 0;
  for (const part of parts) {
    if (!part) {
      return null;
    }
    out.set(part, at);
    at += part.length;
  }
  return out;
}

/** Form 4: shared snapshot baseline/delta chunks rasterised by the shared WASM UI renderer. */
export function RemoteScenePage({
  entry,
  screenId = 0,
  onOpenWindow,
  compact = false,
}: {
  entry: DeviceEntry;
  screenId?: number;
  onOpenWindow?: () => void;
  compact?: boolean;
}) {
  const { t } = useTranslation();
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const rendererRef = useRef<SceneRenderer | null>(null);
  const initRef = useRef<Promise<SceneRenderer> | null>(null);
  const initTokenRef = useRef(0);
  const snapshotRef = useRef<SnapshotAssembly | null>(null);
  const resourceRef = useRef<ResourceAssembly | null>(null);
  const frameRef = useRef<RenderedFrame | null>(null);
  const sizeRef = useRef({ width: DEFAULT_WIDTH, height: DEFAULT_HEIGHT });
  const activePointerRef = useRef<number | null>(null);
  const disposedRef = useRef(false);
  const [decodeError, setDecodeError] = useState<string | null>(null);
  const [naturalSize, setNaturalSize] = useState({ width: DEFAULT_WIDTH, height: DEFAULT_HEIGHT });

  const presentFrame = (frame: RenderedFrame) => {
    frameRef.current = frame;
    sizeRef.current = { width: frame.width, height: frame.height };
    setNaturalSize((current) =>
      current.width === frame.width && current.height === frame.height
        ? current
        : { width: frame.width, height: frame.height },
    );
    const canvas = canvasRef.current;
    if (!canvas) {
      return;
    }
    if (canvas.width !== frame.width) {
      canvas.width = frame.width;
    }
    if (canvas.height !== frame.height) {
      canvas.height = frame.height;
    }
    const context = canvas.getContext('2d');
    if (!context) {
      return;
    }
    const image = new ImageData(frame.pixels, frame.width, frame.height);
    context.putImageData(image, 0, 0);
  };

  const resetRenderer = () => {
    const token = ++initTokenRef.current;
    rendererRef.current?.destroy();
    rendererRef.current = null;
    initRef.current = SceneRenderer.create(DEFAULT_WIDTH, DEFAULT_HEIGHT).then((renderer) => {
      if (disposedRef.current || token !== initTokenRef.current) {
        renderer.destroy();
        throw new Error('scene renderer superseded');
      }
      rendererRef.current = renderer;
      return renderer;
    });
    initRef.current.catch(() => {
      if (!disposedRef.current && token === initTokenRef.current) {
        setDecodeError('wasm-unavailable');
      }
    });
  };

  const ensureRenderer = async (): Promise<SceneRenderer> => {
    if (rendererRef.current) {
      return rendererRef.current;
    }
    if (!initRef.current) {
      resetRenderer();
    }
    return initRef.current!;
  };

  const renderAndPresent = (renderer: SceneRenderer) => {
    const frame = renderer.render();
    if (frame) {
      presentFrame(frame);
    }
  };

  const channel = useRemoteChannel({
    form: 'scene',
    entry,
    screenId,
    capabilities: CAP_SCENE,
    onReady: () => {
      snapshotRef.current = null;
      resourceRef.current = null;
      frameRef.current = null;
      sizeRef.current = { width: DEFAULT_WIDTH, height: DEFAULT_HEIGHT };
      activePointerRef.current = null;
      setDecodeError(null);
      setNaturalSize({ width: DEFAULT_WIDTH, height: DEFAULT_HEIGHT });
      const canvas = canvasRef.current;
      if (canvas) {
        canvas.width = DEFAULT_WIDTH;
        canvas.height = DEFAULT_HEIGHT;
      }
      resetRenderer();
    },
    onFrame: async (frame) => {
      if (frame.type === 'baseline' || frame.type === 'patch') {
        const chunk = decodeSnapshotChunk(frame.payload);
        if (!chunk) {
          setDecodeError('scene-chunk-invalid');
          return;
        }
        let assembly = snapshotRef.current;
        if (!assembly || assembly.kind !== frame.type || chunk.index === 0) {
          assembly = {
            kind: frame.type,
            count: chunk.count,
            parts: new Array<Uint8Array | undefined>(chunk.count),
            received: 0,
          };
          snapshotRef.current = assembly;
        }
        if (chunk.count !== assembly.count || assembly.parts[chunk.index]) {
          if (chunk.count !== assembly.count || chunk.index >= assembly.count) {
            snapshotRef.current = null;
            setDecodeError('scene-chunk-mismatch');
            return;
          }
        } else {
          assembly.parts[chunk.index] = chunk.bytes;
          assembly.received += 1;
        }
        if (assembly.received < assembly.count) {
          return;
        }
        snapshotRef.current = null;
        const update = concatParts(assembly.parts);
        if (!update) {
          setDecodeError('scene-assembly-invalid');
          return;
        }
        try {
          const renderer = await ensureRenderer();
          if (!renderer.apply(update)) {
            setDecodeError('invalid-scene');
            return;
          }
          setDecodeError(null);
          renderAndPresent(renderer);
        } catch {
          setDecodeError('wasm-unavailable');
        }
        return;
      }
      if (frame.type === 'resource') {
        const chunk = decodeResourceChunk(frame.payload);
        if (!chunk) {
          setDecodeError('invalid-resource');
          return;
        }
        let assembly = resourceRef.current;
        if (
          !assembly ||
          chunk.index === 0 ||
          assembly.hash !== chunk.hash ||
          assembly.kind !== chunk.kind ||
          assembly.width !== chunk.width ||
          assembly.height !== chunk.height ||
          assembly.count !== chunk.count
        ) {
          assembly = {
            hash: chunk.hash,
            kind: chunk.kind,
            width: chunk.width,
            height: chunk.height,
            count: chunk.count,
            parts: new Array<Uint8Array | undefined>(chunk.count),
            received: 0,
          };
          resourceRef.current = assembly;
        }
        if (chunk.count !== assembly.count || chunk.index >= assembly.count) {
          resourceRef.current = null;
          setDecodeError('invalid-resource');
          return;
        }
        if (!assembly.parts[chunk.index]) {
          assembly.parts[chunk.index] = chunk.bytes;
          assembly.received += 1;
        }
        if (assembly.received < assembly.count) {
          return;
        }
        resourceRef.current = null;
        const bytes = concatParts(assembly.parts);
        if (!bytes) {
          setDecodeError('invalid-resource');
          return;
        }
        try {
          const renderer = await ensureRenderer();
          if (
            !renderer.setResource(
              assembly.hash,
              assembly.kind,
              assembly.width,
              assembly.height,
              bytes,
            )
          ) {
            setDecodeError('invalid-resource');
            return;
          }
          setDecodeError(null);
          renderAndPresent(renderer);
        } catch {
          setDecodeError('wasm-unavailable');
        }
      }
    },
  });

  useEffect(() => {
    // React StrictMode runs setup -> cleanup -> setup; the second setup must revive the page.
    disposedRef.current = false;
    const frame = frameRef.current;
    if (frame) {
      presentFrame(frame);
    }
    return () => {
      disposedRef.current = true;
      initTokenRef.current += 1;
      rendererRef.current?.destroy();
      rendererRef.current = null;
    };
    // The first frame may arrive before the canvas is committed.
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
      compact={compact}
    >
      <RemoteViewport
        entryId={entry.id}
        form="scene"
        naturalWidth={naturalSize.width}
        naturalHeight={naturalSize.height}
      >
        {(display) => (
          <canvas
            ref={canvasRef}
            width={DEFAULT_WIDTH}
            height={DEFAULT_HEIGHT}
            className="remote-canvas remote-scene-canvas"
            aria-label={t('remote.scene.canvas')}
            data-testid="remote-scene-canvas"
            onPointerDown={(event) => {
              if (display.interactive) {
                onPointerDown(event);
              }
            }}
            onPointerMove={(event) => {
              if (display.interactive) {
                onPointerMove(event);
              }
            }}
            onPointerUp={(event) => {
              if (display.interactive) {
                finishPointer(event, 'up');
              } else {
                activePointerRef.current = null;
              }
            }}
            onPointerCancel={(event) => {
              if (display.interactive) {
                finishPointer(event, 'cancel');
              } else {
                activePointerRef.current = null;
              }
            }}
          />
        )}
      </RemoteViewport>
      <Text size="xs" c="dimmed">
        {t('remote.scene.hint')}
      </Text>
    </RemoteScreenShell>
  );
}
