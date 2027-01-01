import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useRef,
  useState,
  type DragEvent,
  type ReactNode,
} from 'react';
import { ActionIcon, Loader, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../action';
import type { DeviceEntry } from '../devices';
import { shortDeviceId } from '../identity';
import { isSameOrigin } from '../endpoint';
import { useNow } from '../hooks';
import {
  ageOf,
  chipTempTier,
  formatChipRevision,
  formatChipTemperature,
  formatCrashedBoots,
  formatCpuLoad,
  formatResetReason,
  formatStackPeak,
  formatUpdated,
  heapTier,
  signalBars,
  signalTier,
  type HeapTier,
  type SignalTier,
} from '../deviceMetrics';
import { cpuLoadPoints, temperaturePoints } from '../telemetry';
import type { CardSectionPrefs } from '../layout';
import { anyLampActive, screenLit } from '../deviceActions';
import { mediaActiveTasks, type MediaSnapshot, type MediaTask } from '../mediaController';
import type { SessionStatus } from '../session';
import {
  formatMessageCount,
  formatMessageRate,
  heapBytes,
  heapPair,
  trafficParts,
  trafficRates,
  wsRates,
  type DeviceHistory,
} from '../ring';
import type { View } from '../manifest';
import {
  capabilityAvailability,
  capabilityStateKey,
} from '../capabilities';
import { BACKED, PHASES, type DeviceInfo, type DeviceState } from '../schemas';
import type { DeviceSession } from '../session';
import {
  groupOfSection,
  type SectionGroup,
  type SectionId,
} from '../sections';
import {
  ArrowDownIcon,
  ArrowUpIcon,
  CameraIcon,
  ChevronDownIcon,
  ChevronUpIcon,
  ClockIcon,
  DevicesIcon,
  DragIcon,
  EyeIcon,
  EyeOffIcon,
  FolderIcon,
  InfoIcon,
  LampIcon,
  LockIcon,
  MicIcon,
  MirrorIcon,
  MotionIcon,
  MusicIcon,
  PinIcon,
  SceneIcon,
  ServerIcon,
  SignalIcon,
  SunIcon,
  ThermometerIcon,
} from './Icons';
import { DeviceMotionSummary } from './DeviceMotionSummary';
import { CopyValueButton } from './CopyValueButton';
import { MiniBars, SegmentMeter, type MeterTone } from './MetricCharts';
import {
  certDownloadUrl,
  effectiveServerUrl,
  serverPauseCountdown,
  serverPorts,
  type ServerStopMode,
} from '../serverInfo';
import { ServerPanel } from './ServerPanel';
import { ClockPanel, EnvironmentPanel } from './SensorPanels';

const DisplaySectionContent = lazy(() =>
  import('./workspace/DisplayPanel').then((module) => ({ default: module.DisplaySectionContent })),
);
const MediaSectionContent = lazy(() =>
  import('./workspace/MediaPanel').then((module) => ({ default: module.MediaSectionContent })),
);
const AttitudeSectionContent = lazy(() =>
  import('./workspace/AttitudePanel').then((module) => ({ default: module.AttitudeSectionContent })),
);
const SystemSectionContent = lazy(() =>
  import('./workspace/SystemPanel').then((module) => ({ default: module.SystemSectionContent })),
);
const FilesPanel = lazy(() =>
  import('./workspace/FilesPanel').then((module) => ({ default: module.FilesPanel })),
);
const RemoteMirrorPage = lazy(() =>
  import('../pages/RemoteMirrorPage').then((module) => ({ default: module.RemoteMirrorPage })),
);
const RemoteScenePage = lazy(() =>
  import('../pages/RemoteScenePage').then((module) => ({ default: module.RemoteScenePage })),
);

const TITLE_KEYS: Record<SectionId, string> = {
  'basic-info': 'basicInfo',
  'display-screen': 'displayScreen',
  'display-lamps': 'displayLamps',
  'media-playback': 'mediaPlayback',
  'media-mic': 'mediaMic',
  'media-video': 'mediaVideo',
  attitude: 'attitude',
  'system-network': 'systemNetwork',
  system: 'system',
  server: 'server',
  environment: 'environment',
  clock: 'clock',
  files: 'files',
  mirror: 'mirror',
  scene: 'scene',
};

function SectionGlyph({ id, size = 15 }: { id: SectionId; size?: number }) {
  switch (id) {
    case 'basic-info':
      return <InfoIcon size={size} />;
    case 'display-screen':
      return <SunIcon size={size} />;
    case 'display-lamps':
      return <LampIcon size={size} />;
    case 'media-playback':
      return <MusicIcon size={size} />;
    case 'media-mic':
      return <MicIcon size={size} />;
    case 'media-video':
      return <CameraIcon size={size} />;
    case 'attitude':
      return <MotionIcon size={size} />;
    case 'system-network':
      return <SignalIcon size={size} />;
    case 'system':
      return <DevicesIcon size={size} />;
    case 'server':
      return <ServerIcon size={size} />;
    case 'environment':
      return <ThermometerIcon size={size} />;
    case 'clock':
      return <ClockIcon size={size} />;
    case 'files':
      return <FolderIcon size={size} />;
    case 'mirror':
      return <MirrorIcon size={size} />;
    case 'scene':
      return <SceneIcon size={size} />;
  }
}

const PLAYBACK_TASKS: ReadonlySet<MediaTask> = new Set([
  'file',
  'talk',
  'playback',
  'deviceRecordingPlayback',
  'localRecordingPlayback',
]);
const MIC_TASKS: ReadonlySet<MediaTask> = new Set(['listen', 'recording', 'deviceRecording']);

export function sectionRunning(
  id: SectionId,
  state: DeviceState,
  media: MediaSnapshot,
): boolean {
  switch (id) {
    case 'display-screen':
      return screenLit(state);
    case 'display-lamps':
      return anyLampActive(state);
    case 'media-playback':
      return mediaActiveTasks(media, state).some((task) => PLAYBACK_TASKS.has(task));
    case 'media-mic':
      return mediaActiveTasks(media, state).some((task) => MIC_TASKS.has(task));
    case 'media-video':
      return media.deviceVideo || media.remote || media.cameraRecording;
    case 'server':
      return Boolean(state.server?.serving);
    default:
      return false;
  }
}

function SectionIconButton({
  id,
  label,
  stateLabel,
  stateClass,
  pinned,
  active,
  running,
  countdown = 0,
  onActivate,
  onTogglePin,
}: {
  id: SectionId;
  label: string;
  stateLabel?: string | null;
  stateClass?: string;
  pinned: boolean;
  active: boolean;
  running: boolean;
  countdown?: number;
  onActivate: () => void;
  onTogglePin: () => void;
}) {
  const { t } = useTranslation();
  const timer = useRef<number | null>(null);
  const suppress = useRef(false);
  const clear = useCallback(() => {
    if (timer.current !== null) {
      window.clearTimeout(timer.current);
      timer.current = null;
    }
  }, []);

  useEffect(() => clear, [clear]);

  const begin = (event: React.PointerEvent<HTMLButtonElement>) => {
    if (event.pointerType === 'mouse' && event.button !== 0) {
      return;
    }
    clear();
    timer.current = window.setTimeout(() => {
      timer.current = null;
      suppress.current = true;
      onTogglePin();
    }, 500);
  };

  const accessibleLabel =
    countdown > 0
      ? t('device.serverIconPaused', { count: countdown })
      : stateLabel
        ? `${label} · ${stateLabel}`
        : label;
  const title =
    countdown > 0
      ? `${label} · ${t('device.serverIconPaused', { count: countdown })}${
          stateLabel ? ` · ${stateLabel}` : ''
        } · ${t('device.longPressHint')}`
      : `${accessibleLabel} · ${t('device.longPressHint')}`;

  return (
    <button
      type="button"
      className={`card-section-icon${active ? ' active' : ''}${pinned ? ' pinned' : ''}${countdown > 0 ? ' is-countdown' : ''}${stateClass ?? ''}`}
      data-section={id}
      data-pinned={pinned ? 'true' : 'false'}
      aria-label={accessibleLabel}
      aria-pressed={active}
      title={title}
      onPointerDown={begin}
      onPointerUp={clear}
      onPointerLeave={clear}
      onPointerCancel={clear}
      onPointerMove={clear}
      onClick={() => {
        if (suppress.current) {
          suppress.current = false;
          return;
        }
        onActivate();
      }}
    >
      <SectionGlyph id={id} />
      {pinned ? (
        <span className="card-section-pin" aria-hidden>
          <PinIcon size={9} />
        </span>
      ) : null}
      {running ? <span className="card-section-running" aria-hidden /> : null}
      {countdown > 0 ? (
        <span className="card-section-countdown mono" aria-hidden>
          {countdown}
        </span>
      ) : null}
    </button>
  );
}

function SectionFallback({ label }: { label: string }) {
  return (
    <span className="card-section-loading" role="status" aria-label={label}>
      <Loader size={14} />
    </span>
  );
}

function duration(seconds: number): string {
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const rest = seconds % 60;
  return hours > 0 ? `${hours}h ${minutes}m` : minutes > 0 ? `${minutes}m ${rest}s` : `${rest}s`;
}

export { ageOf, heapTier, signalBars, signalTier };
export type { HeapTier, SignalTier };

function signalTone(tier: SignalTier): MeterTone {
  if (tier === 'good') {
    return 'ok';
  }
  if (tier === 'fair') {
    return 'warn';
  }
  return tier === 'poor' ? 'alarm' : 'muted';
}

const LEVEL_SEGMENTS = 10;

export function levelSegments(
  level: number,
  history: readonly number[],
  segments = LEVEL_SEGMENTS,
): number {
  if (!Number.isFinite(level) || level <= 0) {
    return 0;
  }
  let peak = level;
  for (const value of history) {
    if (Number.isFinite(value) && value > peak) {
      peak = value;
    }
  }
  const ratio = peak > 0 ? level / peak : 0;
  return Math.max(1, Math.min(segments, Math.ceil(ratio * segments)));
}

export function audioLevelActive(
  state: Pick<DeviceState, 'audio'>,
  media: Pick<MediaSnapshot, 'listening' | 'deviceRecording'>,
): boolean {
  return media.listening || media.deviceRecording || state.audio === 1;
}

function NowRow({ state, updatedAt }: { state: DeviceState; updatedAt: number }) {
  const { t } = useTranslation();
  const now = useNow();
  const updated = formatUpdated(t, now, updatedAt);

  return (
    <div className="card-now">
      <span className="card-now-item card-now-page">
        <span className="card-now-label">{t('overview.page')}</span>
        <span className="card-now-value mono">{state.page.name || t('common.none')}</span>
      </span>
      <span className="card-now-item card-now-uptime">
        <span className="card-now-label">{t('device.uptimeShort')}</span>
        <span className="card-now-value mono">{duration(state.health.uptime)}</span>
      </span>
      <span className="card-updated mono" title={updated}>
        {updated}
      </span>
    </div>
  );
}

function NetworkRow({ state, history }: { state: DeviceState; history?: DeviceHistory }) {
  const { t } = useTranslation();
  if ((state.backed & BACKED.network) === 0) {
    return null;
  }
  const link = state.link;
  const phase = PHASES[link.phase] ?? 'off';
  const rssi = link.rssi;
  const tier = signalTier(rssi);
  const rates = trafficRates(history?.ring.toArray() ?? []);
  const health = state.health;
  const directions = [
    {
      key: 'up',
      arrow: '↑',
      label: t('device.upload'),
      rate: trafficParts(rates.tx),
      total: trafficParts(health.txBytes),
    },
    {
      key: 'down',
      arrow: '↓',
      label: t('device.download'),
      rate: trafficParts(rates.rx),
      total: trafficParts(health.rxBytes),
    },
  ];

  return (
    <div className="card-network">
      <div className="card-network-primary">
        <span className="card-network-label">{t('device.networkInfo')}</span>
        <span className="card-network-value mono">{link.ssid || t('common.none')}</span>
        <span className={`card-phase phase-${phase}`}>{t(`link.phases.${phase}`)}</span>
        <span className="card-network-ip">
          <span className="card-network-label">{t('device.currentIp')}</span>
          <span className="card-network-value mono" title={link.address ?? undefined}>
            {link.address ?? '—'}
          </span>
        </span>
        <span className="card-network-rssi mono">
          {rssi === null ? '—' : `${rssi} dBm`}
          {tier === 'unknown' ? null : (
            <span className={`card-network-tier tier-${tier}`}>
              {' '}
              {t(`device.signalTiers.${tier}`)}
            </span>
          )}
        </span>
        <SegmentMeter
          segments={5}
          filled={signalBars(rssi)}
          tone={signalTone(tier)}
          label={t('link.signal')}
          className="card-signal-meter"
        />
      </div>
      <div className="card-traffic" role="group" aria-label={t('device.traffic')}>
        <span className="card-traffic-group is-live">
          <span className="card-traffic-label">{t('device.trafficLive')}</span>
          {directions.map(({ key, arrow, label, rate }) => (
            <span key={key} className="card-traffic-item mono" title={label}>
              <span aria-hidden>{arrow}</span>
              <span className="card-traffic-number">{rate?.number ?? '—'}</span>
              <span className="card-traffic-unit">{rate ? `${rate.unit}/s` : ''}</span>
            </span>
          ))}
        </span>
        <span className="card-traffic-group is-total">
          <span className="card-traffic-label">{t('device.trafficTotal')}</span>
          {directions.map(({ key, arrow, label, total }) => (
            <span key={key} className="card-traffic-item mono" title={label}>
              <span aria-hidden>{arrow}</span>
              <span className="card-traffic-number">{total?.number ?? '—'}</span>
              <span className="card-traffic-unit">{total?.unit ?? ''}</span>
            </span>
          ))}
        </span>
      </div>
    </div>
  );
}

function ServerRow({
  state,
  address,
  pauseUntil,
}: {
  state: DeviceState;
  address?: string | null;
  pauseUntil?: number | null;
}) {
  const { t } = useTranslation();
  const now = useNow();
  const server = state.server;
  if (!server) {
    return null;
  }
  const ports = serverPorts(server);
  const countdown = serverPauseCountdown(server, pauseUntil, now);
  const status = server.serving
    ? t('device.serverServing')
    : countdown > 0
      ? t('device.serverPaused', { count: countdown })
      : t('device.serverStopped');
  const security = server.https ? t('device.serverTls') : t('device.serverHttp');
  const endpoint = effectiveServerUrl(address, server);
  const certHref = certDownloadUrl(address, server);
  return (
    <div className="card-server" role="group" aria-label={t('device.server')}>
      <span className="card-server-mark" aria-hidden>
        <ServerIcon size={14} />
        {server.https ? <LockIcon size={10} /> : null}
      </span>
      <span className="card-server-label">{t('device.server')}</span>
      <span className={`card-phase ${server.serving ? 'phase-connected' : 'phase-off'}`}>
        {status}
      </span>
      <span className={`card-server-security${server.https ? ' is-tls' : ''}`}>{security}</span>
      {server.redirect && server.http && server.https ? (
        <span className="card-server-redirect">{t('device.serverRedirect')}</span>
      ) : null}
      <span className="card-server-port">
        <span className="card-network-label">{t('device.serverPort')}</span>
        <span className="mono">{ports}</span>
      </span>
      {endpoint ? (
        <span className="card-server-endpoint">
          <a
            className="card-server-link mono"
            href={endpoint}
            target="_blank"
            rel="noreferrer"
            title={t('device.serverOpen')}
          >
            {endpoint}
          </a>
          <CopyValueButton
            value={endpoint}
            copyLabel={t('device.serverCopyAddress')}
            copiedLabel={t('common.copied')}
            failedLabel={t('common.copyFailed')}
          />
        </span>
      ) : null}
      {certHref ? (
        <a className="card-server-cert" href={certHref} download="vanling-ca.der">
          {t('device.serverCert')}
        </a>
      ) : null}
    </div>
  );
}

function MetricTile({
  label,
  value,
  sub,
  note,
  tone,
  title,
  className,
  children,
}: {
  label: string;
  value: ReactNode;
  sub?: ReactNode;
  note?: ReactNode;
  tone?: 'warn' | 'alarm';
  title?: string;
  className?: string;
  children?: ReactNode;
}) {
  return (
    <div
      className={`card-metric${tone ? ` is-${tone}` : ''}${className ? ` ${className}` : ''}`}
      title={title}
    >
      <span className="metric-label">{label}</span>
      <span className="metric-value mono">
        {value}
        {sub ? <span className="metric-sub">{sub}</span> : null}
      </span>
      {children}
      {note ? <span className="card-metric-note mono">{note}</span> : null}
    </div>
  );
}

function DiagnosticFact({ label, value }: { label: string; value: string }) {
  return (
    <span className="card-diagnostic">
      <span className="card-diagnostic-label">{label}</span>
      <span className="card-diagnostic-value mono">{value}</span>
    </span>
  );
}

function WebSocketTile({ state, history }: { state: DeviceState; history?: DeviceHistory }) {
  const { t } = useTranslation();
  const health = state.health;
  const rates = wsRates(history?.ring.toArray() ?? []);
  const directions = [
    {
      key: 'up',
      arrow: '↑',
      label: t('device.upload'),
      rate: trafficParts(rates.txBytes),
      messageRate: formatMessageRate(rates.txMessages),
      total: trafficParts(health.wsTxBytes),
      messageTotal: formatMessageCount(health.wsTxMessages),
    },
    {
      key: 'down',
      arrow: '↓',
      label: t('device.download'),
      rate: trafficParts(rates.rxBytes),
      messageRate: formatMessageRate(rates.rxMessages),
      total: trafficParts(health.wsRxBytes),
      messageTotal: formatMessageCount(health.wsRxMessages),
    },
  ];
  const rows = [
    { key: 'live', label: t('device.trafficLive') },
    { key: 'total', label: t('device.trafficTotal') },
  ] as const;

  return (
    <MetricTile
      className="card-ws-metric"
      label={t('system.wsSessions')}
      value={health.wsSessions ?? '—'}
    >
      <div className="card-ws-rows" role="group" aria-label={t('device.wsStats')}>
        {rows.map(({ key, label }) => (
          <div key={key} className={`card-ws-row is-${key}`}>
            <span className="card-ws-label">{label}</span>
            <span className="card-ws-values">
              {directions.map((direction) => {
                const bytes = key === 'live' ? direction.rate : direction.total;
                const messages =
                  key === 'live' ? direction.messageRate : direction.messageTotal;
                const bytesUnit = bytes
                  ? key === 'live'
                    ? `${bytes.unit}/s`
                    : bytes.unit
                  : '';
                const messageUnit =
                  messages === null
                    ? ''
                    : key === 'live'
                      ? t('device.wsMessageRate')
                      : t('device.wsMessageCount');
                return (
                  <span
                    key={direction.key}
                    className="card-ws-item mono"
                    title={direction.label}
                  >
                    <span aria-hidden>{direction.arrow}</span>
                    <span className="card-ws-number">{bytes?.number ?? '—'}</span>
                    <span className="card-ws-unit">{bytesUnit}</span>
                    <span className="card-ws-number">{messages ?? '—'}</span>
                    <span className="card-ws-unit">{messageUnit}</span>
                  </span>
                );
              })}
            </span>
          </div>
        ))}
      </div>
    </MetricTile>
  );
}

export function BasicInfo({
  entry,
  info,
  state,
  history,
  updatedAt,
  audioActive,
  status,
  provisional,
  serverPauseUntil,
  onOpenAttitude,
}: {
  entry: DeviceEntry;
  info: DeviceInfo;
  state: DeviceState;
  history?: DeviceHistory;
  updatedAt: number;
  audioActive: boolean;
  status?: SessionStatus;
  provisional?: boolean;
  serverPauseUntil?: number | null;
  onOpenAttitude?: () => void;
}) {
  const { t } = useTranslation();
  const samples = history?.ring.toArray() ?? [];
  const health = state.health;
  const levelValues = samples.map((sample) => sample.level);
  const total = info.heapTotal;
  const used = Math.max(total - health.heapFree, 0);
  const usedPct = total > 0 ? Math.min((used * 100) / total, 100) : 0;
  const heap = heapTier(usedPct);
  const heapTone = heap === 'ok' ? undefined : heap === 'tight' ? 'warn' : 'alarm';
  const heapAmount = heapPair(used, total);
  const heapValues = samples.map((sample) => Math.max(total - sample.heapFree, 0));
  const heapMin = t('device.heapMinNote', { value: heapBytes(health.heapMin, total) });
  const heapNote = heap === 'ok' ? heapMin : `${heapMin} · ${t(`device.heapTiers.${heap}`)}`;
  const temperatureValues = temperaturePoints(history).map((point) => point.v);
  const cpuLoadValues = cpuLoadPoints(history).map((point) => point.v);
  const temperatureTier = chipTempTier(health.temperatureC10);
  const temperatureTone =
    temperatureTier === 'critical' ? 'alarm' : temperatureTier === 'warn' ? 'warn' : undefined;
  const temperatureColor =
    temperatureTier === 'critical'
      ? 'var(--deck-alarm)'
      : temperatureTier === 'warn'
        ? 'var(--deck-warn)'
        : 'var(--deck-ok)';

  return (
    <section className="card-basic-info" aria-label={t('device.telemetry')}>
      <div className="card-identity">
        <span
          className="card-identity-id"
          title={entry.id}
          aria-label={`${t('device.deviceId')} ${entry.id}`}
        >
          <span className="card-identity-id-text mono">
            <span className="card-identity-label">{t('device.deviceId')}</span>{' '}
            {shortDeviceId(entry.id)}
          </span>
          <CopyValueButton value={entry.id} />
        </span>
        <span className="card-identity-mac mono" title={entry.mac}>
          <span className="card-identity-label">{t('link.mac')}</span> {entry.mac}
        </span>
        {status || provisional ? (
          <span className="card-identity-status">
            {status ? (
              <span className={`status-pill status-${status}`}>
                <span className="status-dot" />
                {t(`connection.${status}`)}
              </span>
            ) : null}
            {provisional ? (
              <span className="status-pill status-connecting">{t('device.provisional')}</span>
            ) : null}
          </span>
        ) : null}
      </div>
      <NowRow state={state} updatedAt={updatedAt} />
      <NetworkRow state={state} history={history} />
      <ServerRow
        state={state}
        address={
          entry.addresses[0] ?? (state.link.address ? `http://${state.link.address}` : null)
        }
        pauseUntil={serverPauseUntil}
      />
      <div className="card-metrics">
        <MetricTile
          label={t('system.heap')}
          value={heapAmount.used}
          sub={` / ${heapAmount.total}`}
          note={heapNote}
          tone={heapTone}
        >
          <div
            className="meter card-metric-meter"
            role="progressbar"
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(usedPct)}
            aria-label={t('device.heapUsage', { pct: Math.round(usedPct) })}
          >
            <div className="meter-fill" style={{ width: `${usedPct}%` }} />
          </div>
          <MiniBars
            values={heapValues}
            max={total}
            label={t('device.heapUsed')}
            color="var(--deck-accent)"
          />
        </MetricTile>
        <MetricTile
          label={t('diagnostics.chipTemperature')}
          value={formatChipTemperature(health.temperatureC10)}
          note={t('diagnostics.chipTemperatureShortNote')}
          tone={temperatureTone}
          title={t('diagnostics.chipTemperatureNote')}
        >
          <MiniBars
            values={temperatureValues}
            max={100}
            label={t('diagnostics.chipTemperature')}
            color={temperatureColor}
          />
        </MetricTile>
        <MetricTile
          label={t('diagnostics.cpuLoadShort')}
          value={formatCpuLoad(health.cpuLoad)}
          note={t('diagnostics.cpuLoadNote')}
          title={t('diagnostics.cpuLoadNote')}
        >
          <MiniBars
            values={cpuLoadValues}
            max={100}
            label={t('diagnostics.cpuLoadEstimate')}
            color="var(--deck-accent)"
          />
        </MetricTile>
        <MetricTile label={t('system.httpRequests')} value={health.served} />
        <MetricTile
          label={t('system.intents')}
          value={health.actions}
          note={t('device.droppedNote', { count: state.dropped })}
          tone={state.dropped > 0 ? 'warn' : undefined}
        />
        <WebSocketTile state={state} history={history} />
        {audioActive ? (
          <MetricTile label={t('overview.level')} value={`${state.level} LSB`}>
            <SegmentMeter
              segments={LEVEL_SEGMENTS}
              filled={levelSegments(state.level, levelValues)}
              tone="warn"
              label={t('overview.level')}
              className="card-vu-meter"
            />
          </MetricTile>
        ) : null}
      </div>
      <div className="card-diagnostics" role="group" aria-label={t('diagnostics.title')}>
        <DiagnosticFact
          label={t('diagnostics.chipRevision')}
          value={formatChipRevision(health.chipRevisionMajor, health.chipRevisionMinor)}
        />
        <DiagnosticFact
          label={t('diagnostics.resetReason')}
          value={formatResetReason(t, health.resetReason)}
        />
        <DiagnosticFact
          label={t('diagnostics.crashedBoots')}
          value={formatCrashedBoots(health.crashedBoots)}
        />
        <DiagnosticFact
          label={t('diagnostics.secondCoreStack')}
          value={formatStackPeak(health.stackUsed, health.stackTotal)}
        />
      </div>
      <div className="card-basic-foot">
        <DeviceMotionSummary state={state} compact onOpen={onOpenAttitude} />
      </div>
    </section>
  );
}

