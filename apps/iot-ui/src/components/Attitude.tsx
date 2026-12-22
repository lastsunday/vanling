import { Badge, Group, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { AttitudeScene } from './AttitudeScene';

/** Full attitude panel: live badge, 3D board, world/body axes and tilt readout. */
export function Attitude({ tilt, valid }: { tilt: readonly number[]; valid: boolean }) {
  const { t } = useTranslation();
  const degrees = (value: number | undefined) => `${((value ?? 0) / 10).toFixed(1)}°`;

  return (
    <Stack gap="xs" className="attitude-body">
      <Group justify="space-between" align="center">
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
          {t('state.attitude')}
        </Text>
        {valid ? (
          <Badge size="xs" variant="light" color="teal">
            {t('state.live')}
          </Badge>
        ) : (
          <Badge size="xs" variant="light" color="yellow">
            {t('state.stale')}
          </Badge>
        )}
      </Group>
      <AttitudeScene tilt={tilt} label={t('state.attitude')} />
      <div className="attitude-readout">
        <div>
          <Text size="xs" c="dimmed">
            {t('state.roll')}
          </Text>
          <Text className="mono attitude-value">{degrees(tilt[0])}</Text>
        </div>
        <div>
          <Text size="xs" c="dimmed">
            {t('state.pitch')}
          </Text>
          <Text className="mono attitude-value">{degrees(tilt[1])}</Text>
        </div>
        <div>
          <Text size="xs" c="dimmed">
            {t('state.yawRel')}
          </Text>
          <Text className="mono attitude-value">{degrees(tilt[2])}</Text>
        </div>
      </div>
      <Text size="xs" c="dimmed">
        {t('state.yawHint')}
      </Text>
    </Stack>
  );
}
