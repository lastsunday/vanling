import { useEffect, useRef, type PointerEvent } from 'react';
import type { RemoteChannel } from '../remoteChannel';
import { toDevicePoint } from '../remoteImage';
import type { PointerPhase } from '../remoteProtocol';

interface PointerSize {
  width: number;
  height: number;
}

export function useRemotePointer<T extends HTMLElement>(
  channel: RemoteChannel,
  getSize: () => PointerSize | null,
  resetKey: string | null,
) {
  const activePointerRef = useRef<number | null>(null);

  useEffect(() => {
    // A page switch cancels held device contact, so drop any active browser pointer too.
    activePointerRef.current = null;
  }, [resetKey]);

  const send = (event: PointerEvent<T>, phase: PointerPhase) => {
    const size = getSize();
    if (!size) {
      return;
    }
    const point = toDevicePoint(
      event.clientX,
      event.clientY,
      event.currentTarget.getBoundingClientRect(),
      size.width,
      size.height,
    );
    channel.sendPointer(point.x, point.y, phase, event.pointerId);
  };

  const down = (event: PointerEvent<T>) => {
    activePointerRef.current = event.pointerId;
    if (typeof event.currentTarget.setPointerCapture === 'function') {
      try {
        event.currentTarget.setPointerCapture(event.pointerId);
      } catch {
        // Capture is optional; the bubble path still delivers pointerup.
      }
    }
    send(event, 'down');
  };

  const move = (event: PointerEvent<T>) => {
    if (activePointerRef.current === event.pointerId) {
      send(event, 'move');
    }
  };

  const finish = (event: PointerEvent<T>, phase: PointerPhase) => {
    if (activePointerRef.current !== event.pointerId) {
      return;
    }
    activePointerRef.current = null;
    send(event, phase);
  };

  return (interactive: boolean) => ({
    onPointerDown: (event: PointerEvent<T>) => {
      if (interactive) {
        down(event);
      }
    },
    onPointerMove: (event: PointerEvent<T>) => {
      if (interactive) {
        move(event);
      }
    },
    onPointerUp: (event: PointerEvent<T>) => {
      if (interactive) {
        finish(event, 'up');
      } else {
        activePointerRef.current = null;
      }
    },
    onPointerCancel: (event: PointerEvent<T>) => {
      if (interactive) {
        finish(event, 'cancel');
      } else {
        activePointerRef.current = null;
      }
    },
  });
}
