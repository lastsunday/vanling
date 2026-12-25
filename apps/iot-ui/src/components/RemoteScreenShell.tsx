import { Alert, Badge, Button, Group, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ReactNode } from 'react';
import type { RemoteChannel, RemoteStatus } from '../remoteChannel';

const STATUS_COLOR: Record<RemoteStatus, string> = {
  connecting: 'blue',
  live: 'teal',
  error: 'red',
  detached: 'yellow',
  closed: 'gray',
};

/** Shared chrome for the three independent remote-screen pages. */
export function RemoteScreenShell({
  title,
  description,
  channel,
  localError,
  onOpenWindow,
  children,
}: {
  title: string;
  description: string;
  channel: RemoteChannel;
  localError?: string | null;
  onOpenWindow: () => void;
  children: ReactNode;
}) {
  const { t } = useTranslation();
  const generations = channel.generations;
  const statusLabel = t(`remote.status.${channel.status}`);
  return (
    <Stack gap="sm" className="remote-page">
      <Group justify="space-between" align="flex-start" gap="sm">
        <Stack gap={2}>
          <Text fw={600}>{title}</Text>
          <Text size="xs" c="dimmed">
            {description}
          </Text>
        </Stack>
        <Group gap="xs" wrap="wrap">
          <Badge color={STATUS_COLOR[channel.status]} variant="light" size="sm">
            {statusLabel}
          </Badge>
          <Button size="compact-xs" variant="light" onClick={onOpenWindow}>
            {t('remote.openWindow')}
          </Button>
          <Button size="compact-xs" variant="light" onClick={channel.reconnect}>
            {t('remote.reconnect')}
          </Button>
          <Button
            size="compact-xs"
            variant="subtle"
            color="gray"
            onClick={channel.detach}
            disabled={channel.status === 'detached'}
          >
            {t('remote.detach')}
          </Button>
        </Group>
      </Group>
      {channel.error || localError ? (
        <Alert color="red" py={8}>
          <Text size="xs">{localError ?? channel.error}</Text>
        </Alert>
      ) : null}
      {channel.status === 'closed' ? (
        <Alert color="yellow" py={8}>
          <Text size="xs">{t('remote.closedHint')}</Text>
        </Alert>
      ) : channel.status === 'detached' ? (
        <Alert color="yellow" py={8}>
          <Text size="xs">{t('remote.detachedHint')}</Text>
        </Alert>
      ) : null}
      {children}
      <Group justify="space-between" gap="xs" wrap="wrap">
        <Text size="xs" c="dimmed">
          {generations
            ? t('remote.generations', {
                screen: generations.screen_id,
                topology: generations.topology_gen,
                viewport: generations.viewport_gen,
                layout: generations.layout_gen,
                epoch: generations.state_epoch,
              })
            : t('remote.noGenerations')}
        </Text>
        <Text size="xs" c="dimmed">
          {t('remote.caps', { caps: channel.caps })}
          {channel.session !== null ? ` · ${t('remote.session', { session: channel.session })}` : ''}
        </Text>
      </Group>
    </Stack>
  );
}
