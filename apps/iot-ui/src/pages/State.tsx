import { Card, Group, Progress, SimpleGrid, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { BACKED, type DeviceState } from '../schemas';

/** The three things a bare board still knows about itself: contacts, axes, level. */
export function State({ state }: { state: DeviceState }) {
  const { t } = useTranslation();
  const motion = state.backed & BACKED.motion;
  return (
    <Stack gap="md">
      <SimpleGrid cols={{ base: 1, sm: 3 }} spacing="md">
        <Card withBorder padding="md" radius="md">
          <Text fw={600} mb={4}>
            {t('state.input')}
          </Text>
          <Text size="sm" c="dimmed" mb="sm">
            {t('state.inputHint')}
          </Text>
          <Text className="mono" size="xl">
            {state.input.down ? `${state.input.x}, ${state.input.y}` : t('state.up')}
          </Text>
        </Card>
        <Card withBorder padding="md" radius="md">
          <Text fw={600} mb={4}>
            {t('state.level')}
          </Text>
          <Text size="sm" c="dimmed" mb="sm">
            {t('state.levelHint')}
          </Text>
          <Progress value={Math.min(100, (state.level / 3_000) * 100)} mb="xs" />
          <Text className="mono" size="xl">
            {state.level}
          </Text>
        </Card>
        <Card withBorder padding="md" radius="md">
          <Text fw={600} mb={4}>
            {t('state.motion')}
          </Text>
          <Text size="sm" c="dimmed" mb="sm">
            {motion ? t('state.motionHint') : t('state.absent')}
          </Text>
          {motion ? (
            <Stack gap={2}>
              <Axis label={t('state.accel')} values={state.motion.accel} />
              <Axis label={t('state.gyro')} values={state.motion.gyro} />
              {state.motion.valid ? null : (
                <Text size="xs" c="dimmed">
                  {t('state.stale')}
                </Text>
              )}
            </Stack>
          ) : null}
        </Card>
      </SimpleGrid>
    </Stack>
  );
}

function Axis({ label, values }: { label: string; values: number[] }) {
  return (
    <Group gap="sm" wrap="nowrap">
      <Text size="xs" c="dimmed" w={70}>
        {label}
      </Text>
      <Text className="mono" size="sm">
        {values.map((value) => value.toFixed(0)).join('  ')}
      </Text>
    </Group>
  );
}
