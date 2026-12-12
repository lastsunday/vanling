import { Badge, Button, Card, Group, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { getDeviceKey, setDeviceKey } from '../api';
import { LanguageSwitch } from '../components/LanguageSwitch';
import type { DeviceState, Hello } from '../schemas';
const endpoints = [
  ['GET', '/api/v1/hello'],
  ['POST', '/api/v1/session'],
  ['GET', '/api/v1/state'],
  ['GET', '/api/v1/scan'],
  ['POST', '/api/v1/action'],
];

export function System({ info, state }: { info: Hello; state: DeviceState | null }) {
  const { t } = useTranslation();
  const key = getDeviceKey();

  return (
    <Stack gap="md">
      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
          {t('key.title')}
        </Text>
        <Group justify="space-between">
          <Text size="sm">{key ? t('system.keyStored') : t('system.keyMissing')}</Text>
          <Badge variant="light" className="mono">
            {key ? `${key.slice(0, 2)}••••${key.slice(-2)}` : '—'}
          </Badge>
        </Group>
        <Text size="xs" c="dimmed" mt="xs">
          {t('key.hint')}
        </Text>
        <Button
          size="xs"
          variant="light"
          color="red"
          mt="sm"
          disabled={!key}
          onClick={() => {
            setDeviceKey(null);
            window.location.reload();
          }}
        >
          {t('key.clear')}
        </Button>
      </Card>

      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
          {t('system.device')}
        </Text>
        <Stack gap={4}>
          <Row label={t('system.chip')} value={info.chip} />
          <Row label={t('system.firmware')} value={info.fw} />
          {state ? (
            <>
              <Row label={t('system.uptime')} value={duration(state.health.uptime)} />
              <Row
                label={t('system.cpu')}
                value={state.health.clock ? `${state.health.clock} MHz` : t('common.unknown')}
              />
              <Row label={t('system.heapFree')} value={kib(state.health.heapFree)} />
              <Row label={t('system.heapMin')} value={kib(state.health.heapMin)} />
              <Row label={t('system.heapTotal')} value={kib(info.heapTotal)} />
              <Row label={t('system.served')} value={String(state.health.served)} />
              <Row label={t('overview.dropped')} value={String(state.dropped)} />
              <Row label={t('overview.page')} value={state.page.name || t('common.none')} />
            </>
          ) : null}
        </Stack>
      </Card>

      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
          {t('system.language')}
        </Text>
        <LanguageSwitch size="sm" />
      </Card>

      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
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
          {state ? (
            <Badge size="xs" variant="light">
              {state.page.name}
            </Badge>
          ) : null}
        </Group>
      </Card>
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

function kib(bytes: number): string {
  return `${Math.round(bytes / 1024)} KiB`;
}

function duration(seconds: number): string {
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const rest = seconds % 60;
  return hours > 0 ? `${hours}h ${minutes}m` : minutes > 0 ? `${minutes}m ${rest}s` : `${rest}s`;
}
