import {
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from 'react';
import { Group, Stack, Text, TextInput } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { RemoteScreenShell } from '../components/RemoteScreenShell';
import { RemoteViewport } from '../components/RemoteViewport';
import { useRemoteChannel } from '../remoteChannel';
import { toDevicePoint } from '../remoteImage';
import {
  CAP_SEMANTIC,
  SemanticKind,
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

function stateClass(node: SemanticNode): string {
  return (
    (node.focused ? ' focused' : '') +
    (node.disabled ? ' disabled' : '') +
    (node.selected ? ' selected' : '') +
    (node.pressed ? ' pressed' : '') +
    (node.clipped ? ' clipped' : '')
  );
}

const CONTROL_KINDS = new Set<number>([
  SemanticKind.Button,
  SemanticKind.Switch,
  SemanticKind.Checkbox,
  SemanticKind.Radio,
  SemanticKind.Slider,
  SemanticKind.TextInput,
  SemanticKind.Select,
  SemanticKind.ToggleGroup,
  SemanticKind.Segmented,
  SemanticKind.Chip,
  SemanticKind.ListTile,
]);

function isControl(node: SemanticNode): boolean {
  return node.role === 2 || CONTROL_KINDS.has(node.kind);
}

/** Form 3: versioned semantic snapshots drawn as native controls in device geometry. */
export function RemoteSemanticPage({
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
  const [tree, setTree] = useState<SemanticSnapshot | null>(null);
  const [decodeError, setDecodeError] = useState<string | null>(null);
  const [imeText, setImeText] = useState('');
  const [focusedTag, setFocusedTag] = useState<number | null>(null);
  const [draft, setDraft] = useState('');
  const surfaceRef = useRef<HTMLDivElement | null>(null);
  const activePointerRef = useRef<number | null>(null);

  const channel = useRemoteChannel({
    form: 'semantic',
    entry,
    screenId,
    capabilities: CAP_SEMANTIC,
    onReady: () => {
      setTree(null);
      setDecodeError(null);
      setImeText('');
      setFocusedTag(null);
      setDraft('');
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

  const childrenByParent = useMemo(() => {
    const map = new Map<string, SemanticNode[]>();
    for (const node of tree?.nodes ?? []) {
      const key = node.parent === null ? 'root' : String(node.parent);
      const list = map.get(key);
      if (list) {
        list.push(node);
      } else {
        map.set(key, [node]);
      }
    }
    return map;
  }, [tree]);

  const focus = (node: SemanticNode) => {
    if (node.tag !== 0 && node.focusable && !node.disabled) {
      channel.sendFocus(node.tag);
    }
  };

  const renderControl = (
    node: SemanticNode,
    style: CSSProperties,
    className: string,
    label: string,
  ) => {
    const valueText = decodeUtf8(node.value);
    const common = {
      key: String(node.key),
      style,
      className,
      disabled: node.disabled,
      'data-semantic-key': String(node.key),
      'data-semantic-tag': node.tag,
      'data-semantic-kind': node.kind,
    };
    const stop = (event: ReactPointerEvent<HTMLElement>) => {
      event.stopPropagation();
      focus(node);
    };
    switch (node.kind) {
      case SemanticKind.Switch:
      case SemanticKind.Checkbox:
        return (
          <input
            {...common}
            type="checkbox"
            role={node.kind === SemanticKind.Switch ? 'switch' : undefined}
            aria-label={label || `#${node.tag}`}
            aria-checked={node.kind === SemanticKind.Switch ? node.selected : undefined}
            checked={node.selected || node.number !== 0}
            onPointerDown={stop}
            onFocus={() => focus(node)}
            onChange={(event) =>
              channel.sendSemanticOp(node.tag, {
                op: 'set-value',
                value: event.currentTarget.checked ? 1 : 0,
              })
            }
          />
        );
      case SemanticKind.Radio:
        return (
          <input
            {...common}
            type="radio"
            aria-label={label || `#${node.tag}`}
            checked={node.selected || node.number !== 0}
            onPointerDown={stop}
            onFocus={() => focus(node)}
            onChange={() =>
              channel.sendSemanticOp(node.tag, { op: 'set-value', value: 1 })
            }
          />
        );
      case SemanticKind.Slider:
        return (
          <input
            {...common}
            type="range"
            min={0}
            max={100}
            aria-label={label || `#${node.tag}`}
            value={Math.max(0, Math.min(100, node.number))}
            onPointerDown={stop}
            onFocus={() => focus(node)}
            onChange={(event) =>
              channel.sendSemanticOp(node.tag, {
                op: 'set-value',
                value: Number(event.currentTarget.value),
              })
            }
          />
        );
      case SemanticKind.TextInput: {
        const active = focusedTag === node.tag;
        return (
          <input
            {...common}
            type="text"
            aria-label={label || `#${node.tag}`}
            value={active ? draft : valueText}
            onPointerDown={stop}
            onFocus={() => {
              focus(node);
              setFocusedTag(node.tag);
              setDraft(valueText);
            }}
            onChange={(event) => {
              const next = clipUtf8(event.currentTarget.value);
              setDraft(next);
            }}
            onBlur={() => {
              const activeTag = focusedTag === node.tag;
              setFocusedTag(null);
              if (activeTag && node.tag !== 0) {
                channel.sendSemanticOp(node.tag, { op: 'text-commit', text: draft });
              }
            }}
            onKeyDown={(event) => {
              if (event.key === 'Enter' && node.tag !== 0) {
                channel.sendSemanticOp(node.tag, { op: 'text-commit', text: draft });
              }
            }}
          />
        );
      }
      case SemanticKind.Select:
        return (
          <select
            {...common}
            aria-label={label || `#${node.tag}`}
            value={Math.max(0, Math.min(2, node.number))}
            onPointerDown={stop}
            onFocus={() => focus(node)}
            onChange={(event) =>
              channel.sendSemanticOp(node.tag, {
                op: 'set-value',
                value: Number(event.currentTarget.value),
              })
            }
          >
            {[0, 1, 2].map((option) => (
              <option key={option} value={option}>
                {option === node.number && label ? label : `#${option}`}
              </option>
            ))}
          </select>
        );
      default:
        return (
          <button
            {...common}
            type="button"
            aria-label={label || `#${node.tag}`}
            aria-pressed={
              node.kind === SemanticKind.ToggleGroup || node.kind === SemanticKind.Segmented
                ? node.selected
                : undefined
            }
            onPointerDown={stop}
            onFocus={() => focus(node)}
            onClick={() => {
              if (node.tag !== 0 && !node.disabled) {
                channel.sendSemanticOp(node.tag, { op: 'activate' });
              }
            }}
          >
            {label || `#${node.tag}`}
          </button>
        );
    }
  };

  const renderNode = (node: SemanticNode, parent: SemanticNode | null): ReactNode => {
    const left = node.rect.x - (parent?.rect.x ?? 0);
    const top = node.rect.y - (parent?.rect.y ?? 0);
    const style: CSSProperties = {
      left,
      top,
      width: node.rect.w,
      height: node.rect.h,
    };
    const className = `${roleClass(node)}${stateClass(node)}`;
    const text = decodeUtf8(node.text);
    if (isControl(node)) {
      return renderControl(node, style, className, text);
    }
    if (node.clipped) {
      style.overflow = 'hidden';
    }
    const children = childrenByParent.get(String(node.key)) ?? [];
    if (node.role === 1) {
      return (
        <span
          key={String(node.key)}
          className={className}
          style={style}
          data-semantic-key={String(node.key)}
        >
          {text}
        </span>
      );
    }
    return (
      <div
        key={String(node.key)}
        className={className}
        style={style}
        data-semantic-key={String(node.key)}
        data-clipped={node.clipped ? 'true' : undefined}
      >
        {text}
        {children.map((child) => renderNode(child, node))}
      </div>
    );
  };

  const roots = childrenByParent.get('root') ?? [];

  return (
    <RemoteScreenShell
      title={t('remote.semantic.title')}
      description={t('remote.semantic.description')}
      channel={channel}
      localError={decodeError ? t(`remote.errors.${decodeError}`) : null}
      onOpenWindow={openWindow}
      compact={compact}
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
      <RemoteViewport
        entryId={entry.id}
        form="semantic"
        naturalWidth={tree?.width ?? 320}
        naturalHeight={tree?.height ?? 240}
      >
        {(display) =>
          tree ? (
            <div
              ref={surfaceRef}
              className="remote-semantic-surface"
              data-testid="remote-semantic-surface"
              style={{
                width: tree.width,
                height: tree.height,
                transform: `scale(${display.width / Math.max(1, tree.width)}, ${
                  display.height / Math.max(1, tree.height)
                })`,
              }}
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
            >
              {roots.map((node) => renderNode(node, null))}
            </div>
          ) : (
            <Text size="sm" c="dimmed">
              {t('remote.waiting')}
            </Text>
          )
        }
      </RemoteViewport>
      <Stack gap={2}>
        <Text size="xs" c="dimmed">
          {t('remote.semantic.hint')}
        </Text>
      </Stack>
    </RemoteScreenShell>
  );
}
