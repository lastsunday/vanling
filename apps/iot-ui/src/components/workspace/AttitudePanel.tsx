import { Badge, Group, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { Attitude } from '../Attitude';
import { TimeSeries, type ChartSeries } from '../TimeSeries';
import type { DeviceHistory, SeriesPoint } from '../../ring';
import { BACKED, type DeviceState } from '../../schemas';
import type { SectionId } from '../../sections';

export interface AttitudeSectionProps {
  state: DeviceState;
  history?: DeviceHistory;
}

export function AttitudeInputSection({ state }: AttitudeSectionProps) {
  const { t } = useTranslation();
  return (
    <section className="panel media-section">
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
  );
}

export function AttitudeMotionSection({ state }: AttitudeSectionProps) {
  const { t } = useTranslation();
  const motion = (state.backed & BACKED.motion) !== 0;
  return (
    <section className="panel media-section">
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
  );
}

export function AttitudeHistorySection({ state, history }: AttitudeSectionProps) {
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
    <section className="panel media-section">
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
  );
}

export function AttitudeSection({ state, history }: AttitudeSectionProps) {
  const { t } = useTranslation();
  const motion = (state.backed & BACKED.motion) !== 0;
  return (
    <Stack gap="md" className="media-section">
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
          <div className="attitude-section-grid">
            <Attitude tilt={state.motion.tilt} valid={state.motion.valid} />
            <Stack gap="xs">
              <Axis label={t('state.accel')} values={state.motion.accel} />
              <Axis label={t('state.gyro')} values={state.motion.gyro} />
              <Axis label={t('state.tilt')} values={state.motion.tilt.map((value) => value / 10)} />
            </Stack>
          </div>
        ) : (
          <Text size="sm" c="dimmed">
            {t('state.absent')}
          </Text>
        )}
      </section>
      <AttitudeInputSection state={state} history={history} />
      <AttitudeHistorySection state={state} history={history} />
    </Stack>
  );
}

export function AttitudeSectionContent({
  section,
  ...props
}: AttitudeSectionProps & { section: SectionId }) {
  switch (section) {
    case 'attitude':
      return <AttitudeSection {...props} />;
    default:
      return null;
  }
}

/** Touch point, six-axis readings, 3D attitude and tilt history. */
export default function AttitudePanel({
  state,
  history,
}: AttitudeSectionProps) {
  const { t } = useTranslation();
  const motion = (state.backed & BACKED.motion) !== 0;

  return (
    <div className="bento-grid">
      <AttitudeInputSection state={state} history={history} />
      <AttitudeMotionSection state={state} history={history} />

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

      <div className="span-2">
        <AttitudeHistorySection state={state} history={history} />
      </div>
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
