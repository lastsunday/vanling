import { useEffect, useState } from 'react';
import {
  Anchor,
  Badge,
  Button,
  Card,
  Group,
  Modal,
  Stack,
  Text,
  TextInput,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../../action';
import { fetchCert } from '../../api';
import {
  formatChipRevision,
  formatChipTemperature,
  formatCpuLoad,
  formatCrashedBoots,
  formatDuration,
  formatResetReason,
  formatStackPeak,
} from '../../deviceMetrics';
import type { DeviceEntry } from '../../devices';
import type { View } from '../../manifest';
import {
  formatMessageCount,
  formatTraffic,
  heapBytes,
  heapPair,
} from '../../ring';
import type { Cert, DeviceInfo, DeviceState } from '../../schemas';
import type { SectionId } from '../../sections';
import { CopyValueButton } from '../CopyValueButton';
import { EndpointList } from '../EndpointList';

const wsEndpoints = [
  ['WS', '/ws'],
  ['WS', '/ws/video'],
] as const;

const httpEndpoints = [
  ['GET', '/api/v1/hello'],
  ['GET', '/api/v1/manifest'],
  ['POST', '/api/v1/session'],
  ['GET', '/api/v1/cert'],
] as const;

const PHASES_MAP = ['off', 'scanning', 'connecting', 'connected', 'failed'] as const;

function caAnchorHref(address: string): string {
  try {
    return `http://${new URL(address).host}/ca.der`;
  } catch {
    return `${address}/ca.der`;
  }
}

export interface SystemSectionProps {
  entry: DeviceEntry;
  info: DeviceInfo;
  state: DeviceState;
  send: ActionSender;
  sameOrigin: boolean;
  onEdit: () => void;
  onRemove: () => void;
  online?: boolean;
  views?: readonly View[];
  manifestVersion?: number;
}

export function NetworkSection({
  state,
  send,
  online = true,
}: Pick<SystemSectionProps, 'state' | 'send' | 'online'>) {
  const { t } = useTranslation();
  const [confirm, setConfirm] = useState<'forget' | 'leave' | null>(null);
  const link = state.link;
  const phase = PHASES_MAP[link.phase] ?? 'off';

  const act = async () => {
    if (confirm === 'forget' && link.ssid) {
      await send({ op: 'network', action: 'forget', ssid: link.ssid });
    }
    if (confirm === 'leave') {
      await send({ op: 'network', action: 'leave' });
    }
    setConfirm(null);
  };

  return (
    <>
      <Card withBorder padding="md" radius="md" className="panel media-section">
        <Group justify="space-between" mb="xs">
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('link.title')}
          </Text>
          <Badge color={phase === 'connected' ? 'teal' : phase === 'failed' ? 'red' : 'gray'}>
            {t(`link.phases.${phase}`)}
          </Badge>
        </Group>
        <Stack gap={4}>
          <Row label={t('link.ssid')} value={link.ssid || t('common.none')} />
          <Row label={t('link.ip')} value={link.address ?? t('common.none')} />
          <Row label={t('link.mac')} value={link.mac ?? t('common.unknown')} />
          <Row
            label={t('link.signal')}
            value={link.rssi === null ? '—' : `${link.rssi} dBm`}
          />
          <Row
            label={t('link.channel')}
            value={link.channel === null ? '—' : String(link.channel)}
          />
          <Row label={t('link.saved')} value={link.saved ? t('link.saved') : t('link.unsaved')} />
        </Stack>
        <Group gap="xs" mt="md">
          <Button
            size="xs"
            color="red"
            variant="light"
            disabled={!link.ssid || !online}
            onClick={() => setConfirm('forget')}
          >
            {t('network.forget')}
          </Button>
          <Button
            size="xs"
            variant="light"
            disabled={(phase !== 'connected' && phase !== 'connecting') || !online}
            onClick={() => setConfirm('leave')}
          >
            {t('network.leave')}
          </Button>
        </Group>
      </Card>

      <Modal opened={confirm !== null} onClose={() => setConfirm(null)} title={t('common.confirm')}>
        <Text size="sm" mb="md">
          {confirm === 'leave' ? t('network.leaveHint') : link.ssid}
        </Text>
        <Group justify="flex-end">
          <Button variant="default" onClick={() => setConfirm(null)}>
            {t('common.cancel')}
          </Button>
          <Button color="red" onClick={() => void act()}>
            {t('common.confirm')}
          </Button>
        </Group>
      </Modal>
    </>
  );
}