function SectionBody({
  section,
  entry,
  info,
  state,
  history,
  session,
  media,
  updatedAt,
  online,
  status,
  provisional,
  views,
  serverPauseUntil,
  send,
  sameOrigin,
  onEdit,
  onRemove,
  onOpenAttitude,
  canServerControl,
  canServerConfig,
  onRequestServerStop,
}: {
  section: SectionId;
  entry: DeviceEntry;
  info: DeviceInfo;
  state: DeviceState;
  history?: DeviceHistory;
  session: DeviceSession;
  media: MediaSnapshot;
  updatedAt: number;
  online: boolean;
  views?: readonly View[];
  status?: SessionStatus;
  provisional?: boolean;
  serverPauseUntil?: number | null;
  send: ActionSender;
  sameOrigin: boolean;
  onEdit: () => void;
  onRemove: () => void;
  onOpenAttitude?: () => void;
  canServerControl?: boolean;
  canServerConfig?: boolean;
  onRequestServerStop?: (mode: ServerStopMode) => void;
}) {
  const { t } = useTranslation();
  const group: SectionGroup = groupOfSection(section);
  const fallback = <SectionFallback label={t('connection.connecting')} />;
  if (section === 'basic-info') {
    return (
      <BasicInfo
        entry={entry}
        info={info}
        state={state}
        history={history}
        updatedAt={updatedAt}
        audioActive={audioLevelActive(state, media)}
        status={status}
        provisional={provisional}
        serverPauseUntil={serverPauseUntil}
        onOpenAttitude={onOpenAttitude}
      />
    );
  }
  if (section === 'server') {
    return (
      <ServerPanel
        entry={entry}
        state={state}
        send={send}
        online={online}
        pauseUntil={serverPauseUntil}
        sameOrigin={sameOrigin}
        canControl={canServerControl}
        canConfig={canServerConfig}
        onRequestStop={onRequestServerStop ?? (() => undefined)}
      />
    );
  }
  if (section === 'environment') {
    return <EnvironmentPanel state={state} send={send} />;
  }
  if (section === 'clock') {
    return <ClockPanel state={state} send={send} />;
  }
  if (group === 'files') {
    return (
      <Suspense fallback={fallback}>
        <FilesPanel session={session} online={online} state={state} send={send} compact />
      </Suspense>
    );
  }
  if (section === 'mirror' || section === 'scene') {
    const RemotePage = section === 'mirror' ? RemoteMirrorPage : RemoteScenePage;
    return (
      <Suspense fallback={fallback}>
        <RemotePage
          entry={entry}
          compact
          display={{ state, send, online, views }}
        />
      </Suspense>
    );
  }
  if (group === 'display') {
    return (
      <Suspense fallback={fallback}>
        <DisplaySectionContent
          section={section}
          state={state}
          send={send}
          online={online}
          views={views}
        />
      </Suspense>
    );
  }
  if (group === 'media') {
    return (
      <Suspense fallback={fallback}>
        <MediaSectionContent
          section={section}
          session={session}
          state={state}
          history={history}
          send={send}
          online={online}
        />
      </Suspense>
    );
  }
  if (group === 'attitude') {
    return (
      <Suspense fallback={fallback}>
        <AttitudeSectionContent section={section} state={state} />
      </Suspense>
    );
  }
  return (
    <Suspense fallback={fallback}>
      <SystemSectionContent
        section={section}
        entry={entry}
        info={info}
        state={state}
        send={send}
        sameOrigin={sameOrigin}
        onEdit={onEdit}
        onRemove={onRemove}
        online={online}
      />
    </Suspense>
  );
}

