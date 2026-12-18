import { Badge, Group, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { Attitude } from '../components/Attitude';
import { TimeSeries, type ChartSeries } from '../components/TimeSeries';
import type { DeviceHistory, SeriesPoint } from '../ring';
import { BACKED, type DeviceState } from '../schemas';

/** Sense page: touch point, six-axis readings, 3D attitude and tilt history. */
export function Sense({ state, history }: { state: DeviceState; history?: DeviceHistory }) {
  const { t } = useTranslation();
  const motion = (state.backed & BACKED.motion) !== 0;
  const samples = history?.ring.toArray() ?? [];
  const now = Date.now();
  const tiltSeries: ChartSeries[] = [
    {
      id: 'roll',
      label: t('state.roll'),
      color: 'var(--deck-accent)',
      points: samples.map((sample): SeriesPoint => ({ t: sample.t, v: sample.tilt[0] / 10 })),
    },
    {
      id: 'pitch',
      label: t('state.pitch'),
      color: 'var(--deck-warn)',
      points: samples.map((sample): SeriesPoint => ({ t: sample.t, v: sample.tilt[1] / 10 })),
    },
    {
      id: 'yaw',
      label: t('state.yawRel'),
      color: 'var(--deck-info)',
      points: samples.map((sample): SeriesPoint => ({ t: sample.t, v: sample.tilt[2] / 10 })),
    },
  ];

  return (
    <div className="bento-grid">
      <section className="panel">
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
          {t('state.input')}
        </Text>
        <Text size="xs" c="dimmed" mb="xs">
          {t('state.inputHint')}
        </Text>
        <Text className="mono telemetry-value">
          {state.input.down ? `${state.input.x}, ${state.input.y}` : t('state.up')}
        </Text>
      </section>

      <section className="panel">
        <Group justify="space-between" mb="xs">
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('state.motion')}
          </Text>
          {motion ? (
            state.motion.valid ? (
              <Badge variant="light" color="teal">
                {t('state.live')}
              </Badge>
            ) : (
              <Badge variant="light" color="yellow">
                {t('state.stale')}
              </Badge>
            )
          ) : null}
        </Group>
        {motion ? (
          <Stack gap="xs">
            <Axis label={t('state.accel')} values={state.motion.accel} />
            <Axis label={t('state.gyro')} values={state.motion.gyro} />
            <Axis label={t('state.tilt')} values={state.motion.tilt.map((value) => value / 10)} />
          </Stack>
        ) : (
          <Text size="sm" c="dimmed">
            {t('state.absent')}
          </Text>
        )}
      </section>

      <section className="panel span-2 attitude-card">
        {motion ? (
          <Attitude tilt={state.motion.tilt} valid={state.motion.valid} />
        ) : (
          <>
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
              {t('state.motion')}
            </Text>
            <Text size="sm" c="dimmed">
              {t('state.absent')}
            </Text>
          </>
        )}
      </section>

      <section className="panel span-2">
        <Group justify="space-between" mb="xs" wrap="wrap">
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('state.tiltHistory')}
          </Text>
          <Text size="xs" c="dimmed">
            {t('state.motionHint')}
          </Text>
        </Group>
        {motion ? (
          <TimeSeries
            series={tiltSeries}
            now={now}
            unit="°"
            formatValue={(value) => value.toFixed(1)}
          />
        ) : (
          <Text size="sm" c="dimmed">
            {t('state.absent')}
          </Text>
        )}
      </section>
    </div>
  );
}

function Axis({ label, values }: { label: string; values: number[] }) {
  return (
    <Group gap="sm" wrap="nowrap">
      <Text size="xs" c="dimmed" w={84}>
        {label}
      </Text>
      <Text className="mono" size="sm">
        {values.map((value) => value.toFixed(1)).join('   ')}
      </Text>
    </Group>
  );
}
