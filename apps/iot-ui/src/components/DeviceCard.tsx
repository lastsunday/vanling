import { useEffect, useState, type DragEvent } from 'react';
import { ActionIcon, Affix, Badge, Button, Group, Menu, Stack, Text, Tooltip } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { lampAction, lightActions, type ActionFeedback } from '../deviceActions';
import { deviceStore, type DeviceEntry } from '../devices';
import { sessionFor } from '../hub';
import { resolveManifest, VIEW_LABEL, type ResolvedManifest, type View } from '../manifest';
import {
  activeMediaTasks,
  useMediaController,
  useMediaSnapshot,
  type MediaController,
  type MediaTask,
} from '../mediaController';
import {
  BACKED,
  LIGHTING_CONTROL,
  ROLE_LAMP,
  ROLE_SCREEN,
  type Action,
  type DeviceState,
} from '../schemas';
import { useDeviceSnapshot } from '../session';
import { RemoteSlider } from './RemoteSlider';
import { Sparkline } from './Sparkline';
import { ChevronDownIcon, ChevronUpIcon, DragIcon, MoreIcon, PlusIcon } from './Icons';

const EXPANDED_KEY = 'vanling.device-expanded';
const CAPS = [
  ['motion', BACKED.motion],
  ['audio', BACKED.audio],
  ['playback', BACKED.playback],
  ['camera', BACKED.camera],
  ['network', BACKED.network],
] as const;

function shortHost(address: string): string {
  try {
    return new URL(address).host;
  } catch {
    return address;
  }
}

function duration(seconds: number): string {
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const rest = seconds % 60;
  return hours > 0 ? `${hours}h ${minutes}m` : minutes > 0 ? `${minutes}m ${rest}s` : `${rest}s`;
}

function loadExpanded(): Set<string> {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(EXPANDED_KEY) ?? '[]');
    return new Set(
      Array.isArray(raw) ? raw.filter((value): value is string => typeof value === 'string') : [],
    );
  } catch {
    return new Set();
  }
}

function saveExpanded(expanded: ReadonlySet<string>, entries: readonly DeviceEntry[]): void {
  const known = new Set(entries.map((entry) => entry.address));
  try {
    localStorage.setItem(
      EXPANDED_KEY,
      JSON.stringify([...expanded].filter((address) => known.has(address))),
    );
  } catch {
    // Storage may be unavailable; expansion still works for this page.
  }
}

