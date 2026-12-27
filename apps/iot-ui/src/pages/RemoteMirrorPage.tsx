import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { RemoteScreenShell } from '../components/RemoteScreenShell';
import { RemoteViewport } from '../components/RemoteViewport';
import { useRemoteChannel } from '../remoteChannel';
import { decodeJpegImage, toDevicePoint } from '../remoteImage';
import {
  CAP_JPEG,
  CAP_MIRROR_CONFIG,
  CAP_RAW565,
  DEFAULT_MIRROR_CONFIG,
  applyRawPatch,
  clampMirrorConfig,
  decodeJpegKeyframe,
  decodeRawPatch,
  rgb565ToRgba,
  rgbaToRgb565,
  type MirrorConfig,
  type PointerPhase,
} from '../remoteProtocol';
import { openRemoteWindow } from '../remoteWindow';

const DEFAULT_WIDTH = 320;
const DEFAULT_HEIGHT = 240;

interface MirrorBuffer {
  width: number;
  height: number;
  pixels: Uint8Array;
}

interface MirrorStats {
  fps: number;
  bytes: number;
  total: number;
}

export function remoteMirrorConfigStorageKey(entryId: string): string {
  return `vanling.remote-mirror-config.${entryId}`;
}

function loadMirrorConfig(key: string): MirrorConfig {
  if (typeof localStorage === 'undefined') {
    return DEFAULT_MIRROR_CONFIG;
  }
  try {
    const raw = localStorage.getItem(key);
    if (!raw) {
      return DEFAULT_MIRROR_CONFIG;
    }
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object') {
      return DEFAULT_MIRROR_CONFIG;
    }
    const row = parsed as Record<string, unknown>;
    if (
      typeof row.quality !== 'number' ||
      typeof row.max_fps !== 'number' ||
      !Number.isFinite(row.quality) ||
      !Number.isFinite(row.max_fps)
    ) {
      return DEFAULT_MIRROR_CONFIG;
    }
    return clampMirrorConfig({ quality: row.quality, max_fps: row.max_fps });
  } catch {
    return DEFAULT_MIRROR_CONFIG;
  }
}

