import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from 'react';
import { useTranslation } from 'react-i18next';
import type { RemoteChannel } from '../remoteChannel';

/**
 * Momentary replicas of the physical buttons a device reports in `ready`. The browser only
 * sends down/up edges; recognition (click/long-press folding) stays on the device.
 */
export function RemoteButtons({ channel }: { channel: RemoteChannel }) {
  const { t } = useTranslation();
  const [held, setHeld] = useState<number[]>([]);
  const heldRef = useRef<Set<number>>(new Set());
  const channelRef = useRef(channel);
  channelRef.current = channel;
  const live = channel.status === 'live';
  const generationKey = channel.generations
    ? `${channel.generations.topology_gen}:${channel.generations.viewport_gen}:${channel.generations.layout_gen}:${channel.generations.state_epoch}`
    : null;
  const buttonKey = channel.buttons.map((button) => `${button.id}:${button.label}`).join('|');

  const syncHeld = useCallback(() => {
    setHeld(Array.from(heldRef.current));
  }, []);

  const release = useCallback(
    (id: number, notify: boolean) => {
      if (!heldRef.current.delete(id)) {
        return;
      }
      syncHeld();
      const current = channelRef.current;
      if (notify && current.status === 'live') {
        current.sendButton(id, 'up');
      }
    },
    [syncHeld],
  );

  // A lost connection, a device page switch or a removed button cancels the local press; the
  // device already clears held remote buttons on those transitions.
  useEffect(() => {
    if (!live) {
      heldRef.current.clear();
      syncHeld();
    }
  }, [live, syncHeld]);

  useEffect(() => {
    heldRef.current.clear();
    syncHeld();
  }, [generationKey, buttonKey, syncHeld]);

  useEffect(
    () => () => {
      for (const id of Array.from(heldRef.current)) {
        if (channelRef.current.status === 'live') {
          channelRef.current.sendButton(id, 'up');
        }
      }
      heldRef.current.clear();
    },
    [],
  );

  if (channel.buttons.length === 0) {
    return null;
  }

  const press = (id: number) => {
    const current = channelRef.current;
    if (current.status !== 'live' || heldRef.current.has(id)) {
      return;
    }
    if (current.sendButton(id, 'down')) {
      heldRef.current.add(id);
      syncHeld();
    }
  };

  const onPointerDown = (event: PointerEvent<HTMLButtonElement>, id: number) => {
    if (event.pointerType === 'mouse' && event.button !== 0) {
      return;
    }
    if (typeof event.currentTarget.setPointerCapture === 'function') {
      try {
        event.currentTarget.setPointerCapture(event.pointerId);
      } catch {
        // Capture is an enhancement; pointerup still reaches the button.
      }
    }
    press(id);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLButtonElement>, id: number) => {
    if (event.repeat) {
      return;
    }
    if (event.key === ' ' || event.key === 'Enter') {
      event.preventDefault();
      press(id);
    }
  };

  const onKeyUp = (event: KeyboardEvent<HTMLButtonElement>, id: number) => {
    if (event.key === ' ' || event.key === 'Enter') {
      event.preventDefault();
      release(id, true);
    }
  };

  return (
    <div className="remote-buttons" role="group" aria-label={t('remote.buttons.group')}>
      {channel.buttons.map((button) => {
        const pressed = held.includes(button.id);
        return (
          <button
            key={button.id}
            type="button"
            className={`remote-button-replica${pressed ? ' pressed' : ''}`}
            data-testid={`remote-button-${button.id}`}
            aria-label={t('remote.buttons.label', { label: button.label })}
            aria-pressed={pressed}
            disabled={!live}
            onPointerDown={(event) => onPointerDown(event, button.id)}
            onPointerUp={() => release(button.id, true)}
            onPointerCancel={() => release(button.id, true)}
            onLostPointerCapture={() => release(button.id, true)}
            onKeyDown={(event) => onKeyDown(event, button.id)}
            onKeyUp={(event) => onKeyUp(event, button.id)}
            onBlur={() => release(button.id, true)}
            onContextMenu={(event) => event.preventDefault()}
          >
            {button.label}
          </button>
        );
      })}
    </div>
  );
}
