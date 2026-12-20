import { useState } from 'react';
import { Button, Collapse, Group, SegmentedControl, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { Attitude } from '../Attitude';
import { TimeSeries, type ChartSeries } from '../TimeSeries';
import { ChevronDownIcon, ChevronUpIcon } from '../Icons';
import type { DeviceHistory } from '../../ring';
import { BACKED, type DeviceState } from '../../schemas';
import type { SectionId } from '../../sections';

export interface AttitudeSectionProps {
  state: DeviceState;
  history?: DeviceHistory;
}

type MetricId = 'roll' | 'pitch' | 'yaw';

const METRICS: readonly { id: MetricId; index: number; color: string }[] = [
  { id: 'roll', index: 0, color: 'var(--deck-accent)' },
  { id: 'pitch', index: 1, color: 'var(--deck-warn)' },
  { id: 'yaw', index: 2, color: 'var(--deck-info)' },
];

/** Live 3D attitude with collapsed advanced readings and a single-metric history. */
export function AttitudeSection({ state, history }: AttitudeSectionProps) {
  const { t } = useTranslation();
  const motion = (state.backed & BACKED.motion) !== 0;
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [metric, setMetric] = useState<MetricId>('roll');
  const samples = history?.ring.toArray() ?? [];
  const now = Date.now();
  const selected = METRICS.find((item) => item.id === metric) ?? METRICS[0]!;
  const labels: Record<MetricId, string> = {
    roll: t('state.roll'),
    pitch: t('state.pitch'),
    yaw: t('state.yawRel'),
  };
  const series: ChartSeries[] = [
    {
      id: selected.id,
      label: labels[selected.id],
      color: selected.color,
      points: samples.map((sample) => ({
        t: sample.t,
        v: (sample.tilt[selected.index] ?? 0) / 10,
      })),
    },
  ];

  return (
    <Stack gap="md" className="media-section">
      <section className="panel">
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
      <section className="panel media-section attitude-more">
        <Group gap="xs" wrap="wrap">
          <Button
            size="compact-xs"
            variant={advancedOpen ? 'light' : 'subtle'}
            color="gray"
            leftSection={advancedOpen ? <ChevronUpIcon size={14} /> : <ChevronDownIcon size={14} />}
            aria-expanded={advancedOpen}
            onClick={() => setAdvancedOpen((open) => !open)}
          >
            {t('state.advancedData')}
          </Button>
          <Button
            size="compact-xs"
            variant={historyOpen ? 'light' : 'subtle'}
            color="gray"
            leftSection={historyOpen ? <ChevronUpIcon size={14} /> : <ChevronDownIcon size={14} />}
            aria-expanded={historyOpen}
            onClick={() => setHistoryOpen((open) => !open)}
          >
            {t('state.tiltHistory')}
          </Button>
        </Group>
        <Collapse expanded={advancedOpen}>
          {motion ? (
            <Stack gap="xs" mt="sm">
              <Axis label={t('state.accel')} values={state.motion.accel} />
              <Axis label={t('state.gyro')} values={state.motion.gyro} />
              <Axis
                label={t('state.tilt')}
                values={state.motion.tilt.map((value) => value / 10)}
              />
              <Axis
                label={t('state.input')}
                values={[state.input.x, state.input.y]}
                text={state.input.down ? undefined : t('state.up')}
              />
              <Text size="xs" c="dimmed">
                {t('state.motionHint')}
              </Text>
            </Stack>
          ) : (
            <Text size="sm" c="dimmed" mt="sm">
              {t('state.absent')}
            </Text>
          )}
        </Collapse>
        <Collapse expanded={historyOpen}>
          {motion ? (
            <Stack gap="sm" mt="sm">
              <SegmentedControl
                size="xs"
                value={metric}
                onChange={(value) => setMetric(value as MetricId)}
                data={METRICS.map((item) => ({
                  value: item.id,
                  label: labels[item.id],
                }))}
              />
              <TimeSeries
                series={series}
                now={now}
                unit="°"
                height={130}
                formatValue={(value) => value.toFixed(1)}
              />
              {metric === 'yaw' ? (
                <Text size="xs" c="dimmed">
                  {t('state.yawHint')}
                </Text>
              ) : null}
            </Stack>
          ) : (
            <Text size="sm" c="dimmed" mt="sm">
              {t('state.absent')}
            </Text>
          )}
        </Collapse>
      </section>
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

/** Compact attitude panel with live 3D board, collapsed readings and history. */
export default function AttitudePanel({ state, history }: AttitudeSectionProps) {
  return <AttitudeSection state={state} history={history} />;
}

function Axis({
  label,
  values,
  text,
}: {
  label: string;
  values: number[];
  text?: string;
}) {
  return (
    <Group gap="sm" wrap="nowrap">
      <Text size="xs" c="dimmed" w={84}>
        {label}
      </Text>
      <Text className="mono" size="sm">
        {text ?? values.map((value) => value.toFixed(1)).join('   ')}
      </Text>
    </Group>
  );
}
