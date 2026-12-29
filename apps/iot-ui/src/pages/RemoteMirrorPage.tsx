import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import type { DisplayPolicyContext } from '../components/DisplayPolicyControl';
import { RemoteScreenShell } from '../components/RemoteScreenShell';
import { RemoteViewport } from '../components/RemoteViewport';
import { useRemotePointer } from '../components/useRemotePointer';
import { useRemoteChannel } from '../remoteChannel';
import {
  REMOTE_DEFAULT_HEIGHT,
  REMOTE_DEFAULT_WIDTH,
  decodeJpegImage,
  showImageData,
  sizeCanvas,
} from '../remoteImage';
import {
  CAP_JPEG,
  CAP_MIRROR_CONFIG,
  CAP_RAW565,
  DEFAULT_MIRROR_CONFIG,
  applyRawPatch,
  clampMirrorConfig,
  decodeJpegKeyframe,
  decodeRawPatch,
  remoteGenerationKey,
  rgb565ToRgba,
  rgbaToRgb565,
  type MirrorConfig,
} from '../remoteProtocol';
import { readStoredRecord, writeStoredValue } from '../remoteStorage';
import { requestRemoteWindow } from '../remoteWindow';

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

const EMPTY_STATS: MirrorStats = { fps: 0, bytes: 0, total: 0 };
const DEFAULT_SIZE = { width: REMOTE_DEFAULT_WIDTH, height: REMOTE_DEFAULT_HEIGHT };

function emptyMirrorBuffer(): MirrorBuffer {
  return {
    ...DEFAULT_SIZE,
    pixels: new Uint8Array(REMOTE_DEFAULT_WIDTH * REMOTE_DEFAULT_HEIGHT * 2),
  };
}

export function remoteMirrorConfigStorageKey(entryId: string): string {
  return `vanling.remote-mirror-config.${entryId}`;
}

function loadMirrorConfig(key: string): MirrorConfig {
  const row = readStoredRecord(key);
  if (
    !row ||
    typeof row.quality !== 'number' ||
    typeof row.max_fps !== 'number' ||
    !Number.isFinite(row.quality) ||
    !Number.isFinite(row.max_fps)
  ) {
    return DEFAULT_MIRROR_CONFIG;
  }
  return clampMirrorConfig({ quality: row.quality, max_fps: row.max_fps });
}

/** Form 2: device-painted pixels, JPEG keyframes and RGB565 damage patches. */
export function RemoteMirrorPage({
  entry,
  screenId = 0,
  onOpenWindow,
  compact = false,
  standalone = false,
  heading,
  onCloseWindow,
  display,
}: {
  entry: DeviceEntry;
  screenId?: number;
  onOpenWindow?: () => void;
  compact?: boolean;
  standalone?: boolean;
  heading?: string;
  onCloseWindow?: () => void;
  display?: DisplayPolicyContext;
}) {
  const { t } = useTranslation();
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const bufferRef = useRef<MirrorBuffer>(emptyMirrorBuffer());
  const hasFrameRef = useRef(false);
  const [decodeError, setDecodeError] = useState<string | null>(null);
  const [openWindowBlockedUrl, setOpenWindowBlockedUrl] = useState<string | null>(null);
  const [naturalSize, setNaturalSize] = useState(DEFAULT_SIZE);
  const configStorageKey = remoteMirrorConfigStorageKey(entry.id);
  const [desiredConfig, setDesiredConfig] = useState<MirrorConfig>(() =>
    loadMirrorConfig(configStorageKey),
  );
  const [stats, setStats] = useState<MirrorStats>(EMPTY_STATS);
  const frameTimesRef = useRef<number[]>([]);
  const totalBytesRef = useRef(0);

  const storeDesiredConfig = (next: MirrorConfig) => {
    setDesiredConfig(next);
    writeStoredValue(configStorageKey, next);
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
    if (!canvas || !hasFrameRef.current || typeof ImageData === 'undefined') {
      return;
    }
    const buffer = bufferRef.current;
    const rgba = rgb565ToRgba(buffer.pixels, buffer.width, buffer.height);
    showImageData(canvas, new ImageData(rgba, buffer.width, buffer.height));
  };

  const channel = useRemoteChannel({
    form: 'mirror',
    entry,
    screenId,
    capabilities: CAP_RAW565 | CAP_JPEG | CAP_MIRROR_CONFIG,
    mirrorConfig: desiredConfig,
    onReady: () => {
      bufferRef.current = emptyMirrorBuffer();
      hasFrameRef.current = false;
      setDecodeError(null);
      setNaturalSize(DEFAULT_SIZE);
      frameTimesRef.current = [];
      totalBytesRef.current = 0;
      setStats(EMPTY_STATS);
      const canvas = canvasRef.current;
      if (canvas) {
        const context = sizeCanvas(canvas, REMOTE_DEFAULT_WIDTH, REMOTE_DEFAULT_HEIGHT);
        context?.clearRect(0, 0, canvas.width, canvas.height);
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
        showImageData(canvasRef.current, image);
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

  const pointer = useRemotePointer<HTMLCanvasElement>(
    channel,
    () => bufferRef.current,
    `${remoteGenerationKey(channel.generations)}:${channel.session}`,
  );

  const openWindow = () => {
    const result = requestRemoteWindow(entry.id, 'mirror', onOpenWindow);
    setOpenWindowBlockedUrl(result && !result.opened ? result.url : null);
  };

  const configSupported =
    channel.status === 'live' ? (channel.caps & CAP_MIRROR_CONFIG) !== 0 : true;
  const config = (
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
  );

  return (
    <RemoteScreenShell
      title={t('remote.mirror.title')}
      description={t('remote.mirror.description')}
      channel={channel}
      localError={decodeError ? t(`remote.errors.${decodeError}`) : null}
      onOpenWindow={openWindow}
      compact={compact}
      standalone={standalone}
      heading={heading}
      onCloseWindow={onCloseWindow}
      openWindowBlockedUrl={openWindowBlockedUrl}
      display={display}
    >
      {standalone ? null : config}
      <RemoteViewport
        entryId={entry.id}
        form="mirror"
        naturalWidth={naturalSize.width}
        naturalHeight={naturalSize.height}
        standalone={standalone}
        settings={standalone ? config : undefined}
      >
        {(display) => (
          <canvas
            ref={canvasRef}
            width={REMOTE_DEFAULT_WIDTH}
            height={REMOTE_DEFAULT_HEIGHT}
            className="remote-canvas remote-mirror-canvas"
            aria-label={t('remote.mirror.canvas')}
            data-testid="remote-mirror-canvas"
            {...pointer(display.interactive)}
          />
        )}
      </RemoteViewport>
    </RemoteScreenShell>
  );
}
