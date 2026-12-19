import { Badge, Group, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { BACKED, PHASES, ROLE_LAMP, ROLE_SCREEN, type DeviceInfo, type DeviceState } from '../schemas';

function kib(bytes: number): string {
  return `${Math.round(bytes / 1024)} KiB`;
}

function duration(seconds: number): string {
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const rest = seconds % 60;
  return hours > 0 ? `${hours}h ${minutes}m` : minutes > 0 ? `${minutes}m ${rest}s` : `${rest}s`;
}

function Fact({ label, value }: { label: string; value: string }) {
  return (
    <div className="fact">
      <dt>{label}</dt>
      <dd className="mono">{value}</dd>
    </div>
  );
}

const CAPS = [
  ['motion', BACKED.motion],
  ['audio', BACKED.audio],
  ['playback', BACKED.playback],
  ['camera', BACKED.camera],
  ['network', BACKED.network],
] as const;

/** Structured identity, network, runtime and capability facts for overviews and detail panes. */
export function DeviceFacts({
  entry,
  info,
  state,
  manifestVersion,
}: {
  entry: DeviceEntry;
  info: DeviceInfo;
  state: DeviceState | null;
  manifestVersion?: number;
}) {
  const { t } = useTranslation();
  const link = state?.link;
  const health = state?.health;
  const used = state && health ? Math.max(info.heapTotal - health.heapFree, 0) : 0;
  const usedPct = info.heapTotal > 0 ? Math.min((used * 100) / info.heapTotal, 100) : 0;
  const phase = link ? (PHASES[link.phase] ?? 'off') : 'off';

  return (
    <div className="facts-grid">
      <section className="fact-group">
        <Text className="summary-title">{t('device.identity')}</Text>
        <dl className="fact-grid">
          <Fact label={t('system.device')} value={info.name} />
          <Fact label={t('link.mac')} value={info.mac} />
          <Fact label={t('device.address')} value={entry.address} />
          <Fact label={t('system.chip')} value={info.chip} />
          <Fact label={t('system.firmware')} value={info.fw} />
          {manifestVersion !== undefined ? (
            <Fact label={t('device.manifest')} value={`v${manifestVersion}`} />
          ) : null}
        </dl>
      </section>

      <section className="fact-group">
        <Text className="summary-title">{t('device.networkInfo')}</Text>
        {state && link ? (
          <dl className="fact-grid">
            <Fact label={t('link.ssid')} value={link.ssid || t('common.none')} />
            <Fact label={t('link.ip')} value={link.address ?? t('common.none')} />
            <Fact label={t('link.signal')} value={link.rssi === null ? '—' : `${link.rssi} dBm`} />
            <Fact label={t('link.channel')} value={link.channel === null ? '—' : String(link.channel)} />
            <Fact label={t('link.phase')} value={t(`link.phases.${phase}`)} />
            <Fact
              label={t('link.savedState')}
              value={link.saved ? t('link.saved') : t('link.unsaved')}
            />
          </dl>
        ) : (
          <Text size="xs" c="dimmed">
            {t('device.noState')}
          </Text>
        )}
      </section>

      <section className="fact-group">
        <Text className="summary-title">{t('device.runtime')}</Text>
        {state && health ? (
          <>
            <dl className="fact-grid">
              <Fact label={t('device.heapUsed')} value={`${kib(used)} / ${kib(info.heapTotal)}`} />
              <Fact label={t('system.heapFree')} value={kib(health.heapFree)} />
              <Fact label={t('system.heapMin')} value={kib(health.heapMin)} />
              <Fact label={t('system.uptime')} value={duration(health.uptime)} />
              <Fact
                label={t('system.cpu')}
                value={health.clock ? `${health.clock} MHz` : t('common.unknown')}
              />
              <Fact label={t('system.served')} value={String(health.served)} />
              <Fact label={t('overview.dropped')} value={String(state.dropped)} />
              <Fact label={t('overview.page')} value={state.page.name || t('common.none')} />
            </dl>
            <div className="meter fact-meter" aria-hidden>
              <div className="meter-fill" style={{ width: `${usedPct}%` }} />
            </div>
          </>
        ) : (
          <Text size="xs" c="dimmed">
            {t('device.noState')}
          </Text>
        )}
      </section>

      {state ? (
        <section className="fact-group">
          <Text className="summary-title">{t('overview.capabilities')}</Text>
          <Group gap={4} mt="xs">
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
            {CAPS.filter(([, bit]) => (state.backed & bit) !== 0).map(([name]) => (
              <Badge key={name} size="xs" variant="light">
                {t(`overview.caps.${name}`)}
              </Badge>
            ))}
          </Group>
        </section>
      ) : null}
    </div>
  );
}
