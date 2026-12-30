import { lazy, Suspense, useEffect, useMemo, useState, type ChangeEvent } from 'react';
import {
  ActionIcon,
  Badge,
  Button,
  Checkbox,
  Group,
  Menu,
  Modal,
  Popover,
  Stack,
  Table,
  Text,
  TextInput,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import {
  CAPABILITY_IDS,
  capabilitiesOf,
  capabilityActive,
  capabilityAvailability,
  capabilityLabelKey,
  capabilityStateKey,
  capabilityUsable,
  hasCapability,
  type CapabilityId,
} from '../capabilities';
import { anyLampActive, screenLit } from '../deviceActions';
import { hasActiveMediaTasks, stopBatchTasks } from '../deviceBatch';
import {
  attentionReasons,
  attentionScore,
  droppedRecently,
  type AttentionReason,
} from '../deviceHealth';
import {
  chipTempTier,
  formatChipRevision,
  formatChipTemperature,
  formatCrashedBoots,
  formatCpuLoad,
  formatResetReason,
  formatStackPeak,
  formatClock,
  formatUpdated,
  heapTier,
  signalBars,
  signalTier,
} from '../deviceMetrics';
import type { DeviceEntry } from '../devices';
import { isSameOrigin } from '../endpoint';
import { useNow, useSessionFields } from '../hooks';
import { sessionFor } from '../hub';
import { displayDeviceTitle, shortDeviceId } from '../identity';
import type { DeviceListColumn } from '../layout';
import { resolveManifest, supportsAction, SUMMARY_FIELDS } from '../manifest';
import {
  activeMediaTasks,
  mediaControllerFor,
  type MediaSnapshot,
} from '../mediaController';
import { heapBytes } from '../ring';
import { useAutoRefresh } from '../refresh';
import {
  AUDIO_PHASES,
  PHASES,
  PLAYBACK_PHASES,
  type DeviceInfo,
  type DeviceState,
} from '../schemas';
import { canHoldServerStop, serverPauseCountdown, serverPorts } from '../serverInfo';
import type { DeviceSnapshot } from '../session';
import { CapabilityIcon } from './CapabilityIcon';
import { CopyValueButton } from './CopyValueButton';
import { RefreshControls } from './RefreshControls';
import {
  reportFeedback,
  reportStopFeedback,
  reportStopResults,
  StopTasksButton,
} from './DeviceControls';
import {
  ChevronDownIcon,
  EditIcon,
  MoreIcon,
  TrashIcon,
  WarningIcon,
} from './Icons';
import type { DeviceFeatureModalTarget, FeatureAnchor } from './DeviceFeatureModal';
import {
  ServerStopDialog,
  useServerStopConfirm,
  type ServerStopDialogMode,
} from './ServerStopDialog';

const DeviceFeatureModal = lazy(() =>
  import('./DeviceFeatureModal').then((module) => ({ default: module.DeviceFeatureModal })),
);

type StatusFilter = 'all' | 'online' | 'attention' | 'offline';
type CapabilityFilter = 'all' | CapabilityId;
type SortKey = 'device' | 'status' | 'health' | 'heap' | 'rssi' | 'tasks';
type SortDir = 'asc' | 'desc';

function featureCapabilities(state: DeviceState | null): CapabilityId[] {
  return capabilitiesOf(state).filter((id) => id !== 'environment' && id !== 'clock');
}

const LIST_FIELDS: string[] = [...SUMMARY_FIELDS];
const STATUS_FILTERS: readonly StatusFilter[] = ['all', 'online', 'attention', 'offline'];
const CAPABILITY_FILTERS: readonly CapabilityFilter[] = ['all', ...CAPABILITY_IDS];
const DIAGNOSTIC_COLUMNS: readonly DeviceListColumn[] = [
  'health',
  'network',
  'server',
  'resources',
  'tasks',
  'activity',
  'capabilities',
  'motion',
];
const STATUS_RANK: Record<string, number> = {
  open: 0,
  connecting: 1,
  lost: 2,
  refused: 3,
  disconnected: 4,
};
const FIRST_SORT_DIR: Record<SortKey, SortDir> = {
  device: 'asc',
  status: 'asc',
  health: 'desc',
  heap: 'desc',
  rssi: 'asc',
  tasks: 'desc',
};

interface ListSources {
  snapshots: Map<string, DeviceSnapshot>;
  medias: Map<string, MediaSnapshot>;
}

type OpenModal =
  | { kind: 'detail'; id: string }
  | { kind: 'feature'; id: string; capability: CapabilityId; anchor?: FeatureAnchor }
  | { kind: 'batch'; capability: CapabilityId; ids: string[] };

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
      name: displayDeviceTitle(entry.id, entry.label),
      mac: entry.mac,
      setup: false,
      fw: '—',
      chip: '—',
      heap: 0,
      heapTotal: 0,
    }
  );
}

function titleOf(entry: DeviceEntry, snapshot: DeviceSnapshot | undefined): string {
  return displayDeviceTitle(entry.id, entry.label, snapshot?.device?.name);
}

function reasonsFor(
  entry: DeviceEntry,
  snapshot: DeviceSnapshot | undefined,
  now: number,
): AttentionReason[] {
  return attentionReasons({
    status: snapshot?.status ?? 'connecting',
    state: snapshot?.state ?? null,
    error: snapshot?.error ?? null,
    updatedAt: snapshot?.updatedAt,
    heapTotal: fallbackInfo(entry, snapshot).heapTotal,
    droppedRecent: snapshot?.state
      ? droppedRecently(entry.id, snapshot.state.dropped, now)
      : false,
    now,
  });
}

function ariaSortOf(
  sort: { key: SortKey; dir: SortDir } | null,
  key: SortKey,
): 'ascending' | 'descending' | 'none' {
  if (sort?.key !== key) {
    return 'none';
  }
  return sort.dir === 'asc' ? 'ascending' : 'descending';
}

function applyErrorDetail(summary: string, error: string | null | undefined): string {
  return error ? `${summary} · ${error}` : summary;
}

function Dash({ title }: { title?: string }) {
  return (
    <Text size="xs" c="dimmed" title={title}>
      —
    </Text>
  );
}

/** Keeps summary fields flowing for every device, including rows hidden by filters. */
function DeviceSummaryOwner({ entry }: { entry: DeviceEntry }) {
  useSessionFields(sessionFor(entry), LIST_FIELDS, `list:${entry.id}`);
  return null;
}

