import { Alert, Badge, Card, Group, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ResolvedModule } from '../manifest';
import type { DeviceState } from '../schemas';

function fieldValue(state: DeviceState | null, field: string): string {
  if (!state) {
    return '—';
  }
  const value = (state as unknown as Record<string, unknown>)[field];
  if (value === undefined) {
    return '—';
  }
  if (typeof value === 'number') {
    return Number.isInteger(value) ? String(value) : value.toFixed(3);
  }
  if (typeof value === 'boolean' || typeof value === 'string') {
    return String(value);
  }
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}

/** Fallback panel for an unknown module type or a manifest version this console does not know. */
export function GenericModule({
  resolved,
  state,
  manifestVersion,
}: {
  resolved: ResolvedModule;
  state: DeviceState | null;
  manifestVersion: number;
}) {
  const { t } = useTranslation();
  const { module, reason } = resolved;
  return (
    <Stack gap="md">
      {reason === 'version' || reason === 'api' ? (
        <Alert color="yellow" title={t('device.unsupportedManifest', { version: manifestVersion })}>
          {t('device.genericHint')}
        </Alert>
      ) : (
        <Alert color="blue" title={t('device.genericModule')}>
          {t('device.genericHint')}
        </Alert>
      )}
      <Card withBorder padding="md" radius="md" className="panel">
        <Group justify="space-between" align="flex-start" mb="sm">
          <Stack gap={2}>
            <Text fw={600}>{module.type}</Text>
            <Text size="xs" c="dimmed" className="mono">
              instance {module.instance} · v{module.version}
            </Text>
          </Stack>
          <Badge variant="light" color="yellow">
            {t('device.genericBadge')}
          </Badge>
        </Group>
        <Stack gap="sm">
          <div>
            <Text size="xs" c="dimmed" tt="uppercase" mb={4}>
              {t('device.fields')}
            </Text>
            <Stack gap={4}>
              {(module.fields.length > 0 ? module.fields : ['—']).map((field) => (
                <Group key={field} justify="space-between" wrap="nowrap">
                  <Text size="xs" className="mono" c="dimmed">
                    {field}
                  </Text>
                  <Text size="xs" className="mono generic-value">
                    {field === '—' ? '—' : fieldValue(state, field)}
                  </Text>
                </Group>
              ))}
            </Stack>
          </div>
          <Group gap="xs">
            {module.groups.map((group) => (
              <Badge key={group} size="xs" variant="outline">
                group:{group}
              </Badge>
            ))}
            {module.actions.map((action) => (
              <Badge key={action} size="xs" variant="light">
                op:{action}
              </Badge>
            ))}
            {module.assets.map((asset) => (
              <Badge key={asset} size="xs" variant="outline" color="teal">
                {asset}
              </Badge>
            ))}
          </Group>
          <div>
            <Text size="xs" c="dimmed" tt="uppercase" mb={4}>
              {t('device.rawState')}
            </Text>
            <pre className="raw-state">{JSON.stringify(state, null, 2)}</pre>
          </div>
        </Stack>
      </Card>
    </Stack>
  );
}
