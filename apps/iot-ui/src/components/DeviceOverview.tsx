import { Badge, Button, Group, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { hasCapability } from '../capabilities';
import { lampActive, lightActions, screenLit } from '../deviceActions';
import {
  chipTempTier,
  formatChipTemperature,
  formatCpuLoad,
  formatDuration,
  formatUpdated,
} from '../deviceMetrics';
import { useNow } from '../hooks';
import {
  activeMediaTasks,
  mediaActiveTasks,
  useMediaController,
  useMediaSnapshot,
  type MediaSnapshot,
  type MediaTask,
} from '../mediaController';
import { heapPair, type SeriesPoint } from '../ring';
import {
  AUDIO_PHASES,
  DISPLAY_POLICIES,
  PHASES,
  PLAYBACK_PHASES,
  ROLE_LAMP,
  ROLE_SCREEN,
  type Action,
  type DeviceInfo,
  type DeviceState,
} from '../schemas';
import type { DeviceSession } from '../session';
import { heapUsagePoints, levelPoints, rssiPoints, temperaturePoints } from '../telemetry';
import { CommandFeedback } from './CommandFeedback';
import { DeviceControls, reportFeedback } from './DeviceControls';
import { ChevronRightIcon } from './Icons';
import { Sparkline } from './Sparkline';

const RECENT_WINDOW_MS = 60_000;
const PLAYBACK_TASKS: readonly MediaTask[] = [
  'file',
  'talk',
  'playback',
  'deviceRecordingPlayback',
  'localRecordingPlayback',
];
const AUDIO_TASKS: readonly MediaTask[] = [
  'listen',
  'talk',
  'recording',
  'deviceRecording',
  'deviceRecordingPlayback',
  'localRecordingPlayback',
];

function recentValues(points: readonly SeriesPoint[], now: number): number[] {
  const from = now - RECENT_WINDOW_MS;
  const values: number[] = [];
  for (const point of points) {
    if (point.t >= from && point.t <= now && Number.isFinite(point.v)) {
      values.push(point.v);
    }
  }
  return values;
}

function taskLabels(
  tasks: readonly MediaTask[],
  selected: readonly MediaTask[],
  t: (key: string) => string,
): string[] {
  return tasks
    .filter((task) => selected.includes(task))
    .map((task) => t(`tasks.names.${task}`));
}

function tabSummary(
  tab: { id: string },
  state: DeviceState,
  info: DeviceInfo,
  media: MediaSnapshot,
  t: (key: string, options?: Record<string, unknown>) => string,
): string | null {
  const parts: string[] = [];
  switch (tab.id) {
    case 'monitor': {
      if (hasCapability(state, 'network') && state.link.rssi !== null) {
        parts.push(`${state.link.rssi} dBm`);
      }
      if (info.heapTotal > 0) {
        const used = Math.max(info.heapTotal - state.health.heapFree, 0);
        parts.push(heapPair(used, info.heapTotal).used);
      }
      break;
    }
    case 'display': {
      if (state.roles.includes(ROLE_SCREEN)) {
        parts.push(`${t('display.backlight')} ${state.backlight}%`);
        if (state.display) {
          const policy = DISPLAY_POLICIES[state.display.policy] ?? 'sync';
          parts.push(t(`display.policies.${policy}`));
          parts.push(t(state.display.panelPresent ? 'display.panelPresent' : 'display.panelAbsent'));
        }
      }
      const lamps = state.roles.filter((role) => role === ROLE_LAMP).length;
      if (lamps > 0) {
        const on = state.roles.filter((role, index) => role === ROLE_LAMP && lampActive(state, index)).length;
        parts.push(t('display.lampsSummary', { on, total: lamps }));
      }
      break;
    }
    case 'media': {
      const active = mediaActiveTasks(media, state);
      if (active.length > 0) {
        parts.push(...active.map((task) => t(`tasks.names.${task}`)));
      } else {
        if (hasCapability(state, 'playback')) {
          parts.push(t(`phases.playback.${PLAYBACK_PHASES[state.playback] ?? 'idle'}`));
        }
        if (hasCapability(state, 'audio')) {
          parts.push(t(`phases.audio.${AUDIO_PHASES[state.audio] ?? 'idle'}`));
        }
        if (hasCapability(state, 'camera')) {
          parts.push(t('overview.caps.camera'));
        }
      }
      break;
    }
    case 'attitude': {
      if (hasCapability(state, 'motion')) {
        parts.push(
          `${state.motion.tilt.map((value) => (value / 10).toFixed(0)).join(' / ')}°`,
        );
      } else {
        parts.push(t('state.absent'));
      }
      break;
    }
    case 'system': {
      if (hasCapability(state, 'network')) {
        parts.push(state.link.ssid || t('common.none'));
        parts.push(state.link.address ?? t('common.none'));
      } else {
        parts.push(info.chip);
      }
      break;
    }
    case 'modules':
      parts.push(t('device.genericBadge'));
      break;
    default:
      break;
  }
  return parts.length > 0 ? parts.join(' · ') : null;
}

function StatusCard({
  title,
  value,
  badge,
  badgeColor = 'gray',
  detail,
  trend,
  onClick,
}: {
  title: string;
  value: string;
  badge?: string;
  badgeColor?: string;
  detail?: string;
  trend?: {
    values: readonly number[];
    color: string;
    label: string;
    min?: number;
    max?: number;
  };
  onClick?: () => void;
}) {
  const body = (
    <>
      <span className="overview-card-head">
        <span className="overview-card-title">{title}</span>
        {badge ? (
          <Badge size="xs" variant="light" color={badgeColor}>
            {badge}
          </Badge>
        ) : null}
      </span>
      <span className="overview-card-value mono">{value}</span>
      {trend ? (
        <Sparkline
          values={trend.values}
          color={trend.color}
          height={30}
          min={trend.min}
          max={trend.max}
          label={trend.label}
          className="overview-card-trend"
        />
      ) : null}
      {detail ? <span className="overview-card-detail">{detail}</span> : null}
    </>
  );
  return onClick ? (
    <button type="button" className="panel overview-card" onClick={onClick}>
      {body}
    </button>
  ) : (
    <section className="panel overview-card">{body}</section>
  );
}

/** Overview: capability-aware summary, quick actions, live cards, active tasks and section entry points. */
export function DeviceOverview({
  info,
  state,
  session,
  tabs,
  onSelect,
  online = true,
}: {
  info: DeviceInfo;
  state: DeviceState;
  session: DeviceSession;
  tabs: readonly { id: string; selection: string; label: string }[];
  onSelect: (selection: string) => void;
  online?: boolean;
}) {
  const { t } = useTranslation();
  const now = useNow();
  const controller = useMediaController(session);
  const media = useMediaSnapshot(controller);
  const mediaTasks = mediaActiveTasks(media, state);
  const activeTasks = activeMediaTasks(media, state).length;
  const network = hasCapability(state, 'network');
  const audio = hasCapability(state, 'audio');
  const playback = hasCapability(state, 'playback');
  const display = state.roles.includes(ROLE_SCREEN) || state.roles.includes(ROLE_LAMP);
  const link = state.link;
  const phase = PHASES[link.phase] ?? 'off';
  const health = state.health;
  const tempTier = chipTempTier(health.temperatureC10);
  const tempBadge =
    tempTier === 'critical'
      ? t('device.health.attention.chip-temp-critical')
      : tempTier === 'warn'
        ? t('device.health.attention.chip-temp-warn')
        : undefined;
  const used = Math.max(info.heapTotal - health.heapFree, 0);
  const usedPct = info.heapTotal > 0 ? Math.min((used * 100) / info.heapTotal, 100) : 0;
  const heapAmount = heapPair(used, info.heapTotal);
  const modules = tabs.filter((tab) => tab.id !== 'overview');
  const deviceId = session.getEntry().id;
  const monitorTab = tabs.find((tab) => tab.id === 'monitor');
  const displayTab = tabs.find((tab) => tab.id === 'display');
  const mediaTab = tabs.find((tab) => tab.id === 'media');
  const history = (session as { history?: DeviceSession['history'] }).history;
  const networkSummary = `${link.ssid || t('common.none')} · ${link.address ?? t('common.none')} · ${
    link.rssi === null ? '—' : `${link.rssi} dBm`
  }`;
  const audioLabels = taskLabels(mediaTasks, AUDIO_TASKS, t);
  const playbackLabels = taskLabels(mediaTasks, PLAYBACK_TASKS, t);
  const mediaLabels = mediaTasks.map((task) => t(`tasks.names.${task}`));
  const lampTotal = state.roles.filter((role) => role === ROLE_LAMP).length;
  const lampOn = state.roles.filter((role, index) => role === ROLE_LAMP && lampActive(state, index)).length;
  const hasScreen = state.roles.includes(ROLE_SCREEN);
  const displayParts = [
    ...(hasScreen ? [`${t('display.backlight')} ${state.backlight}%`] : []),
    ...(hasScreen && state.display
      ? [
          t(
            `display.policies.${DISPLAY_POLICIES[state.display.policy] ?? 'sync'}`,
          ),
          t(state.display.panelPresent ? 'display.panelPresent' : 'display.panelAbsent'),
        ]
      : []),
    ...(lampTotal > 0 ? [t('display.lampsSummary', { on: lampOn, total: lampTotal })] : []),
  ];
  const displaySummary = displayParts.join(' · ');
  const displayBadge = screenLit(state) || lampOn > 0 ? t('overview.lit') : t('overview.dark');

  const send = (actions: Action | Action[]) => {
    if (!online) {
      reportFeedback('offline', deviceId);
      return;
    }
    const list = Array.isArray(actions) ? actions : [actions];
    if (list.length === 0) {
      reportFeedback('unsupported', deviceId);
      return;
    }
    let ok = true;
    for (const action of list) {
      ok = session.sendAction(action) && ok;
    }
    reportFeedback(ok ? 'sent' : 'failed', deviceId);
  };
  const sendLights = (on: boolean) => send(lightActions(state, on));
  const toggleMute = () =>
    send({ op: 'playback', action: 'mute', muted: !state.muted });

  return (
    <Stack gap="md" className="device-overview">
      <section className="panel overview-summary" aria-label={t('overview.status')}>
        <div className="overview-facts">
          {network ? (
            <div className="overview-fact">
              <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
                {t('overview.link')}
              </Text>
              <Group gap="xs" wrap="wrap">
                <Badge
                  size="xs"
                  variant="light"
                  color={phase === 'connected' ? 'teal' : phase === 'failed' ? 'red' : 'gray'}
                >
                  {t(`link.phases.${phase}`)}
                </Badge>
                <Text
                  size="sm"
                  className="mono overview-fact-value"
                  title={networkSummary}
                >
                  {networkSummary}
                </Text>
              </Group>
            </div>
          ) : null}
          {info.heapTotal > 0 ? (
            <div className="overview-fact">
              <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
                {t('system.heap')}
              </Text>
              <Text size="sm" className="mono">
                {heapAmount.used}
                <Text span size="xs" c="dimmed" className="mono">
                  {' '}
                  / {heapAmount.total}
                </Text>
              </Text>
              <div className="meter">
                <div className="meter-fill" style={{ width: `${usedPct}%` }} />
              </div>
            </div>
          ) : null}
          <div className="overview-fact">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {t('system.uptime')}
            </Text>
            <Text size="sm" className="mono">
              {formatDuration(health.uptime)}
            </Text>
            <Text size="xs" c="dimmed" className="mono">
              {health.clock ? `${health.clock} MHz` : t('common.unknown')}
            </Text>
          </div>
          <div className="overview-fact">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {t('diagnostics.chipTemperature')}
            </Text>
            <Group gap="xs" wrap="wrap">
              <Text size="sm" className="mono" title={t('diagnostics.chipTemperatureNote')}>
                {formatChipTemperature(health.temperatureC10)}
              </Text>
              {tempBadge ? (
                <Badge
                  size="xs"
                  variant="light"
                  color={tempTier === 'critical' ? 'red' : 'yellow'}
                >
                  {tempBadge}
                </Badge>
              ) : null}
            </Group>
          </div>
          <div className="overview-fact">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {t('diagnostics.cpuLoadEstimate')}
            </Text>
            <Text size="sm" className="mono">
              {formatCpuLoad(health.cpuLoad)}
            </Text>
          </div>
          {audio ? (
            <div className="overview-fact">
              <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
                {t('overview.audio')}
              </Text>
              <Badge size="xs" variant="light" color={audioLabels.length > 0 ? 'teal' : 'gray'}>
                {audioLabels.length > 0
                  ? audioLabels.join(' · ')
                  : t(`phases.audio.${AUDIO_PHASES[state.audio] ?? 'idle'}`)}
              </Badge>
            </div>
          ) : null}
          {playback ? (
            <div className="overview-fact">
              <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
                {t('overview.playback')}
              </Text>
              <Group gap="xs" wrap="wrap">
                <Badge size="xs" variant="light" color={playbackLabels.length > 0 ? 'teal' : 'gray'}>
                  {playbackLabels.length > 0
                    ? playbackLabels.join(' · ')
                    : t(`phases.playback.${PLAYBACK_PHASES[state.playback] ?? 'idle'}`)}
                </Badge>
                {state.muted ? (
                  <Badge size="xs" variant="light" color="yellow">
                    {t('overview.mutedBadge')}
                  </Badge>
                ) : null}
              </Group>
            </div>
          ) : null}
          <div className="overview-fact">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {t('device.updated')}
            </Text>
            <Text size="sm" className="mono">
              {formatUpdated(t, now, session.getSnapshot?.()?.updatedAt ?? now)}
            </Text>
          </div>
        </div>
      </section>

      <section aria-label={t('overview.quickActions')} className="overview-actions-section">
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
          {t('overview.quickActions')}
        </Text>
        <Group gap="xs" wrap="wrap" align="center" className="overview-actions">
          {playback ? (
            <Button
              size="compact-xs"
              variant="light"
              color={state.muted ? 'yellow' : 'gray'}
              disabled={!online}
              onClick={toggleMute}
            >
              {t(state.muted ? 'deviceList.unmute' : 'deviceList.mute')}
            </Button>
          ) : null}
          {display ? (
            <>
              <Button
                size="compact-xs"
                variant="light"
                color="gray"
                disabled={!online}
                onClick={() => sendLights(true)}
              >
                {t('deviceList.lightsOn')}
              </Button>
              <Button
                size="compact-xs"
                variant="light"
                color="gray"
                disabled={!online}
                onClick={() => sendLights(false)}
              >
                {t('deviceList.lightsOff')}
              </Button>
            </>
          ) : null}
          <CommandFeedback scope={deviceId} />
        </Group>
      </section>

      <section className="overview-cards" aria-label={t('overview.trend')}>
        {network ? (
          <StatusCard
            title={t('overview.link')}
            value={
              link.rssi === null
                ? t('common.unknown')
                : `${link.rssi} dBm`
            }
            badge={t(`link.phases.${phase}`)}
            badgeColor={phase === 'connected' ? 'teal' : phase === 'failed' ? 'red' : 'gray'}
            detail={networkSummary}
            trend={{
              values: recentValues(rssiPoints(history), now),
              color: 'var(--deck-ok)',
              label: t('link.signal'),
              min: -95,
              max: -30,
            }}
            onClick={monitorTab ? () => onSelect(monitorTab.selection) : undefined}
          />
        ) : null}
        {info.heapTotal > 0 ? (
          <StatusCard
            title={t('system.heap')}
            value={`${Math.round(usedPct)}% · ${heapAmount.used}`}
            detail={`${heapAmount.used} / ${heapAmount.total}`}
            trend={{
              values: recentValues(heapUsagePoints(history, info.heapTotal), now),
              color: 'var(--deck-accent)',
              label: t('system.heap'),
              min: 0,
              max: 100,
            }}
            onClick={monitorTab ? () => onSelect(monitorTab.selection) : undefined}
          />
        ) : null}
        <StatusCard
          title={t('diagnostics.chipTemperature')}
          value={formatChipTemperature(health.temperatureC10)}
          badge={tempBadge}
          badgeColor={tempTier === 'critical' ? 'red' : 'yellow'}
          detail={t('diagnostics.chipTemperatureNote')}
          trend={{
            values: recentValues(temperaturePoints(history), now),
            color:
              tempTier === 'critical'
                ? 'var(--deck-alarm)'
                : tempTier === 'warn'
                  ? 'var(--deck-warn)'
                  : 'var(--deck-ok)',
            label: t('diagnostics.chipTemperature'),
            min: 0,
            max: 100,
          }}
          onClick={monitorTab ? () => onSelect(monitorTab.selection) : undefined}
        />
        {audio ? (
          <StatusCard
            title={t('overview.audio')}
            value={
              audioLabels.length > 0
                ? audioLabels.join(' · ')
                : t('overview.idle')
            }
            badge={`${state.level}`}
            badgeColor={audioLabels.length > 0 ? 'teal' : 'gray'}
            detail={t('overview.level')}
            trend={{
              values: recentValues(levelPoints(history), now),
              color: 'var(--deck-warn)',
              label: t('overview.level'),
            }}
            onClick={mediaTab ? () => onSelect(mediaTab.selection) : undefined}
          />
        ) : null}
        {display ? (
          <StatusCard
            title={t('display.summary')}
            value={displaySummary}
            badge={displayBadge}
            badgeColor={displayBadge === t('overview.lit') ? 'teal' : 'gray'}
            onClick={displayTab ? () => onSelect(displayTab.selection) : undefined}
          />
        ) : null}
      </section>

      {activeTasks > 0 ? (
        <section className="overview-tasks">
          <DeviceControls session={session} state={state} />
        </section>
      ) : null}
      {mediaLabels.length > 0 ? (
        <Text size="xs" c="dimmed" className="overview-media-line">
          {t('overview.media')}: {mediaLabels.join(' · ')}
        </Text>
      ) : null}

      {modules.length > 0 ? (
        <section aria-label={t('device.modules')}>
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
            {t('device.modules')}
          </Text>
          <div className="overview-modules">
            {modules.map((tab) => {
              const summary = tabSummary(tab, state, info, media, t);
              return (
                <button
                  key={tab.id}
                  type="button"
                  className="panel overview-module"
                  onClick={() => onSelect(tab.selection)}
                >
                  <span className="overview-module-head">
                    <span className="overview-module-title">{tab.label}</span>
                    <span className="overview-module-arrow" aria-hidden>
                      <ChevronRightIcon size={14} />
                    </span>
                  </span>
                  {summary ? (
                    <span className="overview-module-summary">{summary}</span>
                  ) : null}
                </button>
              );
            })}
          </div>
        </section>
      ) : null}
    </Stack>
  );
}