function useListSources(entries: readonly DeviceEntry[]): ListSources {
  const [, setTick] = useState(0);
  const ids = entries.map((entry) => entry.id).join('\n');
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
    // Session and controller per device id stay alive across filter results.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ids]);

  const snapshots = new Map<string, DeviceSnapshot>();
  const medias = new Map<string, MediaSnapshot>();
  for (const entry of entries) {
    const session = sessionFor(entry);
    snapshots.set(entry.id, session.getSnapshot());
    medias.set(entry.id, mediaControllerFor(session).getSnapshot());
  }
  return { snapshots, medias };
}

function ListSignalBars({ rssi }: { rssi: number | null }) {
  const filled = signalBars(rssi);
  const tier = signalTier(rssi);
  return (
    <span className={`device-list-signal-bars tier-${tier}`} aria-hidden>
      {[1, 2, 3, 4, 5].map((level) => (
        <span
          key={level}
          className={`device-list-signal-bar${level <= filled ? ' is-filled' : ''}`}
        />
      ))}
    </span>
  );
}

function FileProgress({ media, name }: { media: MediaSnapshot; name: string | null }) {
  const { t } = useTranslation();
  const position = Math.max(0, Math.min(100, media.filePosition));
  const status = media.filePreparing ? t('media.filePreparing') : t('tasks.filePlaying');
  return (
    <div className="device-list-file-progress">
      <div className="device-list-file-head">
        <Text size="xs" c="dimmed" truncate>
          {name ?? t('tasks.names.file')}
        </Text>
        <span className="device-list-file-status">{status}</span>
      </div>
      <div
        className="task-progress"
        role="progressbar"
        aria-label={t('tasks.fileProgress', { name: name ?? '' })}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(position)}
      >
        <div className="task-progress-fill" style={{ width: `${position}%` }} />
      </div>
      <div className="device-list-file-meta mono">
        <span>{formatClock(media.fileElapsed)}</span>
        <span>
          {Math.round(position)}% · {formatClock(media.fileTotal)}
        </span>
      </div>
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
    return <Dash title={t('deviceList.noState')} />;
  }
  const active = activeMediaTasks(media, state);
  const tasks = active.filter((task) => task !== 'file');
  const hasFile = active.includes('file');
  if (tasks.length === 0 && !hasFile) {
    return <Dash />;
  }
  const shown = tasks.slice(0, 2);
  const hidden = tasks.length - shown.length;
  const allNames = tasks.map((task) => t(`tasks.names.${task}`)).join(' · ');
  return (
    <Stack gap={3} className="device-list-task-cell" title={allNames || undefined}>
      {hasFile ? <FileProgress media={media} name={media.fileName} /> : null}
      {shown.map((task) => (
        <div key={task} className="device-list-task-row">
          <Text size="xs" c="dimmed" truncate>
            {t(`tasks.names.${task}`)}
          </Text>
          {task === 'playback' && state.muted ? (
            <Badge size="xs" variant="light" color="yellow">
              {t('media.mutedBadge')}
            </Badge>
          ) : null}
        </div>
      ))}
      {hidden > 0 ? (
        <Text size="xs" c="dimmed">
          {t('deviceList.moreTasks', { count: hidden })}
        </Text>
      ) : null}
    </Stack>
  );
}

function StatusCell({
  entry,
  snapshot,
  now,
}: {
  entry: DeviceEntry;
  snapshot: DeviceSnapshot | undefined;
  now: number;
}) {
  const { t } = useTranslation();
  const status = snapshot?.status ?? 'connecting';
  const state = snapshot?.state ?? null;
  const reasons = reasonsFor(entry, snapshot, now);
  const linkPhase =
    state && hasCapability(state, 'network') ? (PHASES[state.link.phase] ?? 'off') : null;
  const updated = snapshot ? formatUpdated(t, now, snapshot.updatedAt) : null;
  const summary = applyErrorDetail(
    reasons
      .map((reason) => t(`deviceList.health.attention.${reason.code}`))
      .join(' · '),
    snapshot?.error,
  );
  const worst =
    reasons.some((reason) => reason.severity === 'alarm') ? 'alarm' : 'warn';
  return (
    <div className="device-list-status">
      <div className="device-list-status-main">
        <span className={`status-pill status-${status}`}>
          <span className="status-dot" />
          {t(`connection.${status}`)}
        </span>
        {reasons.length > 0 ? (
          <span
            className={`device-list-status-alert tone-${worst}`}
            title={summary}
            aria-label={summary}
          >
            <WarningIcon size={12} />
          </span>
        ) : null}
      </div>
      {linkPhase ? (
        <span className={`device-list-status-meta phase-${linkPhase}`}>
          {t(`link.phases.${linkPhase}`)}
        </span>
      ) : null}
      {updated && state ? (
        <span className="device-list-status-meta mono" title={updated}>
          {updated}
        </span>
      ) : null}
    </div>
  );
}

function HealthCell({
  entry,
  snapshot,
  now,
}: {
  entry: DeviceEntry;
  snapshot: DeviceSnapshot | undefined;
  now: number;
}) {
  const { t } = useTranslation();
  const status = snapshot?.status ?? 'connecting';
  const state = snapshot?.state ?? null;
  if (!state) {
    return <Dash title={t('deviceList.noState')} />;
  }
  if (status === 'disconnected') {
    return (
      <Badge size="xs" variant="light" color="gray">
        {t('deviceList.health.paused')}
      </Badge>
    );
  }
  const reasons = reasonsFor(entry, snapshot, now);
  if (reasons.length === 0) {
    return status === 'open' ? (
      <Text size="xs" c="dimmed">
        {t('deviceList.health.healthy')}
      </Text>
    ) : (
      <Dash />
    );
  }
  const worst =
    reasons.some((reason) => reason.severity === 'alarm') ? 'alarm' : 'warn';
  const summary = applyErrorDetail(
    reasons
      .map((reason) => t(`deviceList.health.attention.${reason.code}`))
      .join(' · '),
    snapshot?.error,
  );
  return (
    <div className="device-list-health" title={summary}>
      <Badge size="xs" variant="light" color={worst === 'alarm' ? 'red' : 'yellow'}>
        {t(`deviceList.health.attention.${reasons[0].code}`)}
      </Badge>
      {reasons.length > 1 ? (
        <Text size="xs" c="dimmed" aria-hidden>
          +{reasons.length - 1}
        </Text>
      ) : null}
    </div>
  );
}

