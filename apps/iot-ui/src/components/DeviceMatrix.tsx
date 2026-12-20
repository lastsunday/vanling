import { lazy, Suspense, useEffect, useMemo, useState, type ChangeEvent } from 'react';
import {
  Badge,
  Button,
  Center,
  Checkbox,
  Group,
  Loader,
  Modal,
  Stack,
  Table,
  Text,
  TextInput,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { lightActions, type ActionFeedback } from '../deviceActions';
import type { DeviceEntry } from '../devices';
import { useSessionFields } from '../hooks';
import { sessionFor } from '../hub';
import { SUMMARY_FIELDS } from '../manifest';
import {
  activeMediaTasks,
  mediaControllerFor,
  type MediaSnapshot,
  type MediaTask,
} from '../mediaController';
import {
  BACKED,
  ROLE_LAMP,
  ROLE_SCREEN,
  type DeviceInfo,
  type DeviceState,
} from '../schemas';
import type { DeviceSnapshot } from '../session';
import { CommandFeedback } from './CommandFeedback';
import { DeviceControls, reportFeedback } from './DeviceControls';
import { DeviceFacts } from './DeviceFacts';
import { DeviceMotionSummary } from './DeviceMotionSummary';

const DeviceWorkspace = lazy(() =>
  import('./DeviceWorkspace').then((module) => ({ default: module.DeviceWorkspace })),
);

export type MatrixFeedback = ActionFeedback;

type BatchAction = 'mute' | 'unmute' | 'lightsOn' | 'lightsOff' | 'stop';
type StatusFilter = 'all' | 'online' | 'offline';
type CapabilityFilter =
  | 'all'
  | 'motion'
  | 'audio'
  | 'playback'
  | 'camera'
  | 'network'
  | 'screen'
  | 'lamp';
type SortKey = 'device' | 'status' | 'heap' | 'rssi' | 'tasks';
type SortDir = 'asc' | 'desc';

const MATRIX_FIELDS: string[] = [...SUMMARY_FIELDS];
const STATUS_FILTERS: readonly StatusFilter[] = ['all', 'online', 'offline'];
const CAPABILITY_FILTERS: readonly CapabilityFilter[] = [
  'all',
  'motion',
  'audio',
  'playback',
  'camera',
  'network',
  'screen',
  'lamp',
];
const STATUS_RANK: Record<string, number> = {
  open: 0,
  connecting: 1,
  lost: 2,
  refused: 3,
  disconnected: 4,
};

interface MatrixSources {
  snapshots: Map<string, DeviceSnapshot>;
  medias: Map<string, MediaSnapshot>;
}

function hostOf(address: string): string {
  try {
    return new URL(address).host;
  } catch {
    return address;
  }
}

function kib(bytes: number): string {
  return `${Math.round(bytes / 1024)} KiB`;
}

function duration(seconds: number): string {
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const rest = seconds % 60;
  return hours > 0 ? `${hours}h ${minutes}m` : minutes > 0 ? `${minutes}m ${rest}s` : `${rest}s`;
}

function fallbackInfo(entry: DeviceEntry, snapshot: DeviceSnapshot | undefined): DeviceInfo {
  return (
    snapshot?.device ?? {
      name: entry.label || hostOf(entry.address),
      mac: '—',
      setup: false,
      fw: '—',
      chip: '—',
      heap: 0,
      heapTotal: 0,
    }
  );
}

function titleOf(entry: DeviceEntry, snapshot: DeviceSnapshot | undefined): string {
  return entry.label || snapshot?.device?.name || hostOf(entry.address);
}

function isLit(state: DeviceState): boolean {
  if (state.roles.includes(ROLE_SCREEN) && state.glow.scope > 0) {
    return true;
  }
  return state.roles.some(
    (role, instance) => role === ROLE_LAMP && (state.lights[instance]?.mode ?? 0) !== 0,
  );
}

function matchesCapability(state: DeviceState | null, capability: CapabilityFilter): boolean {
  if (capability === 'all') {
    return true;
  }
  if (!state) {
    return false;
  }
  if (capability === 'screen') {
    return state.roles.includes(ROLE_SCREEN);
  }
  if (capability === 'lamp') {
    return state.roles.includes(ROLE_LAMP);
  }
  return (state.backed & BACKED[capability]) !== 0;
}

function applyBatch(
  entries: readonly DeviceEntry[],
  action: BatchAction,
): Record<string, MatrixFeedback> {
  const feedback: Record<string, MatrixFeedback> = {};
  for (const entry of entries) {
    const session = sessionFor(entry);
    const snapshot = session.getSnapshot();
    const state = snapshot.state;
    if (snapshot.status !== 'open' || !state) {
      feedback[entry.address] = 'offline';
      continue;
    }
    if (action === 'mute' || action === 'unmute') {
      if ((state.backed & BACKED.playback) === 0) {
        feedback[entry.address] = 'unsupported';
        continue;
      }
      feedback[entry.address] = session.sendAction({
        op: 'playback',
        action: 'mute',
        muted: action === 'mute',
      })
        ? 'sent'
        : 'failed';
      continue;
    }
    if (action === 'lightsOn' || action === 'lightsOff') {
      const actions = lightActions(state, action === 'lightsOn');
      if (actions.length === 0) {
        feedback[entry.address] = 'unsupported';
        continue;
      }
      let ok = true;
      for (const next of actions) {
        ok = session.sendAction(next) && ok;
      }
      feedback[entry.address] = ok ? 'sent' : 'failed';
      continue;
    }
    const controller = mediaControllerFor(session);
    const tasks = activeMediaTasks(controller.getSnapshot(), state);
    if (tasks.length === 0) {
      feedback[entry.address] = 'none';
      continue;
    }
    for (const task of tasks) {
      controller.stopTask(task);
    }
    feedback[entry.address] = 'stopped';
  }
  return feedback;
}


/** Registers the matrix summary subscription for every entry, including filtered-out rows. */
function MatrixFieldOwner({ entry }: { entry: DeviceEntry }) {
  useSessionFields(sessionFor(entry), MATRIX_FIELDS, `matrix:${entry.address}`);
  return null;
}

function useMatrixSources(entries: readonly DeviceEntry[]): MatrixSources {
  const [, setTick] = useState(0);
  const ids = entries.map((entry) => entry.address).join('\n');
  useEffect(() => {
    const notify = () => setTick((tick) => tick + 1);
    const unsubs: Array<() => void> = [];
    for (const entry of entries) {
      const session = sessionFor(entry);
      unsubs.push(session.subscribe(notify));
      unsubs.push(mediaControllerFor(session).subscribe(notify));
    }
    notify();
    return () => {
      for (const off of unsubs) {
        off();
      }
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ids]);

  const snapshots = new Map<string, DeviceSnapshot>();
  const medias = new Map<string, MediaSnapshot>();
  for (const entry of entries) {
    const session = sessionFor(entry);
    snapshots.set(entry.address, session.getSnapshot());
    medias.set(entry.address, mediaControllerFor(session).getSnapshot());
  }
  return { snapshots, medias };
}

function FileProgress({ name, position }: { name: string | null; position: number }) {
  const { t } = useTranslation();
  return (
    <div className="matrix-file-progress">
      <Text size="xs" c="dimmed" truncate>
        {name ?? t('tasks.names.file')}
      </Text>
      <div
        className="task-progress"
        role="progressbar"
        aria-label={t('tasks.fileProgress', { name: name ?? '' })}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(position)}
      >
        <div
          className="task-progress-fill"
          style={{ width: `${Math.max(0, Math.min(100, position))}%` }}
        />
      </div>
      <Text size="xs" c="dimmed" className="mono">
        {Math.round(position)}%
      </Text>
    </div>
  );
}

function TasksCell({
  media,
  state,
}: {
  media: MediaSnapshot | undefined;
  state: DeviceState | null;
}) {
  const { t } = useTranslation();
  if (!media || !state) {
    return <Text size="xs" c="dimmed">—</Text>;
  }
  const tasks = activeMediaTasks(media, state).filter((task) => task !== 'file');
  const hasFile = media.fileName !== null && (media.filePlaying || media.filePosition > 0 || media.file !== null);
  if (tasks.length === 0 && !hasFile) {
    return (
      <Text size="xs" c="dimmed">
        {t('matrix.none')}
      </Text>
    );
  }
  return (
    <Stack gap={3} className="matrix-task-cell">
      {hasFile ? <FileProgress name={media.fileName} position={media.filePosition} /> : null}
      {tasks.length > 0 ? (
        <Text size="xs" c="dimmed" truncate>
          {tasks.map((task) => t(`tasks.names.${task}`)).join(' · ')}
        </Text>
      ) : null}
    </Stack>
  );
}

function MotionCell({ state }: { state: DeviceState | null }) {
  const { t } = useTranslation();
  if (!state || (state.backed & BACKED.motion) === 0) {
    return (
      <Text size="xs" c="dimmed">
        —
      </Text>
    );
  }
  const tilt = [0, 1, 2].map((index) => ((state.motion.tilt[index] ?? 0) / 10).toFixed(1));
  return (
    <div className="matrix-motion">
      <Badge size="xs" variant="light" color={state.motion.valid ? 'teal' : 'yellow'}>
        {state.motion.valid ? t('state.live') : t('state.stale')}
      </Badge>
      <Text size="xs" className="mono" c="dimmed">
        {t('state.roll')} {tilt[0]}° · {t('state.pitch')} {tilt[1]}° · {t('state.yawRel')} {tilt[2]}°
      </Text>
    </div>
  );
}

function SortHeader({
  label,
  sortKey,
  sort,
  onSort,
}: {
  label: string;
  sortKey: SortKey;
  sort: { key: SortKey; dir: SortDir } | null;
  onSort: (key: SortKey) => void;
}) {
  const { t } = useTranslation();
  const active = sort?.key === sortKey;
  return (
    <button
      type="button"
      className={`matrix-sort${active ? ' active' : ''}`}
      onClick={() => onSort(sortKey)}
      aria-label={t('matrix.sortBy', { column: label })}
      aria-pressed={active}
    >
      <span>{label}</span>
      <span aria-hidden>{active ? (sort?.dir === 'asc' ? '▲' : '▼') : '↕'}</span>
    </button>
  );
}

interface MatrixRowProps {
  entry: DeviceEntry;
  snapshot: DeviceSnapshot | undefined;
  media: MediaSnapshot | undefined;
  selected: boolean;
  active: boolean;
  onToggle: () => void;
  onInspect: () => void;
  onAction: (action: BatchAction) => void;
}

function MatrixRow({
  entry,
  snapshot,
  media,
  selected,
  active,
  onToggle,
  onInspect,
  onAction,
}: MatrixRowProps) {
  const { t } = useTranslation();
  const title = titleOf(entry, snapshot);
  const status = snapshot?.status ?? 'connecting';
  const state = snapshot?.state ?? null;
  const info = fallbackInfo(entry, snapshot);
  const online = status === 'open' && state !== null;
  const tasks: MediaTask[] =
    media && state ? activeMediaTasks(media, state) : [];
  const playback = state !== null && (state.backed & BACKED.playback) !== 0;
  const hasLights =
    state !== null && (state.roles.includes(ROLE_SCREEN) || state.roles.includes(ROLE_LAMP));
  const lit = state !== null && isLit(state);
  const total = info.heapTotal;
  const free = state?.health.heapFree ?? null;
  const used = state && free !== null ? Math.max(total - free, 0) : 0;
  const usedPct = total > 0 ? Math.min((used * 100) / total, 100) : 0;
  const link = state?.link;
  const rssi = link?.rssi ?? null;

  return (
    <Table.Tr
      className="matrix-row"
      data-address={entry.address}
      data-selected={selected ? 'true' : undefined}
      data-active={active ? 'true' : undefined}
      onClick={onInspect}
    >
      <Table.Td className="matrix-select-cell" onClick={(event) => event.stopPropagation()}>
        <Checkbox
          size="xs"
          checked={selected}
          onChange={onToggle}
          aria-label={t('matrix.selectDevice', { name: title })}
        />
      </Table.Td>
      <Table.Td className="matrix-device-cell">
        <div className="matrix-device">
          <span className="matrix-name">{title}</span>
          <span className="matrix-address mono">{entry.address}</span>
          <span className="matrix-identity mono">
            {info.chip} · {info.fw}
          </span>
        </div>
      </Table.Td>
      <Table.Td>
        <span className={`status-pill status-${status}`}>
          <span className="status-dot" />
          {t(`connection.${status}`)}
        </span>
      </Table.Td>
      <Table.Td>
        {state && link ? (
          <div className="matrix-network">
            <Text size="xs" truncate>
              {link.ssid || t('common.none')}
            </Text>
            <Text size="xs" c="dimmed" className="mono">
              {rssi === null ? '—' : `${rssi} dBm`}
              {link.channel !== null ? ` · ch ${link.channel}` : ''}
            </Text>
          </div>
        ) : (
          <Text size="xs" c="dimmed">—</Text>
        )}
      </Table.Td>
      <Table.Td>
        {state ? (
          <div className="matrix-resource">
            <Text size="xs" className="mono">
              {free === null ? '—' : `${kib(free)} / ${kib(total)}`}
            </Text>
            <div className="meter matrix-meter" aria-hidden>
              <div className="meter-fill" style={{ width: `${usedPct}%` }} />
            </div>
            <Text size="xs" c="dimmed" className="mono">
              {t('system.uptime')} {duration(state.health.uptime)}
            </Text>
          </div>
        ) : (
          <Text size="xs" c="dimmed">—</Text>
        )}
      </Table.Td>
      <Table.Td className="matrix-tasks">
        <TasksCell media={media} state={state} />
      </Table.Td>
      <Table.Td>
        <MotionCell state={state} />
      </Table.Td>
      <Table.Td className="matrix-actions-cell" onClick={(event) => event.stopPropagation()}>
        <div className="matrix-row-actions">
          <CommandFeedback scope={entry.address} />
          {playback && state ? (
            <Button
              size="compact-xs"
              variant="light"
              disabled={!online}
              aria-label={t(state.muted ? 'matrix.unmuteDevice' : 'matrix.muteDevice', { name: title })}
              onClick={() => onAction(state.muted ? 'unmute' : 'mute')}
            >
              {state.muted ? t('matrix.unmute') : t('matrix.mute')}
            </Button>
          ) : null}
          {hasLights && state ? (
            <Button
              size="compact-xs"
              variant="light"
              disabled={!online}
              aria-label={t(lit ? 'matrix.lightsOffDevice' : 'matrix.lightsOnDevice', { name: title })}
              onClick={() => onAction(lit ? 'lightsOff' : 'lightsOn')}
            >
              {lit ? t('matrix.lightsOff') : t('matrix.lightsOn')}
            </Button>
          ) : null}
          {tasks.length > 0 ? (
            <Button
              size="compact-xs"
              variant="light"
              color="yellow"
              disabled={!online}
              aria-label={t('matrix.stopTasksDevice', { name: title })}
              onClick={() => onAction('stop')}
            >
              {t('matrix.stopTasks')}
            </Button>
          ) : null}
          <Button
            size="compact-xs"
            variant="subtle"
            color="gray"
            aria-label={t('matrix.inspectDevice', { name: title })}
            onClick={onInspect}
          >
            {t('matrix.inspect')}
          </Button>
        </div>
      </Table.Td>
    </Table.Tr>
  );
}

/** Cross-device matrix with search, filters, sorting, row details and in-place workspaces. */
export function DeviceMatrix({
  entries,
  onClose,
  onEdit,
  onRemove,
}: {
  entries: readonly DeviceEntry[];
  onClose: () => void;
  onEdit?: (entry: DeviceEntry) => void;
  onRemove?: (entry: DeviceEntry) => void;
}) {
  const { t } = useTranslation();
  const { snapshots, medias } = useMatrixSources(entries);
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const [search, setSearch] = useState('');
  const [statusFilter, setStatusFilter] = useState<StatusFilter>('all');
  const [capabilityFilter, setCapabilityFilter] = useState<CapabilityFilter>('all');
  const [sort, setSort] = useState<{ key: SortKey; dir: SortDir } | null>(null);
  const [activeAddress, setActiveAddress] = useState<string | null>(null);
  const [workspaceAddress, setWorkspaceAddress] = useState<string | null>(null);

  const filtered = useMemo(() => {
    const needle = search.trim().toLowerCase();
    return entries.filter((entry) => {
      const snapshot = snapshots.get(entry.address);
      const status = snapshot?.status ?? 'connecting';
      if (statusFilter === 'online' && status !== 'open') {
        return false;
      }
      if (statusFilter === 'offline' && status === 'open') {
        return false;
      }
      if (!matchesCapability(snapshot?.state ?? null, capabilityFilter)) {
        return false;
      }
      if (!needle) {
        return true;
      }
      const parts = [
        entry.label ?? '',
        entry.address,
        hostOf(entry.address),
        snapshot?.device?.name ?? '',
        snapshot?.device?.chip ?? '',
        snapshot?.device?.fw ?? '',
        snapshot?.state?.link.ssid ?? '',
      ];
      return parts.some((part) => part.toLowerCase().includes(needle));
    });
    // snapshots is derived from the current render; filtering tracks the same snapshot values.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [entries, search, statusFilter, capabilityFilter, snapshots]);

  const visible = useMemo(() => {
    const list = [...filtered];
    if (!sort) {
      return list;
    }
    const valueOf = (entry: DeviceEntry, key: SortKey): number | string => {
      const snapshot = snapshots.get(entry.address);
      const state = snapshot?.state ?? null;
      if (key === 'device') {
        return titleOf(entry, snapshot);
      }
      if (key === 'status') {
        return STATUS_RANK[snapshot?.status ?? 'connecting'] ?? 9;
      }
      if (key === 'heap') {
        return state?.health.heapFree ?? -1;
      }
      if (key === 'rssi') {
        return state?.link.rssi ?? -999;
      }
      const media = medias.get(entry.address);
      return media && state ? activeMediaTasks(media, state).length : 0;
    };
    const direction = sort.dir === 'asc' ? 1 : -1;
    return list.sort((a, b) => {
      const left = valueOf(a, sort.key);
      const right = valueOf(b, sort.key);
      if (typeof left === 'string' && typeof right === 'string') {
        return left.toLowerCase().localeCompare(right.toLowerCase()) * direction;
      }
      return ((left as number) - (right as number)) * direction;
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [filtered, sort, snapshots, medias]);

  const membershipKey = filtered
    .map((entry) => entry.address)
    .sort()
    .join('\n');

  useEffect(() => {
    const allowed = new Set(membershipKey ? membershipKey.split('\n') : []);
    setSelected((current) => {
      const next = new Set<string>();
      let changed = false;
      for (const address of current) {
        if (allowed.has(address)) {
          next.add(address);
        } else {
          changed = true;
        }
      }
      return changed ? next : current;
    });
  }, [search, statusFilter, capabilityFilter, membershipKey]);

  useEffect(() => {
    if (activeAddress && !entries.some((entry) => entry.address === activeAddress)) {
      setActiveAddress(null);
    }
    if (workspaceAddress && !entries.some((entry) => entry.address === workspaceAddress)) {
      setWorkspaceAddress(null);
    }
  }, [entries, activeAddress, workspaceAddress]);

  const chosen = visible.filter((entry) => selected.has(entry.address));
  const allSelected = visible.length > 0 && visible.every((entry) => selected.has(entry.address));
  const someSelected = !allSelected && chosen.length > 0;

  const toggle = (address: string) => {
    setSelected((current) => {
      const next = new Set(current);
      if (next.has(address)) {
        next.delete(address);
      } else {
        next.add(address);
      }
      return next;
    });
  };

  const toggleAll = () => {
    setSelected(allSelected ? new Set() : new Set(visible.map((entry) => entry.address)));
  };

  const clearSelection = () => {
    setSelected(new Set());
  };

  const announce = (result: Record<string, MatrixFeedback>) => {
    for (const [address, feedback] of Object.entries(result)) {
      reportFeedback(feedback, address);
    }
  };

  const run = (action: BatchAction) => {
    if (chosen.length === 0) {
      return;
    }
    announce(applyBatch(chosen, action));
  };

  const runRow = (entry: DeviceEntry, action: BatchAction) => {
    announce(applyBatch([entry], action));
  };

  const onSort = (key: SortKey) => {
    setSort((current) => {
      if (current?.key === key) {
        return { key, dir: current.dir === 'asc' ? 'desc' : 'asc' };
      }
      return { key, dir: 'asc' };
    });
  };

  const activeTasksTotal = entries.reduce((total, entry) => {
    const snapshot = snapshots.get(entry.address);
    const media = medias.get(entry.address);
    return total + (snapshot && media ? activeMediaTasks(media, snapshot.state).length : 0);
  }, 0);
  const onlineCount = entries.filter((entry) => snapshots.get(entry.address)?.status === 'open').length;
  const activeEntry =
    activeAddress !== null
      ? (entries.find((entry) => entry.address === activeAddress) ?? null)
      : null;
  const activeSnapshot = activeEntry ? snapshots.get(activeEntry.address) : undefined;
  const workspaceEntry =
    workspaceAddress !== null
      ? (entries.find((entry) => entry.address === workspaceAddress) ?? null)
      : null;
  const workspaceTitle = workspaceEntry ? titleOf(workspaceEntry, snapshots.get(workspaceEntry.address)) : '';

  return (
    <Modal
      opened
      onClose={onClose}
      title={t('matrix.title')}
      centered
      className="deck-modal"
      classNames={{ content: 'matrix-modal', body: 'matrix-modal-body' }}
    >
      {entries.map((entry) => (
        <MatrixFieldOwner key={entry.address} entry={entry} />
      ))}

      {workspaceEntry ? (
        <Stack gap="sm" className="matrix-workspace">
          <Group justify="space-between" wrap="wrap" gap="xs">
            <Group gap="xs" wrap="nowrap">
              <Button
                size="compact-xs"
                variant="light"
                onClick={() => setWorkspaceAddress(null)}
              >
                ← {t('matrix.back')}
              </Button>
              <Text size="sm" fw={600} truncate>
                {t('matrix.workspaceTitle', { name: workspaceTitle })}
              </Text>
            </Group>
            <Text size="xs" c="dimmed" className="mono">
              {workspaceEntry.address}
            </Text>
          </Group>
          <div className="matrix-workspace-body">
            <Suspense
              fallback={
                <Center mih="20vh">
                  <Loader size="sm" />
                </Center>
              }
            >
              <DeviceWorkspace
                entry={workspaceEntry}
                onEdit={() => onEdit?.(workspaceEntry)}
                onRemove={() => onRemove?.(workspaceEntry)}
              />
            </Suspense>
          </div>
        </Stack>
      ) : (
        <Stack gap="sm" className="matrix-layout">
          <div className="matrix-stats">
            <div className="matrix-stat">
              <span>{t('matrix.stats.total')}</span>
              <strong className="mono">{entries.length}</strong>
            </div>
            <div className="matrix-stat">
              <span>{t('matrix.stats.online')}</span>
              <strong className="mono">{onlineCount}</strong>
            </div>
            <div className="matrix-stat">
              <span>{t('matrix.stats.offline')}</span>
              <strong className="mono">{entries.length - onlineCount}</strong>
            </div>
            <div className="matrix-stat">
              <span>{t('matrix.stats.tasks')}</span>
              <strong className="mono">{activeTasksTotal}</strong>
            </div>
            <div className="matrix-stat">
              <span>{t('matrix.stats.selected')}</span>
              <strong className="mono">{selected.size}</strong>
            </div>
          </div>

          <div className="matrix-toolbar">
            <Group gap="xs" align="flex-end" wrap="wrap" className="matrix-filters">
              <TextInput
                size="xs"
                label={t('matrix.search')}
                placeholder={t('matrix.searchPlaceholder')}
                value={search}
                onChange={(event: ChangeEvent<HTMLInputElement>) => setSearch(event.currentTarget.value)}
                className="matrix-search"
              />
              <label className="matrix-filter">
                <span>{t('matrix.filterStatus')}</span>
                <select
                  value={statusFilter}
                  onChange={(event) => setStatusFilter(event.currentTarget.value as StatusFilter)}
                >
                  {STATUS_FILTERS.map((value) => (
                    <option key={value} value={value}>
                      {t(`matrix.statusFilters.${value}`)}
                    </option>
                  ))}
                </select>
              </label>
              <label className="matrix-filter">
                <span>{t('matrix.filterCapability')}</span>
                <select
                  value={capabilityFilter}
                  onChange={(event) =>
                    setCapabilityFilter(event.currentTarget.value as CapabilityFilter)
                  }
                >
                  {CAPABILITY_FILTERS.map((value) => (
                    <option key={value} value={value}>
                      {value === 'all'
                        ? t('matrix.capabilityAll')
                        : value === 'screen' || value === 'lamp'
                          ? t(`overview.roles.${value}`)
                          : t(`overview.caps.${value}`)}
                    </option>
                  ))}
                </select>
              </label>
            </Group>

            <Group gap="xs" wrap="wrap" className="matrix-batch">
              <Group gap="xs" wrap="nowrap" className="matrix-selection">
                <Text size="xs" c="dimmed">
                  {t('matrix.selected', { count: selected.size })}
                </Text>
                <Button
                  size="compact-xs"
                  variant="subtle"
                  disabled={selected.size === 0}
                  onClick={clearSelection}
                >
                  {t('matrix.clearSelection')}
                </Button>
              </Group>
              <div className="matrix-batch-group">
                <Text size="xs" c="dimmed">
                  {t('matrix.groupPlayback')}
                </Text>
                <Button
                  size="compact-xs"
                  variant="light"
                  disabled={chosen.length === 0}
                  onClick={() => run('mute')}
                >
                  {t('matrix.mute')}
                </Button>
                <Button
                  size="compact-xs"
                  variant="light"
                  disabled={chosen.length === 0}
                  onClick={() => run('unmute')}
                >
                  {t('matrix.unmute')}
                </Button>
              </div>
              <div className="matrix-batch-group">
                <Text size="xs" c="dimmed">
                  {t('matrix.groupLights')}
                </Text>
                <Button
                  size="compact-xs"
                  variant="light"
                  disabled={chosen.length === 0}
                  onClick={() => run('lightsOn')}
                >
                  {t('matrix.lightsOn')}
                </Button>
                <Button
                  size="compact-xs"
                  variant="light"
                  disabled={chosen.length === 0}
                  onClick={() => run('lightsOff')}
                >
                  {t('matrix.lightsOff')}
                </Button>
              </div>
              <div className="matrix-batch-group">
                <Text size="xs" c="dimmed">
                  {t('matrix.groupTasks')}
                </Text>
                <Button
                  size="compact-xs"
                  variant="light"
                  color="yellow"
                  disabled={chosen.length === 0}
                  onClick={() => run('stop')}
                >
                  {t('matrix.stopTasks')}
                </Button>
              </div>
            </Group>

          </div>

          <div className="matrix-body">
            <div className="matrix-table-wrap">
              <Table verticalSpacing="xs" horizontalSpacing="sm" className="matrix-table">
                <Table.Thead>
                  <Table.Tr className="matrix-head">
                    <Table.Th className="matrix-select-cell">
                      <Checkbox
                        size="xs"
                        checked={allSelected}
                        indeterminate={someSelected}
                        disabled={visible.length === 0}
                        onChange={toggleAll}
                        aria-label={t('matrix.selectAll')}
                      />
                    </Table.Th>
                    <Table.Th>
                      <SortHeader
                        label={t('matrix.device')}
                        sortKey="device"
                        sort={sort}
                        onSort={onSort}
                      />
                    </Table.Th>
                    <Table.Th>
                      <SortHeader
                        label={t('matrix.status')}
                        sortKey="status"
                        sort={sort}
                        onSort={onSort}
                      />
                    </Table.Th>
                    <Table.Th>{t('matrix.network')}</Table.Th>
                    <Table.Th>
                      <SortHeader
                        label={t('matrix.resources')}
                        sortKey="heap"
                        sort={sort}
                        onSort={onSort}
                      />
                    </Table.Th>
                    <Table.Th>
                      <SortHeader
                        label={t('matrix.tasksColumn')}
                        sortKey="tasks"
                        sort={sort}
                        onSort={onSort}
                      />
                    </Table.Th>
                    <Table.Th>{t('matrix.motion')}</Table.Th>
                    <Table.Th>{t('matrix.quick')}</Table.Th>
                  </Table.Tr>
                </Table.Thead>
                <Table.Tbody>
                  {visible.map((entry) => (
                    <MatrixRow
                      key={entry.address}
                      entry={entry}
                      snapshot={snapshots.get(entry.address)}
                      media={medias.get(entry.address)}
                      selected={selected.has(entry.address)}
                      active={activeAddress === entry.address}
                      onToggle={() => toggle(entry.address)}
                      onInspect={() => setActiveAddress(entry.address)}
                      onAction={(action) => runRow(entry, action)}
                    />
                  ))}
                  {visible.length === 0 ? (
                    <Table.Tr>
                      <Table.Td colSpan={8}>
                        <Text size="xs" c="dimmed">
                          {entries.length === 0 ? t('device.none') : t('matrix.noMatch')}
                        </Text>
                      </Table.Td>
                    </Table.Tr>
                  ) : null}
                </Table.Tbody>
              </Table>
            </div>

            <aside className="matrix-detail" aria-label={t('matrix.detailTitle')}>
              {activeEntry && activeSnapshot ? (
                <Stack gap="sm">
                  <Group justify="space-between" align="flex-start" wrap="nowrap" gap="xs">
                    <div className="matrix-detail-heading">
                      <Text size="sm" fw={600} truncate>
                        {titleOf(activeEntry, activeSnapshot)}
                      </Text>
                      <Text size="xs" c="dimmed" className="mono" truncate>
                        {activeEntry.address}
                      </Text>
                    </div>
                    <CommandFeedback scope={activeEntry.address} />
                    <span className={`status-pill status-${activeSnapshot.status}`}>
                      <span className="status-dot" />
                      {t(`connection.${activeSnapshot.status}`)}
                    </span>
                  </Group>
                  {activeSnapshot.state ? (
                    <>
                      <DeviceControls
                        session={sessionFor(activeEntry)}
                        state={activeSnapshot.state}
                      />
                      <DeviceMotionSummary state={activeSnapshot.state} detailed />
                      <section className="matrix-detail-facts">
                        <DeviceFacts
                          entry={activeEntry}
                          info={fallbackInfo(activeEntry, activeSnapshot)}
                          state={activeSnapshot.state}
                          manifestVersion={activeSnapshot.manifest?.version}
                        />
                      </section>
                    </>
                  ) : (
                    <Text size="xs" c="dimmed">
                      {t(
                        activeSnapshot.status === 'disconnected'
                          ? 'device.disconnectedHint'
                          : 'connection.connecting',
                      )}
                    </Text>
                  )}
                  <Group gap="xs" wrap="wrap" className="matrix-detail-actions">
                    <Button
                      size="xs"
                      variant="light"
                      onClick={() => setWorkspaceAddress(activeEntry.address)}
                    >
                      {t('matrix.openWorkspace')}
                    </Button>
                    {onEdit ? (
                      <Button size="xs" variant="light" onClick={() => onEdit(activeEntry)}>
                        {t('device.edit')}
                      </Button>
                    ) : null}
                    {onRemove ? (
                      <Button
                        size="xs"
                        variant="light"
                        color="red"
                        onClick={() => onRemove(activeEntry)}
                      >
                        {t('device.remove')}
                      </Button>
                    ) : null}
                  </Group>
                </Stack>
              ) : (
                <Text size="xs" c="dimmed">
                  {t('matrix.detailEmpty')}
                </Text>
              )}
            </aside>
          </div>
        </Stack>
      )}
    </Modal>
  );
}