export function DeviceCard({
  entry,
  index,
  total,
  expanded,
  dragging,
  dropTarget,
  onToggle,
  onOpen,
  onOpenView,
  onEdit,
  onRemove,
  onMove,
  onDragStart,
  onDragEnd,
  onDragOver,
  onDrop,
}: {
  entry: DeviceEntry;
  index: number;
  total: number;
  expanded: boolean;
  dragging: boolean;
  dropTarget: boolean;
  onToggle: () => void;
  onOpen: () => void;
  onOpenView: (view: View) => void;
  onEdit: () => void;
  onRemove: () => void;
  onMove: (delta: number) => void;
  onDragStart: (event: DragEvent<HTMLButtonElement>) => void;
  onDragEnd: () => void;
  onDragOver: (event: DragEvent<HTMLElement>) => void;
  onDrop: (event: DragEvent<HTMLElement>) => void;
}) {
  const { t } = useTranslation();
  const session = sessionFor(entry);
  const snapshot = useDeviceSnapshot(session);
  const controller = useMediaController(session);
  const media = useMediaSnapshot(controller);
  const state = snapshot.state;
  const title = entry.label || snapshot.device?.name || shortHost(entry.address);
  const status = snapshot.status;
  const samples = session.history.ring.toArray();
  const heapValues = samples.map((sample) => sample.heapFree);
  const manifest = resolveManifest(snapshot.manifest, state);
  const rssi = state?.link.rssi;
  const chip = snapshot.device?.chip ?? '—';
  const fw = snapshot.device?.fw ?? '—';
  const tasks = activeMediaTasks(media, state);
  const classes = [
    'device-card',
    status === 'open' ? 'online' : '',
    expanded ? 'expanded' : '',
    dragging ? 'dragging' : '',
    dropTarget ? 'drop-target' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <article
      className={classes}
      data-address={entry.address}
      data-expanded={expanded ? 'true' : 'false'}
      onDragOver={onDragOver}
      onDrop={onDrop}
    >
      <div className="device-card-top">
        <button
          type="button"
          className="device-card-handle"
          draggable
          aria-label={t('device.drag', { name: title })}
          title={t('device.drag', { name: title })}
          onDragStart={onDragStart}
          onDragEnd={onDragEnd}
        >
          <DragIcon size={16} />
        </button>

        <button
          type="button"
          className="device-card-main"
          aria-expanded={expanded}
          title={expanded ? t('device.collapse') : t('device.expand')}
          onClick={onToggle}
        >
          <span className="device-card-head">
            <span className={`status-pill status-${status}`}>
              <span className="status-dot" />
              {t(`connection.${status}`)}
            </span>
            <span className="device-card-title">
              <span className="device-card-name">{title}</span>
              <span className="device-card-address mono">{entry.address}</span>
            </span>
            <span className="device-card-chevron" aria-hidden>
              {expanded ? <ChevronUpIcon size={16} /> : <ChevronDownIcon size={16} />}
            </span>
          </span>

          <span className="device-card-body">
            <span className="device-card-metrics">
              <Metric
                label={t('link.signal')}
                value={rssi === null || rssi === undefined ? '—' : `${rssi} dBm`}
              />
              <Metric
                label={t('system.heapFree')}
                value={state ? `${Math.round(state.health.heapFree / 1024)} KiB` : '—'}
              />
              <Metric label={t('overview.level')} value={state ? String(state.level) : '—'} />
              <Metric
                label={t('system.uptime')}
                value={state ? duration(state.health.uptime) : '—'}
              />
            </span>
            <span className="device-card-spark">
              <Sparkline
                values={heapValues}
                height={28}
                label={t('system.heapFree')}
                color={status === 'open' ? 'var(--deck-ok)' : 'var(--deck-muted)'}
              />
            </span>
          </span>

          <span className="device-card-meta mono">
            <span>
              {chip} · {fw}
            </span>
            {manifest.supported ? null : (
              <Badge size="xs" variant="light" color="yellow">
                v{manifest.version}
              </Badge>
            )}
            {tasks.length > 0 ? (
              <Badge size="xs" variant="light" color="teal">
                {t('device.activeTasks', { count: tasks.length })}
              </Badge>
            ) : null}
          </span>
        </button>

        <Menu position="bottom-end" withinPortal>
          <Menu.Target>
            <ActionIcon
              variant="subtle"
              color="gray"
              size="sm"
              className="device-card-menu"
              aria-label={`${t('device.more')} ${title}`}
            >
              <MoreIcon size={16} />
            </ActionIcon>
          </Menu.Target>
          <Menu.Dropdown>
            <Menu.Item onClick={onEdit}>{t('device.edit')}</Menu.Item>
            <Menu.Item disabled={index === 0} onClick={() => onMove(-1)}>
              {t('device.moveUp')}
            </Menu.Item>
            <Menu.Item disabled={index === total - 1} onClick={() => onMove(1)}>
              {t('device.moveDown')}
            </Menu.Item>
            <Menu.Divider />
            <Menu.Item color="red" onClick={onRemove}>
              {t('device.remove')}
            </Menu.Item>
          </Menu.Dropdown>
        </Menu>
      </div>

      {expanded ? (
        state ? (
          <DevicePanel
            state={state}
            online={status === 'open'}
            tasks={tasks}
            controller={controller}
            resolved={manifest}
            onOpen={onOpen}
            onOpenView={onOpenView}
          />
        ) : (
          <div className="device-panel">
            <Text size="xs" c="dimmed">
              {t('connection.connecting')}
            </Text>
          </div>
        )
      ) : null}
    </article>
  );
}

function Metric({ label, value }: { label: string; value: string }) {
  return (
    <span className="device-card-metric">
      <span className="metric-label">{label}</span>
      <span className="metric-value mono">{value}</span>
    </span>
  );
}

