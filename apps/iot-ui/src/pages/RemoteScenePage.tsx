import { useEffect, useRef, useState } from 'react';
import { Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { RemoteScreenShell } from '../components/RemoteScreenShell';
import { RemoteViewport } from '../components/RemoteViewport';
import { useRemotePointer } from '../components/useRemotePointer';
import { useRemoteChannel } from '../remoteChannel';
import {
  CAP_SCENE,
  decodeResourceChunk,
  decodeSnapshotChunk,
  remoteGenerationKey,
} from '../remoteProtocol';
import { requestRemoteWindow } from '../remoteWindow';
import { SceneRenderer, type RenderedFrame } from '../sceneWasm';

const DEFAULT_WIDTH = 320;
const DEFAULT_HEIGHT = 240;

interface ChunkAssembly<Meta> {
  meta: Meta;
  count: number;
  parts: Array<Uint8Array | undefined>;
  received: number;
}

type ChunkResult<Meta> =
  | { status: 'pending'; assembly: ChunkAssembly<Meta> }
  | { status: 'complete'; meta: Meta; bytes: Uint8Array }
  | { status: 'mismatch' };

interface ResourceMeta {
  hash: number;
  kind: number;
  width: number;
  height: number;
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

function pushChunk<Meta>(
  current: ChunkAssembly<Meta> | null,
  meta: Meta,
  sameMeta: (left: Meta, right: Meta) => boolean,
  chunk: { index: number; count: number; bytes: Uint8Array },
): ChunkResult<Meta> {
  let assembly = current;
  if (!assembly || chunk.index === 0 || !sameMeta(assembly.meta, meta)) {
    assembly = {
      meta,
      count: chunk.count,
      parts: new Array<Uint8Array | undefined>(chunk.count),
      received: 0,
    };
  }
  if (chunk.count !== assembly.count || chunk.index >= assembly.count) {
    return { status: 'mismatch' };
  }
  if (!assembly.parts[chunk.index]) {
    assembly.parts[chunk.index] = chunk.bytes;
    assembly.received += 1;
  }
  if (assembly.received < assembly.count) {
    return { status: 'pending', assembly };
  }
  const bytes = concatParts(assembly.parts);
  return bytes ? { status: 'complete', meta: assembly.meta, bytes } : { status: 'mismatch' };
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
  const snapshotRef = useRef<ChunkAssembly<'baseline' | 'patch'> | null>(null);
  const resourceRef = useRef<ChunkAssembly<ResourceMeta> | null>(null);
  const frameRef = useRef<RenderedFrame | null>(null);
  const sizeRef = useRef({ width: DEFAULT_WIDTH, height: DEFAULT_HEIGHT });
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
        const result = pushChunk(
          snapshotRef.current,
          frame.type,
          (left, right) => left === right,
          chunk,
        );
        snapshotRef.current = result.status === 'pending' ? result.assembly : null;
        if (result.status === 'mismatch') {
          setDecodeError('scene-chunk-mismatch');
          return;
        }
        if (result.status === 'pending') {
          return;
        }
        try {
          const renderer = await ensureRenderer();
          if (!renderer.apply(result.bytes)) {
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
        const meta: ResourceMeta = {
          hash: chunk.hash,
          kind: chunk.kind,
          width: chunk.width,
          height: chunk.height,
        };
        const result = pushChunk(
          resourceRef.current,
          meta,
          (left, right) =>
            left.hash === right.hash &&
            left.kind === right.kind &&
            left.width === right.width &&
            left.height === right.height,
          chunk,
        );
        resourceRef.current = result.status === 'pending' ? result.assembly : null;
        if (result.status === 'mismatch') {
          setDecodeError('invalid-resource');
          return;
        }
        if (result.status === 'pending') {
          return;
        }
        try {
          const renderer = await ensureRenderer();
          if (
            !renderer.setResource(
              result.meta.hash,
              result.meta.kind,
              result.meta.width,
              result.meta.height,
              result.bytes,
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

  const pointer = useRemotePointer<HTMLCanvasElement>(
    channel,
    () => sizeRef.current,
    `${remoteGenerationKey(channel.generations)}:${channel.session}`,
  );

  const openWindow = () => requestRemoteWindow(entry.id, 'scene', onOpenWindow);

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
            {...pointer(display.interactive)}
          />
        )}
      </RemoteViewport>
      <Text size="xs" c="dimmed">
        {t('remote.scene.hint')}
      </Text>
    </RemoteScreenShell>
  );
}
