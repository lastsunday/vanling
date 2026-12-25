import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react';
import { Group, Stack, Text, TextInput } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { RemoteScreenShell } from '../components/RemoteScreenShell';
import { useRemoteChannel } from '../remoteChannel';
import { toDevicePoint } from '../remoteImage';
import {
  CAP_SEMANTIC,
  clipUtf8,
  decodeSemanticSnapshot,
  decodeUtf8,
  type PointerPhase,
  type SemanticNode,
  type SemanticSnapshot,
} from '../remoteProtocol';
import { openRemoteWindow } from '../remoteWindow';

function roleClass(node: SemanticNode): string {
  switch (node.role) {
    case 1:
      return 'remote-semantic-text';
    case 2:
      return 'remote-semantic-control';
    case 3:
      return 'remote-semantic-custom';
    default:
      return 'remote-semantic-group';
  }
}

/** Form 3: versioned semantic snapshots drawn as native controls in device geometry. */
export function RemoteSemanticPage({
  entry,
  screenId = 0,
  onOpenWindow,
}: {
  entry: DeviceEntry;
  screenId?: number;
  onOpenWindow?: () => void;
}) {
  const { t } = useTranslation();
  const [tree, setTree] = useState<SemanticSnapshot | null>(null);
  const [decodeError, setDecodeError] = useState<string | null>(null);
  const [imeText, setImeText] = useState('');
  const wrapRef = useRef<HTMLDivElement | null>(null);
  const surfaceRef = useRef<HTMLDivElement | null>(null);
  const activePointerRef = useRef<number | null>(null);
  const [scale, setScale] = useState(1);

  const channel = useRemoteChannel({
    form: 'semantic',
    entry,
    screenId,
    capabilities: CAP_SEMANTIC,
    onReady: () => {
      setTree(null);
      setDecodeError(null);
      setImeText('');
      activePointerRef.current = null;
    },
    onFrame: (frame) => {
      if (frame.type !== 'baseline' && frame.type !== 'patch') {
        return;
      }
      const snapshot = decodeSemanticSnapshot(frame.payload);
      if (!snapshot) {
        setDecodeError('invalid-semantic');
        return;
      }
      setDecodeError(null);
      setTree(snapshot);
    },
  });

  useEffect(() => {
    const update = () => {
      const element = wrapRef.current;
      if (!element || !tree || tree.width <= 0) {
        return;
      }
      const width = element.clientWidth;
      if (width > 0) {
        setScale(width / tree.width);
      }
    };
    update();
    const observer =
      typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(() => update());
    if (wrapRef.current) {
      observer?.observe(wrapRef.current);
    }
    window.addEventListener('resize', update);
    return () => {
      observer?.disconnect();
      window.removeEventListener('resize', update);
    };
  }, [tree]);

  const pointer = (event: ReactPointerEvent<HTMLDivElement>, phase: PointerPhase) => {
    const surface = surfaceRef.current;
    if (!surface || !tree) {
      return;
    }
    const point = toDevicePoint(
      event.clientX,
      event.clientY,
      surface.getBoundingClientRect(),
      tree.width,
      tree.height,
    );
    channel.sendPointer(point.x, point.y, phase, event.pointerId);
  };

  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    activePointerRef.current = event.pointerId;
    if (typeof event.currentTarget.setPointerCapture === 'function') {
      try {
        event.currentTarget.setPointerCapture(event.pointerId);
      } catch {
        // Capture is optional; the normal bubble path still delivers pointerup.
      }
    }
    pointer(event, 'down');
  };

  const onPointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (activePointerRef.current === event.pointerId) {
      pointer(event, 'move');
    }
  };

  const finishPointer = (event: ReactPointerEvent<HTMLDivElement>, phase: PointerPhase) => {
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
    void openRemoteWindow(entry.id, 'semantic');
  };

  return (
    <RemoteScreenShell
      title={t('remote.semantic.title')}
      description={t('remote.semantic.description')}
      channel={channel}
      localError={decodeError ? t(`remote.errors.${decodeError}`) : null}
      onOpenWindow={openWindow}
    >
      <Group gap="xs" align="center" wrap="wrap">
        <TextInput
          size="xs"
          value={imeText}
          onChange={(event) => {
            const next = clipUtf8(event.currentTarget.value);
            setImeText(next);
            channel.sendIme(next);
          }}
          placeholder={t('remote.semantic.imePlaceholder')}
          aria-label={t('remote.semantic.ime')}
          style={{ minWidth: 220, flex: '1 1 220px' }}
        />
        {tree ? (
          <Text size="xs" c="dimmed">
            {t('remote.semantic.focus', { tag: tree.focus })}
          </Text>
        ) : null}
      </Group>
      {tree ? (
        <div
          ref={wrapRef}
          className="remote-semantic-viewport"
          style={{ aspectRatio: `${Math.max(1, tree.width)} / ${Math.max(1, tree.height)}` }}
        >
          <div
            ref={surfaceRef}
            className="remote-semantic-surface"
            data-testid="remote-semantic-surface"
            style={{
              width: tree.width,
              height: tree.height,
              transform: `scale(${scale})`,
            }}
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={(event) => finishPointer(event, 'up')}
            onPointerCancel={(event) => finishPointer(event, 'cancel')}
          >
            {tree.nodes.map((node) => {
              const text = decodeUtf8(node.text);
              const style = {
                left: node.rect.x,
                top: node.rect.y,
                width: node.rect.w,
                height: node.rect.h,
              };
              const className = `${roleClass(node)}${node.focused ? ' focused' : ''}${node.disabled ? ' disabled' : ''}`;
              const focus = () => {
                if (node.role === 2 && node.tag !== 0 && node.focusable && !node.disabled) {
                  channel.sendFocus(node.tag);
                }
              };
              if (node.role === 2) {
                return (
                  <button
                    key={String(node.key)}
                    type="button"
                    className={className}
                    style={style}
                    disabled={node.disabled}
                    aria-pressed={node.focused ? true : undefined}
                    onPointerDown={focus}
                    onFocus={focus}
                  >
                    {text || `#${node.tag}`}
                  </button>
                );
              }
              if (node.role === 1) {
                return (
                  <span key={String(node.key)} className={className} style={style}>
                    {text}
                  </span>
                );
              }
              return (
                <div key={String(node.key)} className={className} style={style}>
                  {text}
                </div>
              );
            })}
          </div>
        </div>
      ) : (
        <Text size="sm" c="dimmed">
          {t('remote.waiting')}
        </Text>
      )}
      <Stack gap={2}>
        <Text size="xs" c="dimmed">
          {t('remote.semantic.hint')}
        </Text>
      </Stack>
    </RemoteScreenShell>
  );
}