function DevicePanel({
  state,
  online,
  tasks,
  controller,
  resolved,
  onOpen,
  onOpenView,
}: {
  state: DeviceState;
  online: boolean;
  tasks: MediaTask[];
  controller: MediaController;
  resolved: ResolvedManifest;
  onOpen: () => void;
  onOpenView: (view: View) => void;
}) {
  const { t } = useTranslation();
  const [feedback, setFeedback] = useState<ActionFeedback | null>(null);
  const session = controller.getSession();
  const playback = (state.backed & BACKED.playback) !== 0;
  const hasScreen = state.roles.includes(ROLE_SCREEN);
  const hasLights = hasScreen || state.roles.includes(ROLE_LAMP);
  const lampSlots = state.roles
    .map((role, instance) => (role === ROLE_LAMP ? instance : -1))
    .filter((instance) => instance >= 0);

  const send = (actions: Action[]) => {
    if (!online) {
      setFeedback('offline');
      return;
    }
    if (actions.length === 0) {
      setFeedback('unsupported');
      return;
    }
    let ok = true;
    for (const action of actions) {
      ok = session.sendAction(action) && ok;
    }
    setFeedback(ok ? 'sent' : 'failed');
  };

  const stopTask = (task: MediaTask) => {
    controller.stopTask(task);
    setFeedback('stopped');
  };

  const feedbackColor =
    feedback === 'failed' || feedback === 'offline'
      ? 'red'
      : feedback === 'unsupported' || feedback === 'none'
        ? 'yellow'
        : 'teal';

  return (
    <div className="device-panel">
      <div className="device-panel-section">
        <Text className="device-panel-title">{t('device.controls')}</Text>
        <Group gap="xs" wrap="wrap">
          {playback ? (
            <Button
              size="xs"
              variant="light"
              disabled={!online}
              onClick={() =>
                send([{ op: 'playback', action: 'mute', muted: !state.muted }])
              }
            >
              {state.muted ? t('media.unmute') : t('media.mute')}
            </Button>
          ) : null}
          {hasLights ? (
            <>
              <Button
                size="xs"
                variant="light"
                disabled={!online}
                onClick={() => send(lightActions(state, true))}
              >
                {t('matrix.lightsOn')}
              </Button>
              <Button
                size="xs"
                variant="light"
                disabled={!online}
                onClick={() => send(lightActions(state, false))}
              >
                {t('matrix.lightsOff')}
              </Button>
            </>
          ) : null}
        </Group>
        {hasScreen ? (
          <div className="device-panel-slider">
            <RemoteSlider
              label={`${t('display.level')} · ${t('display.backlight')}`}
              value={state.backlight}
              unit="%"
              disabled={!online}
              onCommit={(pct) =>
                send([{ op: 'lighting', control: LIGHTING_CONTROL.backlight, pct }])
              }
            />
          </div>
        ) : null}
        {lampSlots.map((instance) => {
          const light = state.lights[instance];
          return light ? (
            <div key={instance} className="device-panel-slider">
              <RemoteSlider
                label={`${t('rgb.lamp')} ${instance + 1} · ${t('rgb.brightness')}`}
                value={light.brightness}
                min={0}
                max={255}
                disabled={!online}
                onCommit={(brightness) =>
                  send([lampAction(instance, light, { brightness })])
                }
              />
            </div>
          ) : null;
        })}
        {!playback && !hasLights ? (
          <Text size="xs" c="dimmed">
            {t('common.none')}
          </Text>
        ) : null}
        {feedback ? (
          <Badge size="xs" variant="light" color={feedbackColor} role="status">
            {t(`matrix.feedback.${feedback}`)}
          </Badge>
        ) : null}
      </div>

      <div className="device-panel-section">
        <Text className="device-panel-title">{t('device.tasks')}</Text>
        {tasks.length === 0 ? (
          <Text size="xs" c="dimmed">
            {t('tasks.empty')}
          </Text>
        ) : (
          <Stack gap={4}>
            {tasks.map((task) => (
              <Group key={task} justify="space-between" gap="xs" wrap="nowrap">
                <Text size="xs">{t(`tasks.names.${task}`)}</Text>
                <Button
                  size="compact-xs"
                  variant="light"
                  color="red"
                  onClick={() => stopTask(task)}
                >
                  {t('tasks.stop')}
                </Button>
              </Group>
            ))}
          </Stack>
        )}
      </div>

      <div className="device-panel-section">
        <Text className="device-panel-title">{t('device.info')}</Text>
        <Text size="xs" c="dimmed" className="mono">
          {t('overview.page')}: {state.page.name || t('common.none')}
        </Text>
        <Text size="xs" c="dimmed" className="mono">
          {t('system.uptime')}: {duration(state.health.uptime)} · {t('overview.dropped')}:{' '}
          {state.dropped}
        </Text>
        <Group gap={4} wrap="wrap">
          {hasScreen ? (
            <Badge size="xs" variant="light">
              {t('overview.roles.screen')}
            </Badge>
          ) : null}
          {state.roles.includes(ROLE_LAMP) ? (
            <Badge size="xs" variant="light">
              {t('overview.roles.lamp')}
            </Badge>
          ) : null}
          {CAPS.filter(([, bit]) => (state.backed & bit) !== 0).map(([name]) => (
            <Badge key={name} size="xs" variant="light">
              {t(`overview.caps.${name}`)}
            </Badge>
          ))}
        </Group>
      </div>

      <div className="device-panel-section">
        <Text className="device-panel-title">{t('device.modules')}</Text>
        <Group gap="xs" wrap="wrap">
          <Button size="xs" variant="light" onClick={onOpen}>
            {t('device.openConsole')}
          </Button>
          {resolved.supported
            ? resolved.views.map((view) => (
                <Button
                  key={view}
                  size="xs"
                  variant="default"
                  onClick={() => onOpenView(view)}
                >
                  {t(VIEW_LABEL[view])}
                </Button>
              ))
            : null}
        </Group>
      </div>
    </div>
  );
}