/** Form 2: device-painted pixels, JPEG keyframes and RGB565 damage patches. */
export function RemoteMirrorPage({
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
  const bufferRef = useRef<MirrorBuffer>({
    width: DEFAULT_WIDTH,
    height: DEFAULT_HEIGHT,
    pixels: new Uint8Array(DEFAULT_WIDTH * DEFAULT_HEIGHT * 2),
  });
  const hasFrameRef = useRef(false);
  const activePointerRef = useRef<number | null>(null);
  const [decodeError, setDecodeError] = useState<string | null>(null);
  const [naturalSize, setNaturalSize] = useState({ width: DEFAULT_WIDTH, height: DEFAULT_HEIGHT });
  const configStorageKey = remoteMirrorConfigStorageKey(entry.id);
  const [desiredConfig, setDesiredConfig] = useState<MirrorConfig>(() =>
    loadMirrorConfig(configStorageKey),
  );
  const [stats, setStats] = useState<MirrorStats>({ fps: 0, bytes: 0, total: 0 });
  const frameTimesRef = useRef<number[]>([]);
  const totalBytesRef = useRef(0);

  const storeDesiredConfig = (next: MirrorConfig) => {
    setDesiredConfig(next);
    if (typeof localStorage === 'undefined') {
      return;
    }
    try {
      localStorage.setItem(configStorageKey, JSON.stringify(next));
    } catch {
      // Storage may be unavailable; the setting still applies to this session's reconnect.
    }
  };

  const updateDesiredConfig = (patch: Partial<MirrorConfig>) => {
    const next = clampMirrorConfig({ ...desiredConfig, ...patch });
    storeDesiredConfig(next);
  };

  const recordFrame = (bytes: number) => {
    const now = Date.now();
    const recent = frameTimesRef.current.filter((at) => now - at < 1000);
    recent.push(now);
    frameTimesRef.current = recent;
    totalBytesRef.current += bytes;
    setStats({ fps: recent.length, bytes, total: totalBytesRef.current });
  };

  const paintBuffer = () => {
    const canvas = canvasRef.current;
    const buffer = bufferRef.current;
    if (!canvas || !buffer || !hasFrameRef.current) {
      return;
    }
    if (canvas.width !== buffer.width) {
      canvas.width = buffer.width;
    }
    if (canvas.height !== buffer.height) {
      canvas.height = buffer.height;
    }
    if (typeof ImageData === 'undefined') {
      return;
    }
    const context = canvas.getContext('2d');
    if (!context) {
      return;
    }
    const rgba = rgb565ToRgba(buffer.pixels, buffer.width, buffer.height);
    context.putImageData(new ImageData(rgba, buffer.width, buffer.height), 0, 0);
  };

  const channel = useRemoteChannel({
    form: 'mirror',
    entry,
    screenId,
    capabilities: CAP_RAW565 | CAP_JPEG | CAP_MIRROR_CONFIG,
    mirrorConfig: desiredConfig,
    onReady: () => {
      bufferRef.current = {
        width: DEFAULT_WIDTH,
        height: DEFAULT_HEIGHT,
        pixels: new Uint8Array(DEFAULT_WIDTH * DEFAULT_HEIGHT * 2),
      };
      hasFrameRef.current = false;
      activePointerRef.current = null;
      setDecodeError(null);
      setNaturalSize({ width: DEFAULT_WIDTH, height: DEFAULT_HEIGHT });
      frameTimesRef.current = [];
      totalBytesRef.current = 0;
      setStats({ fps: 0, bytes: 0, total: 0 });
      const canvas = canvasRef.current;
      if (canvas) {
        canvas.width = DEFAULT_WIDTH;
        canvas.height = DEFAULT_HEIGHT;
        const context = canvas.getContext('2d');
        if (context) {
          context.clearRect(0, 0, canvas.width, canvas.height);
        }
      }
    },
    onFrame: async (frame) => {
      if (frame.type === 'keyframe' || frame.type === 'raw') {
        recordFrame(frame.payload.length);
      }
      if (frame.type === 'keyframe') {
        const jpeg = decodeJpegKeyframe(frame.payload);
        if (!jpeg) {
          setDecodeError('invalid-keyframe');
          return;
        }
        const image = await decodeJpegImage(jpeg);
        if (!image) {
          setDecodeError('invalid-keyframe');
          return;
        }
        bufferRef.current = {
          width: image.width,
          height: image.height,
          pixels: rgbaToRgb565(image.data),
        };
        hasFrameRef.current = true;
        setDecodeError(null);
        setNaturalSize({ width: image.width, height: image.height });
        const canvas = canvasRef.current;
        if (canvas) {
          canvas.width = image.width;
          canvas.height = image.height;
          const context = canvas.getContext('2d');
          if (context) {
            context.putImageData(image, 0, 0);
          }
        }
        return;
      }
      if (frame.type === 'raw') {
        const patch = decodeRawPatch(frame.payload);
        if (!patch) {
          setDecodeError('invalid-patch');
          return;
        }
        const buffer = bufferRef.current;
        if (!applyRawPatch(buffer.pixels, buffer.width, buffer.height, patch)) {
          setDecodeError('invalid-patch');
          return;
        }
        hasFrameRef.current = true;
        setDecodeError(null);
        paintBuffer();
      }
    },
  });

  useEffect(() => {
    paintBuffer();
    // The first frame may arrive before the canvas is committed.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const generationKey = channel.generations
    ? `${channel.generations.topology_gen}:${channel.generations.viewport_gen}:${channel.generations.layout_gen}:${channel.generations.state_epoch}`
    : null;
  useEffect(() => {
    // A page switch advances device generations; the device cancels the held contact, so
    // the browser must not keep routing moves or lifts under the old press.
    activePointerRef.current = null;
  }, [generationKey]);

  const pointer = (event: ReactPointerEvent<HTMLCanvasElement>, phase: PointerPhase) => {
    const canvas = canvasRef.current;
    if (!canvas) {
      return;
    }
    const buffer = bufferRef.current;
    const point = toDevicePoint(
      event.clientX,
      event.clientY,
      canvas.getBoundingClientRect(),
      buffer.width,
      buffer.height,
    );
    channel.sendPointer(point.x, point.y, phase, event.pointerId);
  };

  const onPointerDown = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    activePointerRef.current = event.pointerId;
    if (typeof event.currentTarget.setPointerCapture === 'function') {
      try {
        event.currentTarget.setPointerCapture(event.pointerId);
      } catch {
        // Capture is an enhancement; pointerup still reaches the canvas normally.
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
    void openRemoteWindow(entry.id, 'mirror');
  };

  const configSupported =
    channel.status === 'live' ? (channel.caps & CAP_MIRROR_CONFIG) !== 0 : true;

  return (
    <RemoteScreenShell
      title={t('remote.mirror.title')}
      description={t('remote.mirror.description')}
      channel={channel}
      localError={decodeError ? t(`remote.errors.${decodeError}`) : null}
      onOpenWindow={openWindow}
      compact={compact}
    >
      <div className="remote-mirror-config">
        <div className="remote-viewport-controls">
          <label className="remote-viewport-size">
            <span>{t('remote.mirror.quality')}</span>
            <input
              type="number"
              min={20}
              max={95}
              step={1}
              value={desiredConfig.quality}
              aria-label={t('remote.mirror.quality')}
              data-testid="remote-mirror-quality"
              disabled={configSupported === false}
              onChange={(event) =>
                updateDesiredConfig({ quality: event.currentTarget.valueAsNumber })
              }
            />
          </label>
          <label className="remote-viewport-size">
            <span>{t('remote.mirror.maxFps')}</span>
            <input
              type="number"
              min={1}
              max={30}
              step={1}
              value={desiredConfig.max_fps}
              aria-label={t('remote.mirror.maxFps')}
              data-testid="remote-mirror-max-fps"
              disabled={configSupported === false}
              onChange={(event) =>
                updateDesiredConfig({ max_fps: event.currentTarget.valueAsNumber })
              }
            />
          </label>
          <span className="remote-viewport-logical" data-testid="remote-mirror-effective">
            {channel.mirrorConfig
              ? t('remote.mirror.effective', {
                  quality: channel.mirrorConfig.quality,
                  fps: channel.mirrorConfig.max_fps,
                })
              : t('remote.mirror.effectiveUnknown')}
          </span>
        </div>
        <div className="remote-mirror-readout">
          <span>{t('remote.mirror.reconnectHint')}</span>
          <span data-testid="remote-mirror-stats">
            {t('remote.mirror.stats', {
              fps: stats.fps,
              bytes: stats.bytes,
              total: stats.total,
            })}
          </span>
        </div>
      </div>
      <RemoteViewport
        entryId={entry.id}
        form="mirror"
        naturalWidth={naturalSize.width}
        naturalHeight={naturalSize.height}
      >
        {(display) => (
          <canvas
            ref={canvasRef}
            width={DEFAULT_WIDTH}
            height={DEFAULT_HEIGHT}
            className="remote-canvas remote-mirror-canvas"
            aria-label={t('remote.mirror.canvas')}
            data-testid="remote-mirror-canvas"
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
    </RemoteScreenShell>
  );
}
