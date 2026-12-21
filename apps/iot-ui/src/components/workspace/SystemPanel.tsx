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
import type { DeviceEntry } from '../../devices';
import { shortDeviceId } from '../../identity';
import type { View } from '../../manifest';
import { heapBytes } from '../../ring';
import type { Cert, DeviceInfo, DeviceState } from '../../schemas';
import type { SectionId } from '../../sections';

const endpoints = [
  ['WS', '/ws'],
  ['WS', '/ws/video'],
  ['GET', '/api/v1/hello'],
  ['GET', '/api/v1/manifest'],
  ['POST', '/api/v1/session'],
  ['GET', '/api/v1/cert'],
];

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
          <Text size="xs" c="dimmed" tt="uppercase">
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

export function DeviceSection({
  info,
  state,
}: Pick<SystemSectionProps, 'info' | 'state'>) {
  const { t } = useTranslation();
  return (
    <Card withBorder padding="md" radius="md" className="panel media-section">
      <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
        {t('system.device')}
      </Text>
      <Stack gap={4}>
        <Row label={t('system.chip')} value={info.chip} />
        <Row label={t('system.firmware')} value={info.fw} />
        <Row label={t('system.uptime')} value={duration(state.health.uptime)} />
        <Row
          label={t('system.cpu')}
          value={state.health.clock ? `${state.health.clock} MHz` : t('common.unknown')}
        />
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
      </Stack>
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

export function ApiSection({ entry, info, state }: Pick<SystemSectionProps, 'entry' | 'info' | 'state'>) {
  const { t } = useTranslation();
  return (
    <Card withBorder padding="md" radius="md" className="panel media-section">
      <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
        {t('system.api')}
      </Text>
      <Text size="xs" c="dimmed" mb="sm">
        {t('system.endpoints')}
      </Text>
      <Stack gap={2}>
        {endpoints.map(([method, path]) => (
          <Group key={path} gap="xs">
            <Badge size="xs" variant="light" className="mono">
              {method}
            </Badge>
            <Text size="xs" className="mono">
              {path}
            </Text>
          </Group>
        ))}
      </Stack>
      <Group mt="sm" gap="xs">
        <Badge size="xs" variant="light">
          {info.name}
        </Badge>
        <Badge size="xs" variant="light" className="mono">
          {info.mac}
        </Badge>
        <Badge size="xs" variant="light" className="mono" title={entry.id}>
          {shortDeviceId(entry.id)}
        </Badge>
        <Badge size="xs" variant="light">
          {state.page.name}
        </Badge>
      </Group>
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
        <DeviceSection info={info} state={state} />
        <KeySection entry={entry} onEdit={onEdit} onRemove={onRemove} />
        <CertSection entry={entry} send={send} sameOrigin={sameOrigin} online={online} />
      </Stack>
    );
  }
  if (section === 'system-api') {
    return <ApiSection entry={entry} info={info} state={state} />;
  }
  return null;
}

/** Network link, device parameters, device key, certificate and API controls. */
function SystemSections(props: SystemSectionProps) {
  const { entry, info, state, send, sameOrigin, onEdit, onRemove, online = true, views } = props;
  const hasNetwork = !views || views.includes('network');
  const hasSystem = !views || views.includes('system');
  return (
    <Stack gap="md">
      {hasNetwork ? <NetworkSection state={state} send={send} online={online} /> : null}
      {hasSystem ? (
        <>
          <DeviceSection info={info} state={state} />
          <KeySection entry={entry} onEdit={onEdit} onRemove={onRemove} />
          <CertSection entry={entry} send={send} sameOrigin={sameOrigin} online={online} />
          <ApiSection entry={entry} info={info} state={state} />
        </>
      ) : null}
    </Stack>
  );
}

export default SystemSections;

function Row({ label, value }: { label: string; value: string }) {
  return (
    <Group justify="space-between">
      <Text size="sm" c="dimmed">
        {label}
      </Text>
      <Text size="sm" className="mono">
        {value}
      </Text>
    </Group>
  );
}

function duration(seconds: number): string {
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const rest = seconds % 60;
  return hours > 0 ? `${hours}h ${minutes}m` : minutes > 0 ? `${minutes}m ${rest}s` : `${rest}s`;
}