function NetworkCell({ snapshot }: { snapshot: DeviceSnapshot | undefined }) {
  const { t } = useTranslation();
  const state = snapshot?.state ?? null;
  if (!state) {
    return <Dash title={t('deviceList.noState')} />;
  }
  if (!hasCapability(state, 'network')) {
    return <Dash title={t('deviceList.noNetwork')} />;
  }
  if (snapshot?.status !== 'open') {
    return <Dash title={t('deviceList.notConnected')} />;
  }
  const link = state.link;
  const rssi = link.rssi;
  const tier = signalTier(rssi);
  const rssiLabel = rssi === null ? '—' : `${rssi} dBm`;
  const channelLabel = link.channel !== null ? ` · ch ${link.channel}` : '';
  return (
    <div className="device-list-network">
      <div className="device-list-network-main">
        <Text size="xs" truncate>
          {link.ssid || t('common.none')}
        </Text>
        <span className="device-list-meta-text mono">{link.address ?? '—'}</span>
      </div>
      <div className="device-list-network-signal">
        <ListSignalBars rssi={rssi} />
        <span className="device-list-meta-text mono">
          {rssiLabel}
          {channelLabel}
        </span>
        {tier !== 'unknown' ? (
          <span className={`device-list-tier tier-${tier}`}>
            {t(`device.signalTiers.${tier}`)}
          </span>
        ) : null}
      </div>
      <div className="device-list-badges">
        {link.secured ? (
          <Badge size="xs" variant="light" color="teal">
            {t('link.secured')}
          </Badge>
        ) : null}
        <Badge size="xs" variant="light" color={link.saved ? 'gray' : 'yellow'}>
          {t(link.saved ? 'link.saved' : 'link.unsaved')}
        </Badge>
      </div>
    </div>
  );
}

function ServerCell({
  state,
  pauseUntil,
  now,
}: {
  state: DeviceState | null;
  pauseUntil?: number | null;
  now: number;
}) {
  const { t } = useTranslation();
  if (!state) {
    return <Dash title={t('deviceList.noState')} />;
  }
  const server = state.server;
  if (!server) {
    return <Dash title={t('deviceList.noServer')} />;
  }
  const countdown = serverPauseCountdown(server, pauseUntil, now);
  const status = server.serving
    ? t('device.serverServing')
    : countdown > 0
      ? t('device.serverPaused', { count: countdown })
      : t('device.serverStopped');
  const security = server.https ? t('device.serverTls') : t('device.serverHttp');
  const summary = t('device.serverSummary', {
    status,
    security,
    ports: serverPorts(server),
  });
  return (
    <div className="device-list-server" title={summary}>
      <div className="device-list-server-main">
        <Badge
          size="xs"
          variant="light"
          color={server.serving ? 'teal' : countdown > 0 ? 'yellow' : 'gray'}
        >
          {status}
        </Badge>
        <span className="device-list-meta-text mono">{serverPorts(server)}</span>
      </div>
      <div className="device-list-badges">
        <Badge size="xs" variant="light" color={server.https ? 'teal' : 'gray'}>
          {security}
        </Badge>
        {server.redirect ? (
          <Badge size="xs" variant="light" color="gray">
            {t('device.serverRedirect')}
          </Badge>
        ) : null}
      </div>
    </div>
  );
}

function ResourcesCell({
  entry,
  snapshot,
}: {
  entry: DeviceEntry;
  snapshot: DeviceSnapshot | undefined;
}) {
  const { t } = useTranslation();
  const state = snapshot?.state ?? null;
  if (!state) {
    return <Dash title={t('deviceList.noState')} />;
  }
  const info = fallbackInfo(entry, snapshot);
  const total = info.heapTotal;
  const free = state.health.heapFree;
  const used = Math.max(total - free, 0);
  const usedPct = total > 0 ? Math.min((used * 100) / total, 100) : 0;
  const tier = heapTier(usedPct);
  const health = state.health;
  const temperatureTier = chipTempTier(health.temperatureC10);
  const tooltip = [
    t('device.heapMinNote', { value: heapBytes(health.heapMin, total) }),
    `${t('system.httpRequests')} ${health.served}`,
    `${t('system.intents')} ${health.actions}`,
    `${t('diagnostics.chipRevision')} ${formatChipRevision(health.chipRevisionMajor, health.chipRevisionMinor)}`,
    `${t('diagnostics.resetReason')} ${formatResetReason(t, health.resetReason)}`,
    `${t('diagnostics.crashedBoots')} ${formatCrashedBoots(health.crashedBoots)}`,
  ].join(' · ');
  return (
    <div className="device-list-resource" title={tooltip}>
      <div className="device-list-resource-main">
        <Text size="xs" className="mono">
          {`${kib(free)} / ${kib(total)}`}
        </Text>
        {tier !== 'ok' ? (
          <span className={`device-list-tier tier-${tier}`}>
            {t(`device.heapTiers.${tier}`)}
          </span>
        ) : null}
      </div>
      <div className={`meter device-list-meter tone-${tier}`} aria-hidden>
        <div className="meter-fill" style={{ width: `${usedPct}%` }} />
      </div>
      <Text size="xs" c="dimmed" className="mono">
        {`${t('system.uptime')} ${duration(health.uptime)} · ${health.clock} MHz`}
      </Text>
      <span className="device-list-resource-diag mono">
        <span
          className={
            temperatureTier === 'critical'
              ? 'tone-alarm'
              : temperatureTier === 'warn'
                ? 'tone-warn'
                : undefined
          }
          title={t('diagnostics.chipTemperatureNote')}
        >
          {`${t('diagnostics.temperatureShort')} ${formatChipTemperature(health.temperatureC10)}`}
        </span>
        <span title={t('diagnostics.cpuLoadNote')}>
          {`${t('diagnostics.cpuShort')} ${formatCpuLoad(health.cpuLoad)}`}
        </span>
        <span>
          {`${t('diagnostics.stackShort')} ${formatStackPeak(health.stackUsed, health.stackTotal)}`}
        </span>
      </span>
      {state.dropped > 0 ? (
        <span className="device-list-dropped">
          {t('device.droppedNote', { count: state.dropped })}
        </span>
      ) : null}
    </div>
  );
}

