import { Badge, Group, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import type { DeviceHistory } from '../ring';
import type { DeviceSession } from '../session';
import {
  AUDIO_PHASES,
  BACKED,
  LIGHT_MODES,
  PHASES,
  PLAYBACK_PHASES,
  ROLE_LAMP,
  ROLE_SCREEN,
  type DeviceInfo,
  type DeviceState,
} from '../schemas';
import { DeviceControls } from './DeviceControls';
import { DeviceFacts } from './DeviceFacts';
import { Sparkline } from './Sparkline';

const caps = [
  ['motion', BACKED.motion],
  ['audio', BACKED.audio],
  ['playback', BACKED.playback],
  ['camera', BACKED.camera],
  ['network', BACKED.network],
] as const;

/** Live controls, telemetry history, capability readout and structured device facts. */
export function DeviceOverview({
  entry,
  info,
  state,
  session,
  online,
  manifestVersion,
  summaryAbove = false,
}: {
  entry: DeviceEntry;
  info: DeviceInfo;
  state: DeviceState;
  session: DeviceSession;
  online: boolean;
  manifestVersion?: number;
  summaryAbove?: boolean;
}) {
  return (
    <Stack gap="md" className="device-overview">
      {!summaryAbove ? (
        <DeviceControls session={session} state={state} online={online} detailed />
      ) : null}
      <Telemetry info={info} state={state} history={session.history} hideTelemetry={summaryAbove} />
      <section className="panel facts-panel">
        <DeviceFacts entry={entry} info={info} state={state} manifestVersion={manifestVersion} />
      </section>
    </Stack>
  );
}

function Telemetry({
  info,
  state,
  history,
  hideTelemetry,
}: {
  info: DeviceInfo;
  state: DeviceState;
  history?: DeviceHistory;
  hideTelemetry: boolean;
}) {
  const { t } = useTranslation();
  const link = state.link;
  const phase = PHASES[link.phase] ?? 'off';
  const health = state.health;
  const samples = history?.ring.toArray() ?? [];
  const heapValues = samples.map((sample) => sample.heapFree);
  const rssiValues = samples
    .map((sample) => sample.rssi)
    .filter((value): value is number => value !== null);
  const levelValues = samples.map((sample) => sample.level);
  const used = Math.max(info.heapTotal - health.heapFree, 0);
  const usedPct = info.heapTotal > 0 ? Math.min((used * 100) / info.heapTotal, 100) : 0;
  const audio = (state.backed & BACKED.audio) !== 0;
  const playback = (state.backed & BACKED.playback) !== 0;
  const lastRssi = rssiValues[rssiValues.length - 1];

  return (
    <div className="bento-grid">
      {!hideTelemetry ? (
        <>
          <section className="panel span-2 overview-link">
            <Group justify="space-between" wrap="nowrap" gap="sm">
              <Group gap="sm" wrap="nowrap" style={{ minWidth: 0 }}>
                <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
                  {t('overview.link')}
                </Text>
                <Text size="sm" className="mono" truncate>
                  {link.ssid || t('common.none')} · {link.address ?? t('common.none')} ·{' '}
                  {link.rssi === null ? '—' : `${link.rssi} dBm`}
                </Text>
              </Group>
              <Badge
                color={phase === 'connected' ? 'teal' : phase === 'failed' ? 'red' : 'gray'}
                variant="light"
              >
                {t(`link.phases.${phase}`)}
              </Badge>
            </Group>
          </section>

          <section className="panel metric-panel">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {t('system.heap')}
            </Text>
            <Text className="metric-big mono">
              {kib(used)}
              <Text span size="xs" c="dimmed" className="mono">
                {' '}
                / {kib(info.heapTotal)}
              </Text>
            </Text>
            <div className="meter">
              <div className="meter-fill" style={{ width: `${usedPct}%` }} />
            </div>
            <Sparkline
              values={heapValues}
              label={t('system.heapFree')}
              color="var(--deck-accent)"
            />
          </section>

          <section className="panel metric-panel">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {t('link.signal')}
            </Text>
            <Text className="metric-big mono">
              {link.rssi === null ? '—' : `${link.rssi}`}
              <Text span size="xs" c="dimmed">
                {' '}
                dBm
              </Text>
            </Text>
            <Sparkline
              values={rssiValues}
              min={-95}
              max={-30}
              label={t('link.signal')}
              color={lastRssi !== undefined && lastRssi < -70 ? 'var(--deck-warn)' : 'var(--deck-ok)'}
            />
          </section>

          <section className="panel metric-panel">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {t('overview.level')}
            </Text>
            <Text className="metric-big mono">
              {state.level}
              <Text span size="xs" c="dimmed">
                {' '}
                LSB
              </Text>
            </Text>
            <Sparkline
              values={levelValues}
              label={t('overview.level')}
              color="var(--deck-warn)"
            />
          </section>

          <section className="panel metric-panel">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {t('system.uptime')}
            </Text>
            <Text className="metric-big mono">{duration(health.uptime)}</Text>
            <Text size="xs" c="dimmed" className="mono">
              {t('overview.dropped')} {state.dropped}
            </Text>
          </section>
        </>
      ) : null}

      <section className="panel">
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
          {t('overview.status')}
        </Text>
        <Stack gap={4}>
          <Row label={t('system.chip')} value={info.chip} />
          <Row label={t('system.firmware')} value={info.fw} />
          <Row
            label={t('system.cpu')}
            value={health.clock ? `${health.clock} MHz` : t('common.unknown')}
          />
          <Row label={t('overview.page')} value={state.page.name || t('common.none')} />
        </Stack>
      </section>

      <section className="panel">
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
          {t('overview.capabilities')}
        </Text>
        <Group gap={4}>
          {state.roles.includes(ROLE_SCREEN) ? (
            <Badge size="xs" variant="light">
              {t('overview.roles.screen')}
            </Badge>
          ) : null}
          {state.roles.includes(ROLE_LAMP) ? (
            <Badge size="xs" variant="light">
              {t('overview.roles.lamp')}
            </Badge>
          ) : null}
          {caps
            .filter(([, bit]) => (state.backed & bit) !== 0)
            .map(([name]) => (
              <Badge key={name} size="xs" variant="light">
                {t(`overview.caps.${name}`)}
              </Badge>
            ))}
        </Group>
        <Text size="xs" c="dimmed" mt="sm">
          {t('overview.roleHint')}
        </Text>
      </section>

      <section className="panel span-2">
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
          {t('overview.activity')}
        </Text>
        <Stack gap="sm">
          {state.roles.map((role, instance) => {
            if (role === 0) {
              return null;
            }
            const light = state.lights[instance];
            return (
              <Group key={instance} justify="space-between">
                <Text size="sm">
                  {role === ROLE_SCREEN ? t('overview.roles.screen') : t('overview.roles.lamp')}{' '}
                  {instance + 1}
                </Text>
                <Group gap="xs">
                  <Badge size="xs" variant="light">
                    {t(`lights.mode.${LIGHT_MODES[light.mode] ?? 'off'}`)}
                  </Badge>
                  <Text size="xs" c="dimmed" className="mono">
                    {light.brightness}
                  </Text>
                  <span
                    className="color-chip"
                    style={{ background: `hsl(${(light.hue / 255) * 360} 70% 55%)` }}
                    aria-hidden
                  />
                </Group>
              </Group>
            );
          })}
          {state.roles.every((role) => role === 0) ? (
            <Text size="sm" c="dimmed">
              {t('common.none')}
            </Text>
          ) : null}
          <Group gap="sm" wrap="wrap">
            <Group gap="xs">
              <Text size="sm">{t('overview.audio')}</Text>
              {audio ? (
                <Badge variant="light" color={state.audio === 1 ? 'teal' : 'gray'}>
                  {t(`phases.audio.${AUDIO_PHASES[state.audio] ?? 'idle'}`)}
                </Badge>
              ) : (
                <Text size="xs" c="dimmed">
                  {t('overview.absent')}
                </Text>
              )}
            </Group>
            <Group gap="xs">
              <Text size="sm">{t('overview.playback')}</Text>
              {playback ? (
                <>
                  <Badge variant="light" color={state.playback === 1 ? 'teal' : 'gray'}>
                    {t(`phases.playback.${PLAYBACK_PHASES[state.playback] ?? 'idle'}`)}
                  </Badge>
                  {state.muted ? (
                    <Badge variant="light" color="yellow">
                      {t('overview.mutedBadge')}
                    </Badge>
                  ) : null}
                </>
              ) : (
                <Text size="xs" c="dimmed">
                  {t('overview.absent')}
                </Text>
              )}
            </Group>
          </Group>
        </Stack>
      </section>
    </div>
  );
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <Group justify="space-between" wrap="nowrap">
      <Text size="sm" c="dimmed">
        {label}
      </Text>
      <Text size="sm" className="mono" truncate>
        {value}
      </Text>
    </Group>
  );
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
