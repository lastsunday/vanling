import { useState } from 'react';
import { Alert, Badge, Button, Card, Group, Modal, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { PHASES, type Action, type DeviceState } from '../schemas';

export function Network({
  state,
  send,
}: {
  state: DeviceState;
  send: (action: Action) => Promise<void>;
}) {
  const { t } = useTranslation();
  const [confirm, setConfirm] = useState<'forget' | 'leave' | null>(null);
  const link = state.link;
  const phase = PHASES[link.phase] ?? 'off';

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
    <Stack gap="md">
      <Card withBorder padding="md" radius="md">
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
          <Row label={t('link.host')} value={link.setup ? t('link.hostAp') : t('link.hostPanel')} />
        </Stack>
        <Group gap="xs" mt="md">
          <Button
            size="xs"
            color="red"
            variant="light"
            disabled={!link.ssid}
            onClick={() => setConfirm('forget')}
          >
            {t('network.forget')}
          </Button>
          <Button
            size="xs"
            variant="light"
            disabled={phase !== 'connected'}
            onClick={() => setConfirm('leave')}
          >
            {t('network.leave')}
          </Button>
        </Group>
      </Card>

      <Alert variant="light" color="gray" title={t('network.scan')}>
        {link.setup ? t('network.setupHint') : t('network.lanScan')}
      </Alert>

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
    </Stack>
  );
}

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
