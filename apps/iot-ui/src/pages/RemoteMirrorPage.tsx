import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { RemoteScreenShell } from '../components/RemoteScreenShell';
import { useRemoteChannel } from '../remoteChannel';
import { decodeJpegImage, toDevicePoint } from '../remoteImage';
import {
  CAP_JPEG,
  CAP_RAW565,
  applyRawPatch,
  decodeJpegKeyframe,
  decodeRawPatch,
  rgb565ToRgba,
  rgbaToRgb565,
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

/** Form 2: device-painted pixels, JPEG keyframes and RGB565 damage patches. */
export function RemoteMirrorPage({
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
  const bufferRef = useRef<MirrorBuffer>({
    width: DEFAULT_WIDTH,
    height: DEFAULT_HEIGHT,
    pixels: new Uint8Array(DEFAULT_WIDTH * DEFAULT_HEIGHT * 2),
  });
  const hasFrameRef = useRef(false);
  const activePointerRef = useRef<number | null>(null);
  const [decodeError, setDecodeError] = useState<string | null>(null);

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
    capabilities: CAP_RAW565 | CAP_JPEG,
    onReady: () => {
      bufferRef.current = {
        width: DEFAULT_WIDTH,
        height: DEFAULT_HEIGHT,
        pixels: new Uint8Array(DEFAULT_WIDTH * DEFAULT_HEIGHT * 2),
      };
      hasFrameRef.current = false;
      activePointerRef.current = null;
      setDecodeError(null);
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

  return (
    <RemoteScreenShell
      title={t('remote.mirror.title')}
      description={t('remote.mirror.description')}
      channel={channel}
      localError={decodeError ? t(`remote.errors.${decodeError}`) : null}
      onOpenWindow={openWindow}
    >
      <div className="remote-viewport remote-mirror-viewport">
        <canvas
          ref={canvasRef}
          width={DEFAULT_WIDTH}
          height={DEFAULT_HEIGHT}
          className="remote-canvas remote-mirror-canvas"
          aria-label={t('remote.mirror.canvas')}
          data-testid="remote-mirror-canvas"
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={(event) => finishPointer(event, 'up')}
          onPointerCancel={(event) => finishPointer(event, 'cancel')}
        />
      </div>
    </RemoteScreenShell>
  );
}