/** IP and WebSocket traffic totals; live rates and history curves live in the monitor tab. */
export function TrafficSection({ state }: Pick<SystemSectionProps, 'state'>) {
  const { t } = useTranslation();
  const health = state.health;

  return (
    <Card withBorder padding="md" radius="md" className="panel media-section">
      <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
        {t('device.traffic')}
      </Text>
      <Stack gap={4}>
        <Row label={t('system.downloadTotal')} value={formatTraffic(health.rxBytes)} />
        <Row label={t('system.uploadTotal')} value={formatTraffic(health.txBytes)} />
      </Stack>

      <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mt="md" mb="xs">
        {t('device.wsStats')}
      </Text>
      <Stack gap={4}>
        <Row
          label={t('system.wsSessions')}
          value={health.wsSessions === undefined ? '—' : String(health.wsSessions)}
        />
        <Row label={t('system.wsDownloadTotal')} value={formatTraffic(health.wsRxBytes)} />
        <Row label={t('system.wsUploadTotal')} value={formatTraffic(health.wsTxBytes)} />
        <Row
          label={t('system.wsDownloadMessages')}
          value={formatMessageCount(health.wsRxMessages) ?? '—'}
        />
        <Row
          label={t('system.wsUploadMessages')}
          value={formatMessageCount(health.wsTxMessages) ?? '—'}
        />
      </Stack>
    </Card>
  );
}

export function DeviceSection({
  entry,
  info,
  state,
  manifestVersion,
}: Pick<SystemSectionProps, 'entry' | 'info' | 'state' | 'manifestVersion'>) {
  const { t } = useTranslation();
  const health = state.health;
  const used = Math.max(info.heapTotal - health.heapFree, 0);
  const heapAmount = heapPair(used, info.heapTotal);
  return (
    <Card withBorder padding="md" radius="md" className="panel media-section">
      <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
        {t('system.device')}
      </Text>
      <div className="info-grid">
        <div className="info-row is-wrap">
          <Text size="sm" c="dimmed" className="info-row-label">
            {t('device.deviceId')}
          </Text>
          <Group gap={4} wrap="nowrap" className="info-row-value">
            <Text size="sm" className="mono device-info-id" title={entry.id}>
              {entry.id}
            </Text>
            <CopyValueButton value={entry.id} />
          </Group>
        </div>
        <Row label={t('link.mac')} value={info.mac || entry.mac} title={info.mac || entry.mac} />
        <div className="info-row is-wrap info-row-endpoints">
          <Text size="sm" c="dimmed" className="info-row-label">
            {t('device.addresses')}
          </Text>
          <div className="info-row-value is-wrap info-row-endpoints-value">
            <EndpointList addresses={entry.addresses} />
          </div>
        </div>
        <Row label={t('system.chip')} value={info.chip} />
        <Row label={t('system.firmware')} value={info.fw} />
        {manifestVersion !== undefined ? (
          <Row label={t('device.manifest')} value={`v${manifestVersion}`} />
        ) : null}
        <Row label={t('system.uptime')} value={formatDuration(state.health.uptime)} />
        <Row
          label={t('system.cpu')}
          value={health.clock ? `${health.clock} MHz` : t('common.unknown')}
        />
        <Row
          label={t('diagnostics.chipRevision')}
          value={formatChipRevision(health.chipRevisionMajor, health.chipRevisionMinor)}
        />
        <Row
          label={t('diagnostics.chipTemperature')}
          value={formatChipTemperature(health.temperatureC10)}
          title={t('diagnostics.chipTemperatureNote')}
        />
        <Row
          label={t('diagnostics.cpuLoadEstimate')}
          value={formatCpuLoad(health.cpuLoad)}
        />
        <Row
          label={t('diagnostics.resetReason')}
          value={formatResetReason(t, health.resetReason)}
        />
        <Row
          label={t('diagnostics.crashedBoots')}
          value={formatCrashedBoots(health.crashedBoots)}
        />
        <Row
          label={t('diagnostics.secondCoreStack')}
          value={formatStackPeak(health.stackUsed, health.stackTotal)}
        />
        <Row label={t('device.heapUsed')} value={`${heapAmount.used} / ${heapAmount.total}`} />
        <Row
          label={t('system.heapFree')}
          value={heapBytes(state.health.heapFree, info.heapTotal)}
        />
        <Row
          label={t('system.heapMin')}
          value={heapBytes(state.health.heapMin, info.heapTotal)}
        />
        <Row
          label={t('system.heapTotal')}
          value={heapBytes(info.heapTotal, info.heapTotal)}
        />
        <Row label={t('system.httpRequests')} value={String(state.health.served)} />
        <Row
          label={t('system.intents')}
          value={`${state.health.actions} · ${t('device.droppedNote', { count: state.dropped })}`}
        />
        <Row label={t('overview.page')} value={state.page.name || t('common.none')} />
      </div>
    </Card>
  );
}