function ActivityCell({ snapshot }: { snapshot: DeviceSnapshot | undefined }) {
  const { t } = useTranslation();
  const state = snapshot?.state ?? null;
  if (!state) {
    return <Dash title={t('deviceList.noState')} />;
  }
  const audioPhase = AUDIO_PHASES[state.audio] ?? 'idle';
  const playbackPhase = PLAYBACK_PHASES[state.playback] ?? 'idle';
  const screen = screenLit(state);
  const lamp = anyLampActive(state);
  const activeAudio = audioPhase !== 'idle';
  const playing = playbackPhase === 'playing';
  const details = t('deviceList.activityDetails', {
    backlight: state.backlight,
    volume: state.volume,
  });
  return (
    <div className="device-list-activity" title={details}>
      <Text size="xs" className="mono" truncate>
        {state.page.name || t('common.none')}
      </Text>
      {screen || lamp || activeAudio || playing || state.muted ? (
        <div className="device-list-badges">
          {screen ? (
            <Badge size="xs" variant="light" color="teal">
              {t('deviceList.activityStates.screen')}
            </Badge>
          ) : null}
          {lamp ? (
            <Badge size="xs" variant="light" color="teal">
              {t('deviceList.activityStates.lamp')}
            </Badge>
          ) : null}
          {activeAudio ? (
            <Badge size="xs" variant="light" color="red">
              {t(`phases.audio.${audioPhase}`)}
            </Badge>
          ) : null}
          {playing ? (
            <Badge size="xs" variant="light" color="teal">
              {t(`phases.playback.${playbackPhase}`)}
            </Badge>
          ) : null}
          {state.muted ? (
            <Badge size="xs" variant="light" color="yellow">
              {t('overview.mutedBadge')}
            </Badge>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}

function CapabilitiesCell({ snapshot }: { snapshot: DeviceSnapshot | undefined }) {
  const { t } = useTranslation();
  const state = snapshot?.state ?? null;
  if (!state) {
    return <Dash title={t('deviceList.noState')} />;
  }
  const capabilities = capabilitiesOf(state);
  if (capabilities.length === 0) {
    return (
      <Text size="xs" c="dimmed">
        {t('common.none')}
      </Text>
    );
  }
  return (
    <div className="device-list-capabilities">
      {capabilities.map((capability) => {
        const label = t(capabilityLabelKey(capability));
        const stateKey = capabilityStateKey(state, capability);
        const availability = capabilityAvailability(state, capability);
        const full = stateKey ? `${label} · ${t(stateKey)}` : label;
        const stateClass =
          availability === 2 ? ' is-warn' : capabilityUsable(state, capability) ? '' : ' is-unavailable';
        return (
          <span
            key={capability}
            className={`device-list-cap-badge${stateClass}`}
            title={full}
            aria-label={full}
          >
            <CapabilityIcon id={capability} size={12} />
            <span>{label}</span>
          </span>
        );
      })}
    </div>
  );
}

function MotionCell({
  state,
  snapshot,
  now,
}: {
  state: DeviceState | null;
  snapshot: DeviceSnapshot | undefined;
  now: number;
}) {
  const { t } = useTranslation();
  if (!state || !hasCapability(state, 'motion')) {
    return <Dash />;
  }
  const tilt = [0, 1, 2].map((index) => ((state.motion.tilt[index] ?? 0) / 10).toFixed(1));
  const updated = snapshot ? formatUpdated(t, now, snapshot.updatedAt) : '';
  const hint = [
    t('state.motionHint'),
    `${t('state.accel')} ${state.motion.accel.map((value) => Math.round(value)).join(', ')}`,
    `${t('state.gyro')} ${state.motion.gyro.map((value) => Math.round(value)).join(', ')}`,
    state.motion.valid ? '' : t('state.stale'),
    updated,
  ]
    .filter(Boolean)
    .join(' · ');
  return (
    <div className="device-list-motion" title={hint}>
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
      className={`device-list-sort${active ? ' active' : ''}`}
      onClick={() => onSort(sortKey)}
      aria-label={t('deviceList.sortBy', { column: label })}
      aria-pressed={active}
    >
      <span>{label}</span>
      <span aria-hidden>{active ? (sort?.dir === 'asc' ? '▲' : '▼') : '↕'}</span>
    </button>
  );
}

interface DeviceListRowProps {
  entry: DeviceEntry;
  snapshot: DeviceSnapshot | undefined;
  media: MediaSnapshot | undefined;
  selected: boolean;
  columns: ReadonlySet<DeviceListColumn>;
  now: number;
  onToggle: () => void;
  onDetail: () => void;
  onFeature: (capability: CapabilityId, anchor: FeatureAnchor) => void;
  onEdit: () => void;
  onRemove: () => void;
  onReboot: () => void;
}

function DeviceListRow({
  entry,
  snapshot,
  media,
  selected,
  columns,
  now,
  onToggle,
  onDetail,
  onFeature,
  onEdit,
  onRemove,
  onReboot,
}: DeviceListRowProps) {
  const { t } = useTranslation();
  const title = titleOf(entry, snapshot);
  const status = snapshot?.status ?? 'connecting';
  const state = snapshot?.state ?? null;
  const info = fallbackInfo(entry, snapshot);
  const capabilities = featureCapabilities(state);
  const online = status === 'open';
  const activeTasks = hasActiveMediaTasks(media, state);
  const disconnected = status === 'disconnected';
  const resolved = useMemo(
    () => resolveManifest(snapshot?.manifest ?? null, state),
    [snapshot?.manifest, state],
  );
  const canReboot = supportsAction(resolved, 'system', 'reboot');
  const serverConfirm = useServerStopConfirm({
    state,
    selfHosted: entry.addresses.some((address) => isSameOrigin(address)),
    onConfirm: (mode) => {
      reportStopFeedback(
        mediaControllerFor(sessionFor(entry)).stopAllTasks(mode),
        entry.id,
      );
    },
  });
  const stopTasks = () => {
    if (!online) {
      reportStopFeedback('offline', entry.id);
      return;
    }
    if (state?.server?.serving) {
      const otherTasks = Boolean(
        media && state && activeMediaTasks(media, state).some((task) => task !== 'server'),
      );
      serverConfirm.request(undefined, { alsoStopsTasks: otherTasks });
      return;
    }
    reportStopFeedback(
      mediaControllerFor(sessionFor(entry)).stopAllTasks(),
      entry.id,
    );
  };

  return (
    <>
    <Table.Tr
      className="device-list-row"
      data-id={entry.id}
      data-selected={selected ? 'true' : undefined}
    >
      <Table.Td className="device-list-select-cell">
        <Checkbox
          size="xs"
          checked={selected}
          onChange={onToggle}
          aria-label={t('deviceList.selectDevice', { name: title })}
        />
      </Table.Td>
      <Table.Td className="device-list-device-cell">
        <div className="device-list-device">
          <span className="device-list-name" title={title}>
            {title}
          </span>
          <div className="device-list-id-row">
            <span
              className="device-list-address mono"
              title={entry.id}
              aria-label={`${t('device.deviceId')} ${entry.id}`}
            >
              {shortDeviceId(entry.id)}
            </span>
            <CopyValueButton value={entry.id} />
          </div>
          <span className="device-list-identity mono">
            {info.chip} {t('diagnostics.revisionShort')}{' '}
            {formatChipRevision(
              state?.health.chipRevisionMajor,
              state?.health.chipRevisionMinor,
            )}{' '}
            · {info.fw}
          </span>
        </div>
      </Table.Td>
      <Table.Td>
        <StatusCell entry={entry} snapshot={snapshot} now={now} />
      </Table.Td>
      {columns.has('health') ? (
        <Table.Td>
          <HealthCell entry={entry} snapshot={snapshot} now={now} />
        </Table.Td>
      ) : null}
      {columns.has('network') ? (
        <Table.Td>
          <NetworkCell snapshot={snapshot} />
        </Table.Td>
      ) : null}
      {columns.has('server') ? (
        <Table.Td>
          <ServerCell state={state} pauseUntil={snapshot?.serverPauseUntil} now={now} />
        </Table.Td>
      ) : null}
      {columns.has('resources') ? (
        <Table.Td>
          <ResourcesCell entry={entry} snapshot={snapshot} />
        </Table.Td>
      ) : null}
      {columns.has('tasks') ? (
        <Table.Td className="device-list-tasks">
          <TasksCell media={media} state={state} />
        </Table.Td>
      ) : null}
      {columns.has('activity') ? (
        <Table.Td>
          <ActivityCell snapshot={snapshot} />
        </Table.Td>
      ) : null}
      {columns.has('capabilities') ? (
        <Table.Td>
          <CapabilitiesCell snapshot={snapshot} />
        </Table.Td>
      ) : null}
      {columns.has('motion') ? (
        <Table.Td>
          <MotionCell state={state} snapshot={snapshot} now={now} />
        </Table.Td>
      ) : null}
      <Table.Td className="device-list-actions-cell">
        <div className="device-list-actions">
          <div className="device-list-features">
            {capabilities.map((capability) => {
              const label = t(capabilityLabelKey(capability));
              const active = capabilityActive(state, media, capability);
              const stateKey = capabilityStateKey(state, capability);
              const availability = capabilityAvailability(state, capability);
              const full = stateKey ? `${label} · ${t(stateKey)}` : label;
              const stateClass =
                availability === 2
                  ? ' is-warn'
                  : capabilityUsable(state, capability)
                    ? ''
                    : ' is-unavailable';
              return (
                <button
                  key={capability}
                  type="button"
                  className={`device-list-feature-btn${active ? ' is-active' : ''}${stateClass}`}
                  data-active={active ? 'true' : undefined}
                  title={full}
                  aria-label={t('deviceList.openFeature', { name: title, feature: full })}
                  onClick={(event) => {
                    const rect = event.currentTarget.getBoundingClientRect();
                    onFeature(capability, {
                      left: rect.left,
                      top: rect.top,
                      width: rect.width,
                      height: rect.height,
                    });
                  }}
                >
                  <CapabilityIcon id={capability} size={14} />
                </button>
              );
            })}
          </div>
          <div className="device-list-action-buttons">
            <Button
              size="compact-xs"
              variant="light"
              aria-label={t('deviceList.detailDevice', { name: title })}
              onClick={onDetail}
            >
              {t('deviceList.detail')}
            </Button>
            <StopTasksButton
              scope={entry.id}
              disabled={!online || !activeTasks}
              ariaLabel={t('deviceList.stopTasksDevice', { name: title })}
              onClick={stopTasks}
            />
            <Menu position="bottom-end" withinPortal shadow="md">
              <Menu.Target>
                <ActionIcon
                  size="sm"
                  variant="subtle"
                  color="gray"
                  aria-label={t('deviceList.moreDevice', { name: title })}
                >
                  <MoreIcon size={14} />
                </ActionIcon>
              </Menu.Target>
              <Menu.Dropdown>
                <Menu.Item leftSection={<EditIcon size={14} />} onClick={onEdit}>
                  {t('device.edit')}
                </Menu.Item>
                <Menu.Item
                  onClick={() => {
                    const session = sessionFor(entry);
                    if (disconnected) {
                      session.reconnect();
                    } else {
                      session.disconnect();
                    }
                  }}
                >
                  {t(disconnected ? 'device.reconnect' : 'device.disconnect')}
                </Menu.Item>
                {canReboot ? (
                  <Menu.Item disabled={!online} onClick={onReboot}>
                    {t('device.reboot')}
                  </Menu.Item>
                ) : null}
                <Menu.Divider />
                <Menu.Item
                  color="red"
                  leftSection={<TrashIcon size={14} />}
                  onClick={onRemove}
                >
                  {t('device.remove')}
                </Menu.Item>
              </Menu.Dropdown>
            </Menu>
          </div>
        </div>
      </Table.Td>
    </Table.Tr>
    {serverConfirm.dialog}
    </>
  );
}

/** Compact cross-device list with filters, optional diagnostic columns and batch actions. */
export function DeviceList({
  entries,
  listColumns,
  onToggleColumn,
  onResetColumns,
  onEdit,
  onRemove,
}: {
  entries: readonly DeviceEntry[];
  listColumns: readonly DeviceListColumn[];
  onToggleColumn: (column: DeviceListColumn) => void;
  onResetColumns: () => void;
  onEdit: (entry: DeviceEntry) => void;
  onRemove: (entry: DeviceEntry) => void;
}) {
  const { t } = useTranslation();
  const now = useNow();
  const { snapshots, medias } = useListSources(entries);
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const [search, setSearch] = useState('');
  const [statusFilter, setStatusFilter] = useState<StatusFilter>('all');
  const [capabilityFilter, setCapabilityFilter] = useState<CapabilityFilter>('all');
  const [activeTasksOnly, setActiveTasksOnly] = useState(false);
  const [sort, setSort] = useState<{ key: SortKey; dir: SortDir } | null>(null);
  const [columnsOpen, setColumnsOpen] = useState(false);
  const [modal, setModal] = useState<OpenModal | null>(null);
  const [rebootId, setRebootId] = useState<string | null>(null);
  const columns = useMemo(() => new Set(listColumns), [listColumns]);
  const onlineIds = entries
    .filter((entry) => snapshots.get(entry.id)?.status === 'open')
    .map((entry) => entry.id);
  useAutoRefresh(entries.map((entry) => entry.id));

  const filtered = useMemo(() => {
    const needle = search.trim().toLowerCase();
    return entries.filter((entry) => {
      const snapshot = snapshots.get(entry.id);
      const status = snapshot?.status ?? 'connecting';
      const state = snapshot?.state ?? null;
      const media = medias.get(entry.id);
      if (statusFilter === 'online' && status !== 'open') {
        return false;
      }
      if (statusFilter === 'offline' && status === 'open') {
        return false;
      }
      if (statusFilter === 'attention' && reasonsFor(entry, snapshot, now).length === 0) {
        return false;
      }
      if (capabilityFilter !== 'all' && !hasCapability(state, capabilityFilter)) {
        return false;
      }
      if (activeTasksOnly && !hasActiveMediaTasks(media, state)) {
        return false;
      }
      if (!needle) {
        return true;
      }
      const capabilityNames = capabilitiesOf(state)
        .map((id) => t(capabilityLabelKey(id)))
        .join(' ');
      const parts = [
        entry.label ?? '',
        entry.id,
        entry.mac,
        entry.addresses.join(' '),
        snapshot?.device?.name ?? '',
        snapshot?.device?.chip ?? '',
        snapshot?.device?.fw ?? '',
        state?.link.ssid ?? '',
        state?.link.address ?? '',
        state?.page.name ?? '',
        snapshot?.error ?? '',
        capabilityNames,
      ];
      return parts.some((part) => part.toLowerCase().includes(needle));
    });
    // Filtering reads the current snapshot values from this render.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    entries,
    search,
    statusFilter,
    capabilityFilter,
    activeTasksOnly,
    snapshots,
    medias,
    now,
    t,
  ]);

  const visible = useMemo(() => {
    const list = [...filtered];
    if (!sort) {
      return list;
    }
    const valueOf = (entry: DeviceEntry, key: SortKey): number | string => {
      const snapshot = snapshots.get(entry.id);
      const state = snapshot?.state ?? null;
      if (key === 'device') {
        return titleOf(entry, snapshot);
      }
      if (key === 'status') {
        return STATUS_RANK[snapshot?.status ?? 'connecting'] ?? 9;
      }
      if (key === 'health') {
        return attentionScore(reasonsFor(entry, snapshot, now));
      }
      if (key === 'heap') {
        const total = fallbackInfo(entry, snapshot).heapTotal;
        if (!state || total <= 0) {
          return -1;
        }
        return Math.max(total - state.health.heapFree, 0) / total;
      }
      if (key === 'rssi') {
        return state?.link.rssi ?? -999;
      }
      const media = medias.get(entry.id);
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
  }, [filtered, sort, snapshots, medias, now]);

  const membershipKey = filtered
    .map((entry) => entry.id)
    .sort()
    .join('\n');

  useEffect(() => {
    const allowed = new Set(membershipKey ? membershipKey.split('\n') : []);
    setSelected((current) => {
      const next = new Set<string>();
      let changed = false;
      for (const id of current) {
        if (allowed.has(id)) {
          next.add(id);
        } else {
          changed = true;
        }
      }
      return changed ? next : current;
    });
  }, [search, statusFilter, capabilityFilter, activeTasksOnly, membershipKey]);

  const chosen = visible.filter((entry) => selected.has(entry.id));
  const allSelected = visible.length > 0 && visible.every((entry) => selected.has(entry.id));
  const someSelected = !allSelected && chosen.length > 0;
  const hasFilters =
    search.trim() !== '' ||
    statusFilter !== 'all' ||
    capabilityFilter !== 'all' ||
    activeTasksOnly;

  const selectedEntries = entries.filter((entry) => selected.has(entry.id));
  const hasSelection = selectedEntries.length > 0;
  const batchCapabilitySet = new Set<CapabilityId>();
  for (const entry of hasSelection ? selectedEntries : visible) {
    for (const capability of featureCapabilities(snapshots.get(entry.id)?.state ?? null)) {
      batchCapabilitySet.add(capability);
    }
  }
  const batchCapabilities = CAPABILITY_IDS.filter((id) => batchCapabilitySet.has(id));
  const selectedHasTasks = selectedEntries.some((entry) =>
    hasActiveMediaTasks(
      medias.get(entry.id),
      snapshots.get(entry.id)?.state ?? null,
    ),
  );
  const [batchServerStop, setBatchServerStop] = useState<ServerStopDialogMode | null>(null);
  const runStopSelectedTasks = () => {
    const feedback = stopBatchTasks(selectedEntries);
    reportStopResults(feedback, 'device-list-batch-stop');
  };
  const stopSelectedTasks = () => {
    const serving = selectedEntries
      .map((entry) => snapshots.get(entry.id)?.state)
      .filter((state): state is DeviceState => Boolean(state?.server?.serving));
    if (serving.length > 0) {
      const holds = serving.filter(canHoldServerStop).length;
      const pauses = serving.length - holds;
      setBatchServerStop(
        holds > 0 && pauses > 0 ? 'mixed' : holds > 0 ? 'hold' : 'pause',
      );
      return;
    }
    runStopSelectedTasks();
  };
  const rebootEntry = rebootId
    ? entries.find((entry) => entry.id === rebootId) ?? null
    : null;
  const confirmReboot = (entry: DeviceEntry) => {
    setRebootId(null);
    const session = sessionFor(entry);
    if (session.getSnapshot().status !== 'open') {
      reportFeedback('offline', entry.id);
      return;
    }
    const ok = session.sendAction({ op: 'system', action: 'reboot' });
    reportFeedback(ok ? 'sent' : 'failed', entry.id);
  };

  let modalTarget: DeviceFeatureModalTarget | null = null;
  if (modal) {
    if (modal.kind === 'batch') {
      const targets = modal.ids
        .map((id) => entries.find((entry) => entry.id === id))
        .filter((entry): entry is DeviceEntry => entry !== undefined);
      if (targets.length > 0) {
        modalTarget = { kind: 'batch', capability: modal.capability, entries: targets };
      }
    } else {
      const entry = entries.find((item) => item.id === modal.id);
      if (entry) {
        modalTarget =
          modal.kind === 'detail'
            ? { kind: 'detail', entry }
            : {
                kind: 'feature',
                entry,
                capability: modal.capability,
                anchor: modal.anchor,
              };
      }
    }
  }

  const toggle = (id: string) => {
    setSelected((current) => {
      const next = new Set(current);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  };

  const toggleAll = () => {
    setSelected(allSelected ? new Set() : new Set(visible.map((entry) => entry.id)));
  };

  const clearSelection = () => {
    setSelected(new Set());
  };

  const clearFilters = () => {
    setSearch('');
    setStatusFilter('all');
    setCapabilityFilter('all');
    setActiveTasksOnly(false);
  };

  const onSort = (key: SortKey) => {
    const first = FIRST_SORT_DIR[key];
    setSort((current) => {
      if (!current || current.key !== key) {
        return { key, dir: first };
      }
      if (current.dir === first) {
        return { key, dir: first === 'asc' ? 'desc' : 'asc' };
      }
      return null;
    });
  };

  return (
    <Stack gap="sm" className="device-list">
      <div className="device-list-toolbar">
        <TextInput
          size="xs"
          value={search}
          onChange={(event: ChangeEvent<HTMLInputElement>) => setSearch(event.currentTarget.value)}
          placeholder={t('deviceList.searchPlaceholder')}
          aria-label={t('deviceList.search')}
          className="device-list-search"
        />
        <div className="device-list-filters">
          <label className="device-list-filter">
            <span>{t('deviceList.filterStatus')}</span>
            <span className="device-list-select">
              <select
                value={statusFilter}
                onChange={(event: ChangeEvent<HTMLSelectElement>) =>
                  setStatusFilter(event.currentTarget.value as StatusFilter)
                }
              >
                {STATUS_FILTERS.map((value) => (
                  <option key={value} value={value}>
                    {t(`deviceList.statusFilters.${value}`)}
                  </option>
                ))}
              </select>
              <ChevronDownIcon size={14} className="device-list-select-arrow" />
            </span>
          </label>
          <label className="device-list-filter">
            <span>{t('deviceList.filterCapability')}</span>
            <span className="device-list-select">
              <select
                value={capabilityFilter}
                onChange={(event: ChangeEvent<HTMLSelectElement>) =>
                  setCapabilityFilter(event.currentTarget.value as CapabilityFilter)
                }
              >
                {CAPABILITY_FILTERS.map((value) => (
                  <option key={value} value={value}>
                    {value === 'all'
                      ? t('deviceList.capabilityAll')
                      : t(capabilityLabelKey(value))}
                  </option>
                ))}
              </select>
              <ChevronDownIcon size={14} className="device-list-select-arrow" />
            </span>
          </label>
          <div className="device-list-filter-check">
            <Checkbox
              size="xs"
              checked={activeTasksOnly}
              label={t('deviceList.filterActiveTasks')}
              onChange={(event: ChangeEvent<HTMLInputElement>) =>
                setActiveTasksOnly(event.currentTarget.checked)
              }
            />
          </div>
          <Popover
            opened={columnsOpen}
            onChange={setColumnsOpen}
            position="bottom-end"
            offset={6}
            width={220}
            withinPortal
            shadow="md"
          >
            <Popover.Target>
              <Button
                size="xs"
                variant="light"
                color="gray"
                onClick={() => setColumnsOpen((open) => !open)}
                aria-expanded={columnsOpen}
              >
                {t('deviceList.columnsLabel')}
              </Button>
            </Popover.Target>
            <Popover.Dropdown className="device-list-columns-popover">
              <Stack gap="xs">
                <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
                  {t('deviceList.diagnosticColumns')}
                </Text>
                {DIAGNOSTIC_COLUMNS.map((column) => (
                  <Checkbox
                    key={column}
                    size="xs"
                    checked={columns.has(column)}
                    label={t(`deviceList.columnLabels.${column}`)}
                    onChange={() => onToggleColumn(column)}
                  />
                ))}
                {columns.size > 0 ? (
                  <Button size="compact-xs" variant="subtle" onClick={onResetColumns}>
                    {t('deviceList.resetColumns')}
                  </Button>
                ) : null}
              </Stack>
            </Popover.Dropdown>
          </Popover>
        </div>
      </div>

      <div className="device-list-meta">
        <Group gap="xs">
          <RefreshControls
            ids={onlineIds}
            disabled={onlineIds.length === 0}
          />
          {hasFilters ? (
            <Button size="compact-xs" variant="subtle" onClick={clearFilters}>
              {t('deviceList.clearFilters')}
            </Button>
          ) : null}
          {sort ? (
            <Button size="compact-xs" variant="subtle" onClick={() => setSort(null)}>
              {t('deviceList.resetSort')}
            </Button>
          ) : null}
        </Group>
        <Text size="xs" c="dimmed" className="device-list-results">
          {t('deviceList.results', { shown: visible.length, total: entries.length })}
        </Text>
      </div>

      <Group gap="xs" wrap="wrap" className="device-list-batch" role="toolbar" aria-label={t('deviceList.batchLabel')}>
        <Text size="xs" fw={600}>
          {t('deviceList.selected', { count: selected.size })}
        </Text>
        {batchCapabilities.length > 0 ? (
          <div className="device-list-batch-features">
            <Text size="xs" c="dimmed">
              {t('deviceList.batchHint')}
            </Text>
            {batchCapabilities.map((capability) => {
              const label = t(capabilityLabelKey(capability));
              return (
                <Button
                  key={capability}
                  size="compact-xs"
                  variant="light"
                  color="gray"
                  disabled={!hasSelection}
                  leftSection={<CapabilityIcon id={capability} size={14} />}
                  aria-label={t('deviceList.batchFeature', { feature: label })}
                  onClick={() =>
                    setModal({
                      kind: 'batch',
                      capability,
                      ids: selectedEntries.map((entry) => entry.id),
                    })
                  }
                >
                  {label}
                </Button>
              );
            })}
          </div>
        ) : null}
        <StopTasksButton
          scope="device-list-batch-stop"
          disabled={!selectedHasTasks}
          onClick={stopSelectedTasks}
        />
        <Button
          size="compact-xs"
          variant="subtle"
          disabled={selected.size === 0}
          onClick={clearSelection}
        >
          {t('deviceList.clearSelection')}
        </Button>
      </Group>

      <div className="device-list-table-wrap">
        <Table verticalSpacing="xs" horizontalSpacing="sm" className="device-list-table">
          <Table.Thead>
            <Table.Tr className="device-list-head">
              <Table.Th className="device-list-select-cell">
                <Checkbox
                  size="xs"
                  checked={allSelected}
                  indeterminate={someSelected}
                  disabled={visible.length === 0}
                  onChange={toggleAll}
                  aria-label={t('deviceList.selectAll')}
                />
              </Table.Th>
              <Table.Th aria-sort={ariaSortOf(sort, 'device')}>
                <SortHeader
                  label={t('deviceList.columnLabels.device')}
                  sortKey="device"
                  sort={sort}
                  onSort={onSort}
                />
              </Table.Th>
              <Table.Th aria-sort={ariaSortOf(sort, 'status')}>
                <SortHeader
                  label={t('deviceList.columnLabels.status')}
                  sortKey="status"
                  sort={sort}
                  onSort={onSort}
                />
              </Table.Th>
              {columns.has('health') ? (
                <Table.Th aria-sort={ariaSortOf(sort, 'health')}>
                  <SortHeader
                    label={t('deviceList.columnLabels.health')}
                    sortKey="health"
                    sort={sort}
                    onSort={onSort}
                  />
                </Table.Th>
              ) : null}
              {columns.has('network') ? (
                <Table.Th aria-sort={ariaSortOf(sort, 'rssi')}>
                  <SortHeader
                    label={t('deviceList.columnLabels.network')}
                    sortKey="rssi"
                    sort={sort}
                    onSort={onSort}
                  />
                </Table.Th>
              ) : null}
              {columns.has('server') ? (
                <Table.Th>{t('deviceList.columnLabels.server')}</Table.Th>
              ) : null}
              {columns.has('resources') ? (
                <Table.Th aria-sort={ariaSortOf(sort, 'heap')}>
                  <SortHeader
                    label={t('deviceList.columnLabels.resources')}
                    sortKey="heap"
                    sort={sort}
                    onSort={onSort}
                  />
                </Table.Th>
              ) : null}
              {columns.has('tasks') ? (
                <Table.Th aria-sort={ariaSortOf(sort, 'tasks')}>
                  <SortHeader
                    label={t('deviceList.columnLabels.tasks')}
                    sortKey="tasks"
                    sort={sort}
                    onSort={onSort}
                  />
                </Table.Th>
              ) : null}
              {columns.has('activity') ? (
                <Table.Th>{t('deviceList.columnLabels.activity')}</Table.Th>
              ) : null}
              {columns.has('capabilities') ? (
                <Table.Th>{t('deviceList.columnLabels.capabilities')}</Table.Th>
              ) : null}
              {columns.has('motion') ? (
                <Table.Th>{t('deviceList.columnLabels.motion')}</Table.Th>
              ) : null}
              <Table.Th>{t('deviceList.columnLabels.actions')}</Table.Th>
            </Table.Tr>
          </Table.Thead>
          <Table.Tbody>
            {entries.map((entry) => (
              <DeviceSummaryOwner key={entry.id} entry={entry} />
            ))}
            {visible.map((entry) => (
              <DeviceListRow
                key={entry.id}
                entry={entry}
                snapshot={snapshots.get(entry.id)}
                media={medias.get(entry.id)}
                selected={selected.has(entry.id)}
                columns={columns}
                now={now}
                onToggle={() => toggle(entry.id)}
                onDetail={() => setModal({ kind: 'detail', id: entry.id })}
                onFeature={(capability, anchor) =>
                  setModal({ kind: 'feature', id: entry.id, capability, anchor })
                }
                onEdit={() => onEdit(entry)}
                onRemove={() => onRemove(entry)}
                onReboot={() => setRebootId(entry.id)}
              />
            ))}
            {visible.length === 0 ? (
              <Table.Tr>
                <Table.Td colSpan={4 + listColumns.length}>
                  <Group gap="xs">
                    <Text size="xs" c="dimmed">
                      {entries.length === 0 ? t('device.none') : t('deviceList.noMatch')}
                    </Text>
                    {entries.length > 0 && hasFilters ? (
                      <Button size="compact-xs" variant="subtle" onClick={clearFilters}>
                        {t('deviceList.clearFilters')}
                      </Button>
                    ) : null}
                  </Group>
                </Table.Td>
              </Table.Tr>
            ) : null}
          </Table.Tbody>
        </Table>
      </div>

      {modalTarget ? (
        <Suspense fallback={null}>
          <DeviceFeatureModal
            target={modalTarget}
            onClose={() => setModal(null)}
            onEdit={onEdit}
            onRemove={onRemove}
          />
        </Suspense>
      ) : null}

      <ServerStopDialog
        opened={batchServerStop !== null}
        mode={batchServerStop ?? 'pause'}
        selfHosted={selectedEntries.some((entry) =>
          entry.addresses.some((address) => isSameOrigin(address)),
        )}
        alsoStopsTasks={selectedEntries.some((entry) => {
          const media = medias.get(entry.id);
          const state = snapshots.get(entry.id)?.state ?? null;
          return Boolean(media && state && activeMediaTasks(media, state).some((task) => task !== 'server'));
        })}
        onCancel={() => setBatchServerStop(null)}
        onConfirm={() => {
          setBatchServerStop(null);
          runStopSelectedTasks();
        }}
      />

      <Modal
        opened={rebootEntry !== null}
        onClose={() => setRebootId(null)}
        title={t('device.rebootConfirmTitle')}
        centered
        size="sm"
        className="deck-modal"
      >
        <Stack gap="md">
          <Text size="sm">{t('device.rebootConfirmBody')}</Text>
          <Group justify="flex-end">
            <Button variant="default" onClick={() => setRebootId(null)}>
              {t('common.cancel')}
            </Button>
            <Button
              color="red"
              onClick={() => {
                if (rebootEntry) {
                  confirmReboot(rebootEntry);
                }
              }}
            >
              {t('device.rebootConfirm')}
            </Button>
          </Group>
        </Stack>
      </Modal>
    </Stack>
  );
}
