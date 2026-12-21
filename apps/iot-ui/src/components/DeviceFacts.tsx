import { Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { formatMessageCount, formatTraffic, heapBytes, heapPair } from '../ring';
import { PHASES, type DeviceInfo, type DeviceState } from '../schemas';
import { DeviceCapabilities } from './DeviceCapabilities';
import { CopyValueButton } from './CopyValueButton';

function duration(seconds: number): string {
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const rest = seconds % 60;
  return hours > 0 ? `${hours}h ${minutes}m` : minutes > 0 ? `${minutes}m ${rest}s` : `${rest}s`;
}

function Fact({
  label,
  value,
  copyValue,
}: {
  label: string;
  value: string;
  copyValue?: string;
}) {
  return (
    <div className="fact">
      <dt>{label}</dt>
      <dd className="mono">
        {copyValue ? (
          <span className="fact-value-copy">
            <span>{value}</span>
            <CopyValueButton value={copyValue} />
          </span>
        ) : (
          value
        )}
      </dd>
    </div>
  );
}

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
  const heapAmount = heapPair(used, info.heapTotal);
  const phase = link ? (PHASES[link.phase] ?? 'off') : 'off';

  return (
    <div className="facts-grid">
      <section className="fact-group">
        <Text className="summary-title">{t('device.identity')}</Text>
        <dl className="fact-grid">
          <Fact label={t('system.device')} value={info.name} />
          <Fact label={t('device.deviceId')} value={entry.id} copyValue={entry.id} />
          <Fact label={t('link.mac')} value={entry.mac} />
          <Fact label={t('device.addresses')} value={entry.addresses.join(' · ')} />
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
              <Fact
                label={t('device.heapUsed')}
                value={`${heapAmount.used} / ${heapAmount.total}`}
              />
              <Fact
                label={t('system.heapFree')}
                value={heapBytes(health.heapFree, info.heapTotal)}
              />
              <Fact
                label={t('system.heapMin')}
                value={heapBytes(health.heapMin, info.heapTotal)}
              />
              <Fact label={t('system.uptime')} value={duration(health.uptime)} />
              <Fact
                label={t('system.cpu')}
                value={health.clock ? `${health.clock} MHz` : t('common.unknown')}
              />
              <Fact label={t('system.httpRequests')} value={String(health.served)} />
              <Fact
                label={t('system.intents')}
                value={`${health.actions} · ${t('device.droppedNote', { count: state.dropped })}`}
              />
              <Fact
                label={t('system.wsSessions')}
                value={health.wsSessions === undefined ? '—' : String(health.wsSessions)}
              />
              <Fact
                label={t('system.wsUploadTotal')}
                value={formatTraffic(health.wsTxBytes)}
              />
              <Fact
                label={t('system.wsDownloadTotal')}
                value={formatTraffic(health.wsRxBytes)}
              />
              <Fact
                label={t('system.wsUploadMessages')}
                value={formatMessageCount(health.wsTxMessages) ?? '—'}
              />
              <Fact
                label={t('system.wsDownloadMessages')}
                value={formatMessageCount(health.wsRxMessages) ?? '—'}
              />
              <Fact label={t('system.uploadTotal')} value={formatTraffic(health.txBytes)} />
              <Fact label={t('system.downloadTotal')} value={formatTraffic(health.rxBytes)} />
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
          <section className="fact-capabilities">
            <DeviceCapabilities state={state} />
          </section>
        </section>
      ) : null}
    </div>
  );
}