export function KeySection({
  entry,
  onEdit,
  onRemove,
}: Pick<SystemSectionProps, 'entry' | 'onEdit' | 'onRemove'>) {
  const { t } = useTranslation();
  return (
    <Card withBorder padding="md" radius="md" className="panel media-section">
      <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
        {t('key.title')}
      </Text>
      <Group justify="space-between" wrap="nowrap">
        <Text size="sm">{t('system.keyStored')}</Text>
        <Badge variant="light" className="mono">
          {entry.key ? `${entry.key.slice(0, 2)}••••${entry.key.slice(-2)}` : '—'}
        </Badge>
      </Group>
      <Text size="xs" c="dimmed" mt="xs">
        {t('key.hint')}
      </Text>
      <Group mt="sm" gap="xs">
        <Button size="xs" variant="light" onClick={onEdit}>
          {t('device.edit')}
        </Button>
        <Button size="xs" variant="light" color="red" onClick={onRemove}>
          {t('device.remove')}
        </Button>
      </Group>
    </Card>
  );
}

export function CertSection({
  entry,
  send,
  sameOrigin,
  online = true,
}: Pick<SystemSectionProps, 'entry' | 'send' | 'sameOrigin' | 'online'>) {
  const { t } = useTranslation();
  const [cert, setCert] = useState<Cert | null>(null);
  const [names, setNames] = useState('');
  const [regenerate, setRegenerate] = useState(false);

  const load = () =>
    (sameOrigin ? fetchCert(entry.key) : Promise.reject(new Error('remote')))
      .then((next) => {
        setCert(next);
        setNames(next.names.join(', '));
      })
      .catch(() => setCert(null));

  useEffect(() => {
    void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [entry.id, entry.key, sameOrigin]);

  // The page's verbs reach the link over the state stream; the record is written there.
  const refreshSoon = () => window.setTimeout(() => void load(), 1_200);
  const anchorHref = sameOrigin ? '/ca.der' : caAnchorHref(entry.addresses[0] ?? '');

  return (
    <>
      <Card withBorder padding="md" radius="md" className="panel media-section">
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
          {t('system.cert')}
        </Text>
        <Text size="xs" c="dimmed" mb="sm">
          {t('system.certHint')}
        </Text>
        {cert ? (
          <>
            <Text size="xs" c="dimmed">
              {t('system.fingerprint')}
            </Text>
            <Text size="xs" className="mono" style={{ wordBreak: 'break-all' }}>
              {cert.fingerprint}
            </Text>
          </>
        ) : sameOrigin ? (
          <Text size="sm">{t('common.none')}</Text>
        ) : (
          <Text size="xs" c="dimmed">
            {t('system.certRemote')}
          </Text>
        )}
        <Anchor size="xs" href={anchorHref} download="vanling-ca.der" mt="xs" display="block">
          {t('system.anchor')}
        </Anchor>
        {cert ? (
          <TextInput
            mt="sm"
            label={t('system.certNames')}
            description={t('system.certNamesHint')}
            value={names}
            onChange={(event) => setNames(event.currentTarget.value)}
          />
        ) : null}
        <Group mt="sm" gap="xs">
          <Button
            size="xs"
            variant="light"
            disabled={!online}
            onClick={async () => {
              await send({ op: 'cert', action: 'names', names });
              refreshSoon();
            }}
          >
            {t('system.saveNames')}
          </Button>
          <Button
            size="xs"
            variant="light"
            color="red"
            disabled={!online}
            onClick={() => setRegenerate(true)}
          >
            {t('system.regenerate')}
          </Button>
        </Group>
      </Card>

      <Modal
        opened={regenerate}
        onClose={() => setRegenerate(false)}
        title={t('system.regenerate')}
        centered
      >
        <Text size="sm">{t('system.regenerateHint')}</Text>
        <Group justify="flex-end" mt="md">
          <Button variant="default" onClick={() => setRegenerate(false)}>
            {t('common.cancel')}
          </Button>
          <Button
            color="red"
            onClick={async () => {
              await send({ op: 'cert', action: 'regenerate' });
              setRegenerate(false);
              refreshSoon();
            }}
          >
            {t('common.confirm')}
          </Button>
        </Group>
      </Modal>
    </>
  );
}

export function ApiSection({
  heading = true,
  baseAddress,
}: {
  heading?: boolean;
  baseAddress?: string | null;
}) {
  const { t } = useTranslation();
  return (
    <Card withBorder padding="md" radius="md" className="panel media-section">
      {heading ? (
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
          {t('system.api')}
        </Text>
      ) : null}
      <Text size="xs" c="dimmed" mb="sm">
        {t('system.endpoints')}
      </Text>
      {baseAddress ? (
        <div className="endpoint-base">
          <span className="endpoint-group-title">{t('system.baseAddress')}</span>
          <span className="mono endpoint-base-value" title={baseAddress}>
            {baseAddress}
          </span>
          <CopyValueButton
            value={baseAddress}
            copyLabel={t('common.copy')}
            copiedLabel={t('common.copied')}
            failedLabel={t('common.copyFailed')}
          />
        </div>
      ) : null}
      <div className="endpoint-list">
        <Text className="endpoint-group-title">{t('system.apiWs')}</Text>
        {wsEndpoints.map(([method, path]) => (
          <div key={path} className="endpoint-row is-ws">
            <Badge
              size="xs"
              variant="light"
              className="mono endpoint-method is-ws"
            >
              {method}
            </Badge>
            <Text size="xs" className="mono endpoint-path" title={path}>
              {path}
            </Text>
            <CopyValueButton
              value={path}
              copyLabel={t('system.copyPath')}
              copiedLabel={t('common.copied')}
              failedLabel={t('common.copyFailed')}
            />
          </div>
        ))}
        <Text className="endpoint-group-title">{t('system.apiHttp')}</Text>
        {httpEndpoints.map(([method, path]) => (
          <div key={path} className={`endpoint-row is-${method.toLowerCase()}`}>
            <Badge
              size="xs"
              variant="light"
              className={`mono endpoint-method is-${method.toLowerCase()}`}
            >
              {method}
            </Badge>
            <Text size="xs" className="mono endpoint-path" title={path}>
              {path}
            </Text>
            <CopyValueButton
              value={path}
              copyLabel={t('system.copyPath')}
              copiedLabel={t('common.copied')}
              failedLabel={t('common.copyFailed')}
            />
          </div>
        ))}
      </div>
    </Card>
  );
}

export function SystemSectionContent({
  section,
  ...props
}: SystemSectionProps & { section: SectionId }) {
  const { entry, info, state, send, sameOrigin, onEdit, onRemove, online = true } = props;
  if (section === 'system-network') {
    return <NetworkSection state={state} send={send} online={online} />;
  }
  if (section === 'system') {
    return (
      <Stack gap="md">
        <DeviceSection
          entry={entry}
          info={info}
          state={state}
          manifestVersion={props.manifestVersion}
        />
        <KeySection entry={entry} onEdit={onEdit} onRemove={onRemove} />
        <CertSection entry={entry} send={send} sameOrigin={sameOrigin} online={online} />
      </Stack>
    );
  }
  if (section === 'system-api') {
    return <ApiSection baseAddress={entry.addresses[0] ?? state.link.address ?? null} />;
  }
  return null;
}

/** Grouped system settings: connectivity, device info, security and API endpoints. */
function SystemPanels(props: SystemSectionProps) {
  const {
    entry,
    info,
    state,
    send,
    sameOrigin,
    onEdit,
    onRemove,
    online = true,
    views,
    manifestVersion,
  } = props;
  const { t } = useTranslation();
  const hasNetwork = !views || views.includes('network');
  const hasSystem = !views || views.includes('system');

  return (
    <div className="system-blocks">
      {hasNetwork ? (
        <section className="system-group">
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow system-group-title">
            {t('system.groupNetwork')}
          </Text>
          <div className="system-grid">
            <NetworkSection state={state} send={send} online={online} />
            <TrafficSection state={state} />
          </div>
        </section>
      ) : null}
      {hasSystem ? (
        <>
          <section className="system-group">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow system-group-title">
              {t('system.groupDevice')}
            </Text>
            <div className="system-grid">
              <DeviceSection
                entry={entry}
                info={info}
                state={state}
                manifestVersion={manifestVersion}
              />
            </div>
          </section>
          <section className="system-group">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow system-group-title">
              {t('system.groupSecurity')}
            </Text>
            <div className="system-grid">
              <KeySection entry={entry} onEdit={onEdit} onRemove={onRemove} />
              <CertSection entry={entry} send={send} sameOrigin={sameOrigin} online={online} />
            </div>
          </section>
          <section className="system-group">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow system-group-title">
              {t('system.groupApi')}
            </Text>
            <div className="system-grid">
              <ApiSection
                heading={false}
                baseAddress={entry.addresses[0] ?? state.link.address ?? null}
              />
            </div>
          </section>
        </>
      ) : null}
    </div>
  );
}

export default SystemPanels;

function Row({
  label,
  value,
  title,
  wrap = false,
}: {
  label: string;
  value: string;
  title?: string;
  wrap?: boolean;
}) {
  return (
    <div className={`info-row${wrap ? ' is-wrap' : ''}`}>
      <Text size="sm" c="dimmed" className="info-row-label">
        {label}
      </Text>
      <Text size="sm" className={`mono info-row-value${wrap ? ' is-wrap' : ''}`} title={title}>
        {value}
      </Text>
    </div>
  );
}