export function DevicesView({
  entries,
  onOpen,
  onAdd,
  onEdit,
  onRemove,
}: {
  entries: readonly DeviceEntry[];
  onOpen: (entry: DeviceEntry, selection?: string) => void;
  onAdd: () => void;
  onEdit: (entry: DeviceEntry) => void;
  onRemove: (entry: DeviceEntry) => void;
}) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState<Set<string>>(loadExpanded);
  const [drag, setDrag] = useState<string | null>(null);
  const [over, setOver] = useState<string | null>(null);

  useEffect(() => {
    saveExpanded(expanded, entries);
  }, [expanded, entries]);

  const toggle = (address: string) => {
    setExpanded((current) => {
      const next = new Set(current);
      if (next.has(address)) {
        next.delete(address);
      } else {
        next.add(address);
      }
      return next;
    });
  };

  const clearDrag = () => {
    setDrag(null);
    setOver(null);
  };

  const startDrag = (event: DragEvent<HTMLButtonElement>, entry: DeviceEntry) => {
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'move';
      event.dataTransfer.setData('text/plain', entry.address);
    }
    setDrag(entry.address);
  };

  const dragOver = (event: DragEvent<HTMLElement>, entry: DeviceEntry) => {
    if (!drag || drag === entry.address) {
      return;
    }
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = 'move';
    }
    if (over !== entry.address) {
      setOver(entry.address);
    }
  };

  const drop = (event: DragEvent<HTMLElement>, entry: DeviceEntry) => {
    event.preventDefault();
    const source = drag ?? event.dataTransfer?.getData('text/plain') ?? '';
    if (source && source !== entry.address) {
      deviceStore.place(source, entry.address);
    }
    clearDrag();
  };

  return (
    <Stack gap="md" className="devices-view">
      {entries.length === 0 ? (
        <section className="panel empty-state">
          <Text className="view-title">{t('device.emptyTitle')}</Text>
          <Text size="sm" c="dimmed" maw={460}>
            {t('device.emptyHint')}
          </Text>
          <Button onClick={onAdd}>{t('device.add')}</Button>
        </section>
      ) : (
        <div className="device-grid">
          {entries.map((entry, index) => (
            <DeviceCard
              key={entry.address}
              entry={entry}
              index={index}
              total={entries.length}
              expanded={expanded.has(entry.address)}
              dragging={drag === entry.address}
              dropTarget={over === entry.address && drag !== entry.address}
              onToggle={() => toggle(entry.address)}
              onOpen={() => onOpen(entry)}
              onOpenView={(view) => onOpen(entry, view)}
              onEdit={() => onEdit(entry)}
              onRemove={() => onRemove(entry)}
              onMove={(delta) => deviceStore.move(entry.address, delta)}
              onDragStart={(event) => startDrag(event, entry)}
              onDragEnd={clearDrag}
              onDragOver={(event) => dragOver(event, entry)}
              onDrop={(event) => drop(event, entry)}
            />
          ))}
        </div>
      )}

      {entries.length > 0 ? (
        <Affix position={{ bottom: 24, right: 24 }} zIndex={90} className="device-add-affix">
          <Tooltip label={t('device.add')}>
            <ActionIcon
              size="xl"
              radius="xl"
              variant="default"
              color="gray"
              aria-label={t('device.add')}
              className="device-add-fab"
              onClick={onAdd}
            >
              <PlusIcon size={22} />
            </ActionIcon>
          </Tooltip>
        </Affix>
      ) : null}
    </Stack>
  );
}