function SectionHeading({
  id,
  title,
  collapsed,
  leading,
  children,
}: {
  id: SectionId;
  title: string;
  collapsed?: boolean;
  leading?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <div className="card-section-head">
      {leading}
      <span className="card-section-title-icon" aria-hidden>
        <SectionGlyph id={id} size={14} />
      </span>
      <Text component="h3" className="card-section-title" m={0}>
        {title}
      </Text>
      <span className="card-section-head-actions" data-collapsed={collapsed ? 'true' : undefined}>
        {children}
      </span>
    </div>
  );
}

/** Card-resident sections: an icon bar switches a transient section and pins any number for reordering. */
export function DeviceCardSections({
  entry,
  info,
  state,
  history,
  session,
  media,
  updatedAt,
  online,
  views,
  available,
  activeId,
  status,
  provisional,
  serverPauseUntil,
  prefs,
  onActivate,
  onTogglePin,
  onToggleCollapse,
  onMovePinned,
  onReorderPinned,
  onSetHidden,
  onEdit,
  onRemove,
  onOpenAttitude,
  canServerControl,
  canServerConfig,
  onRequestServerStop,
  send,
}: {
  entry: DeviceEntry;
  info: DeviceInfo;
  state: DeviceState;
  history?: DeviceHistory;
  session: DeviceSession;
  media: MediaSnapshot;
  updatedAt: number;
  online: boolean;
  views?: readonly View[];
  available: readonly SectionId[];
  activeId: SectionId | null;
  status?: SessionStatus;
  provisional?: boolean;
  serverPauseUntil?: number | null;
  prefs: CardSectionPrefs;
  onActivate: (id: SectionId) => void;
  onTogglePin: (id: SectionId) => void;
  onToggleCollapse: (id: SectionId) => void;
  onMovePinned: (id: SectionId, delta: number) => void;
  onReorderPinned: (source: SectionId, target: SectionId) => void;
  onSetHidden: (hidden: boolean) => void;
  onEdit: () => void;
  onRemove: () => void;
  onOpenAttitude?: () => void;
  canServerControl?: boolean;
  canServerConfig?: boolean;
  onRequestServerStop?: (mode: ServerStopMode) => void;
  send: ActionSender;
}) {
  const { t } = useTranslation();
  const now = useNow();
  const [dragId, setDragId] = useState<SectionId | null>(null);
  const [overId, setOverId] = useState<SectionId | null>(null);
  const availableSet = new Set(available);
  const pinned = prefs.pinned.filter((id): id is SectionId => availableSet.has(id as SectionId));
  const current = activeId;
  const temporary = !prefs.hidden && current && !pinned.includes(current) ? current : null;
  const sameOrigin = entry.addresses.some((address) => isSameOrigin(address));

  const reveal = () => {
    if (prefs.hidden) {
      onSetHidden(false);
    }
  };
  const activate = (id: SectionId) => {
    reveal();
    onActivate(id);
  };
  const togglePin = (id: SectionId) => {
    reveal();
    onTogglePin(id);
  };

  if (available.length === 0) {
    return null;
  }

  const titleOf = (id: SectionId) => t(`device.sectionGroups.${TITLE_KEYS[id]}`);
  const clearDrag = () => {
    setDragId(null);
    setOverId(null);
  };
  const startDrag = (event: DragEvent<HTMLButtonElement>, id: SectionId) => {
    event.stopPropagation();
    event.dataTransfer?.setData('application/x-vanling-section', id);
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'move';
    }
    setDragId(id);
  };
  const dragOver = (event: DragEvent<HTMLElement>, id: SectionId) => {
    const source = dragId;
    if (!source || source === id) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    if (overId !== id) {
      setOverId(id);
    }
  };
  const drop = (event: DragEvent<HTMLElement>, id: SectionId) => {
    event.preventDefault();
    event.stopPropagation();
    const source =
      dragId ??
      (event.dataTransfer?.getData('application/x-vanling-section') as SectionId | undefined);
    if (source && source !== id && availableSet.has(source)) {
      onReorderPinned(source, id);
    }
    clearDrag();
  };

  const renderBody = (id: SectionId) => (
    <div className="card-section-body">
      <SectionBody
        section={id}
        entry={entry}
        info={info}
        state={state}
        history={history}
        session={session}
        media={media}
        updatedAt={updatedAt}
        online={online}
        status={status}
        provisional={provisional}
        views={views}
        serverPauseUntil={serverPauseUntil}
        send={send}
        sameOrigin={sameOrigin}
        onEdit={onEdit}
        onRemove={onRemove}
        onOpenAttitude={onOpenAttitude}
        canServerControl={canServerControl}
        canServerConfig={canServerConfig}
        onRequestServerStop={onRequestServerStop}
      />
    </div>
  );

  const groups: SectionGroup[] = [];
  for (const id of available) {
    const group = groupOfSection(id);
    if (groups[groups.length - 1] !== group) {
      groups.push(group);
    }
  }

  return (
    <div className="device-card-sections" data-active={current ?? ''}>
      <div className="card-section-bar" role="group" aria-label={t('device.sections')}>
        {available.map((id) => {
          const sensor = id === 'environment' || id === 'clock' ? id : null;
          const stateKey = sensor ? capabilityStateKey(state, sensor) : null;
          const availability = sensor ? capabilityAvailability(state, sensor) : 0;
          return (
            <SectionIconButton
              key={id}
              id={id}
              label={titleOf(id)}
              stateLabel={stateKey ? t(stateKey) : null}
              stateClass={
                availability === 2
                  ? ' is-warn'
                  : availability === 1
                    ? ' is-unavailable'
                    : ''
              }
              pinned={pinned.includes(id)}
              active={current === id}
              running={sectionRunning(id, state, media)}
              countdown={
                id === 'server'
                  ? serverPauseCountdown(state.server, serverPauseUntil, now)
                  : 0
              }
              onActivate={() => activate(id)}
              onTogglePin={() => togglePin(id)}
            />
          );
        })}
        <button
          type="button"
          className="card-section-icon card-section-visibility"
          data-hidden={prefs.hidden ? 'true' : 'false'}
          aria-label={prefs.hidden ? t('device.showAllSections') : t('device.hideAllSections')}
          aria-pressed={prefs.hidden}
          title={prefs.hidden ? t('device.showAllSections') : t('device.hideAllSections')}
          onClick={() => onSetHidden(!prefs.hidden)}
        >
          {prefs.hidden ? <EyeIcon size={15} /> : <EyeOffIcon size={15} />}
        </button>
      </div>

      {temporary ? (
        <section className="card-section card-section-temp" data-section-id={temporary}>
          <SectionHeading id={temporary} title={titleOf(temporary)}>
            <ActionIcon
              size="xs"
              variant="subtle"
              color="gray"
              aria-label={t('device.pinSection', { name: titleOf(temporary) })}
              title={t('device.pinSection', { name: titleOf(temporary) })}
              onClick={() => togglePin(temporary)}
            >
              <PinIcon size={13} />
            </ActionIcon>
          </SectionHeading>
          {renderBody(temporary)}
        </section>
      ) : null}

      {!prefs.hidden && pinned.length > 0 ? (
        <div className="card-pinned-sections" aria-label={t('device.pinnedSections')}>
          {pinned.map((id, index) => {
            const collapsed = prefs.collapsed.includes(id);
            const isActive = current === id;
            return (
              <section
                key={id}
                className={`card-section card-section-pinned${isActive ? ' is-active' : ''}${
                  dragId === id ? ' dragging' : ''
                }${overId === id ? ' drop-target' : ''}`}
                data-section-id={id}
                onDragOver={(event) => dragOver(event, id)}
                onDrop={(event) => drop(event, id)}
              >
                <SectionHeading
                  id={id}
                  title={titleOf(id)}
                  collapsed={collapsed}
                  leading={
                    <button
                      type="button"
                      className="card-section-drag"
                      draggable
                      aria-label={t('device.dragSection', { name: titleOf(id) })}
                      title={t('device.dragSection', { name: titleOf(id) })}
                      onDragStart={(event) => startDrag(event, id)}
                      onDragEnd={clearDrag}
                    >
                      <DragIcon size={14} />
                    </button>
                  }
                >
                  <ActionIcon
                    size="xs"
                    variant={collapsed ? 'subtle' : 'light'}
                    color="gray"
                    aria-label={
                      collapsed
                        ? t('device.expandSection', { name: titleOf(id) })
                        : t('device.collapseSection', { name: titleOf(id) })
                    }
                    title={
                      collapsed
                        ? t('device.expandSection', { name: titleOf(id) })
                        : t('device.collapseSection', { name: titleOf(id) })
                    }
                    onClick={() => onToggleCollapse(id)}
                  >
                    {collapsed ? <ChevronDownIcon size={13} /> : <ChevronUpIcon size={13} />}
                  </ActionIcon>
                  <ActionIcon
                    size="xs"
                    variant="subtle"
                    color="gray"
                    disabled={index === 0}
                    aria-label={t('device.moveSectionUp', { name: titleOf(id) })}
                    title={t('device.moveSectionUp', { name: titleOf(id) })}
                    onClick={() => onMovePinned(id, -1)}
                  >
                    <ArrowUpIcon size={13} />
                  </ActionIcon>
                  <ActionIcon
                    size="xs"
                    variant="subtle"
                    color="gray"
                    disabled={index === pinned.length - 1}
                    aria-label={t('device.moveSectionDown', { name: titleOf(id) })}
                    title={t('device.moveSectionDown', { name: titleOf(id) })}
                    onClick={() => onMovePinned(id, 1)}
                  >
                    <ArrowDownIcon size={13} />
                  </ActionIcon>
                  <ActionIcon
                    size="xs"
                    variant="subtle"
                    color="gray"
                    aria-label={t('device.unpinSection', { name: titleOf(id) })}
                    title={t('device.unpinSection', { name: titleOf(id) })}
                    onClick={() => onTogglePin(id)}
                  >
                    <PinIcon size={13} />
                  </ActionIcon>
                </SectionHeading>
                {collapsed ? null : renderBody(id)}
              </section>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}

