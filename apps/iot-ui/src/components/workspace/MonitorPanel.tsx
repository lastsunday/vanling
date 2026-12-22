import type { ReactNode } from 'react';
import { Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { hasCapability } from '../../capabilities';
import { useNow } from '../../hooks';
import type { DeviceHistory } from '../../ring';
import type { DeviceInfo, DeviceState } from '../../schemas';
import {
  cpuLoadPoints,
  formatCompactRate,
  heapUsagePoints,
  levelPoints,
  ratePoints,
  rssiPoints,
  temperaturePoints,
  tiltPoints,
  trafficRatePoints,
  wsMessageRatePoints,
} from '../../telemetry';
import { TimeSeries, type ChartSeries } from '../TimeSeries';

function ChartCard({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="panel monitor-chart">
      <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
        {title}
      </Text>
      {children}
    </section>
  );
}

/** Monitor tab: all history curves collected from the telemetry, audio and attitude views. */
export function MonitorPanel({
  info,
  state,
  history,
}: {
  info: DeviceInfo;
  state: DeviceState;
  history?: DeviceHistory;
}) {
  const { t } = useTranslation();
  const now = useNow();
  const network = hasCapability(state, 'network');
  const audio = hasCapability(state, 'audio');
  const motion = hasCapability(state, 'motion');
  const hasWs = state.health.wsSessions !== undefined;
  const hasTemperature = state.health.temperatureC10 !== undefined;
  const hasCpuLoad = state.health.cpuLoad !== undefined;
  const tiltLabels: Record<'roll' | 'pitch' | 'yaw', string> = {
    roll: t('state.roll'),
    pitch: t('state.pitch'),
    yaw: t('state.yawRel'),
  };
  const tiltSeries: ChartSeries[] = [
    {
      id: 'roll',
      label: tiltLabels.roll,
      color: 'var(--deck-accent)',
      points: tiltPoints(history, 0),
    },
    {
      id: 'pitch',
      label: tiltLabels.pitch,
      color: 'var(--deck-warn)',
      points: tiltPoints(history, 1),
    },
    {
      id: 'yaw',
      label: tiltLabels.yaw,
      color: 'var(--deck-info)',
      points: tiltPoints(history, 2),
    },
  ];

  return (
    <div className="monitor-grid">
      {info.heapTotal > 0 ? (
        <ChartCard title={t('system.heap')}>
          <TimeSeries
            series={[
              {
                id: 'heap',
                label: t('system.heap'),
                color: 'var(--deck-accent)',
                points: heapUsagePoints(history, info.heapTotal),
              },
            ]}
            now={now}
            unit="%"
            height={180}
            yMin={0}
            yMax={100}
            formatValue={(value) => value.toFixed(0)}
            showStats
          />
        </ChartCard>
      ) : null}

      {hasTemperature ? (
        <ChartCard title={t('diagnostics.chipTemperature')}>
          {state.health.temperatureC10 === null ? (
            <Text size="sm" c="dimmed">
              —
            </Text>
          ) : (
            <TimeSeries
              series={[
                {
                  id: 'temperature',
                  label: t('diagnostics.chipTemperature'),
                  color: 'var(--deck-warn)',
                  points: temperaturePoints(history),
                },
              ]}
              now={now}
              unit=" °C"
              height={180}
              yMin={0}
              yMax={100}
              formatValue={(value) => value.toFixed(1)}
              showStats
            />
          )}
        </ChartCard>
      ) : null}

      {hasCpuLoad ? (
        <ChartCard title={t('diagnostics.cpuLoadEstimate')}>
          {state.health.cpuLoad === null ? (
            <Text size="sm" c="dimmed">
              —
            </Text>
          ) : (
            <TimeSeries
              series={[
                {
                  id: 'cpu-load',
                  label: t('diagnostics.cpuLoadEstimate'),
                  color: 'var(--deck-info)',
                  points: cpuLoadPoints(history),
                },
              ]}
              now={now}
              unit="%"
              height={180}
              yMin={0}
              yMax={100}
              formatValue={(value) => value.toFixed(0)}
              showStats
            />
          )}
        </ChartCard>
      ) : null}

      {network ? (
        <ChartCard title={t('link.signal')}>
          <TimeSeries
            series={[
              {
                id: 'rssi',
                label: t('link.signal'),
                color: 'var(--deck-ok)',
                points: rssiPoints(history),
              },
            ]}
            now={now}
            unit=" dBm"
            height={180}
            yMin={-95}
            yMax={-30}
            formatValue={(value) => value.toFixed(0)}
            showStats
          />
        </ChartCard>
      ) : null}

      {network ? (
        <ChartCard title={t('chart.traffic')}>
          <TimeSeries
            series={[
              {
                id: 'rx',
                label: t('chart.rx'),
                color: 'var(--deck-info)',
                points: trafficRatePoints(history, 'rx'),
              },
              {
                id: 'tx',
                label: t('chart.tx'),
                color: 'var(--deck-accent)',
                points: trafficRatePoints(history, 'tx'),
              },
            ]}
            now={now}
            unit="/s"
            height={180}
            formatValue={formatCompactRate}
            showStats
          />
        </ChartCard>
      ) : null}

      {network && hasWs ? (
        <ChartCard title={t('chart.wsMessages')}>
          <TimeSeries
            series={[
              {
                id: 'ws-rx',
                label: t('chart.wsIn'),
                color: 'var(--deck-info)',
                points: wsMessageRatePoints(history, 'rx'),
              },
              {
                id: 'ws-tx',
                label: t('chart.wsOut'),
                color: 'var(--deck-accent)',
                points: wsMessageRatePoints(history, 'tx'),
              },
            ]}
            now={now}
            unit="/s"
            height={180}
            formatValue={(value) => value.toFixed(2)}
            showStats
          />
        </ChartCard>
      ) : null}

      <ChartCard title={t('system.httpRequests')}>
        <TimeSeries
          series={[
            {
              id: 'http',
              label: t('system.httpRequests'),
              color: 'var(--deck-accent)',
              points: ratePoints(history, (sample) => sample.served),
            },
          ]}
          now={now}
          unit="/s"
          height={180}
          formatValue={(value) => value.toFixed(2)}
          showStats
        />
      </ChartCard>

      <ChartCard title={t('system.intents')}>
        <TimeSeries
          series={[
            {
              id: 'intents',
              label: t('system.intents'),
              color: 'var(--deck-info)',
              points: ratePoints(history, (sample) => sample.actions),
            },
          ]}
          now={now}
          unit="/s"
          height={180}
          formatValue={(value) => value.toFixed(2)}
          showStats
        />
      </ChartCard>

      {audio ? (
        <ChartCard title={t('overview.level')}>
          <TimeSeries
            series={[
              {
                id: 'level',
                label: t('overview.level'),
                color: 'var(--deck-warn)',
                points: levelPoints(history),
              },
            ]}
            now={now}
            unit=" LSB"
            height={180}
            formatValue={(value) => value.toFixed(0)}
            showStats
          />
        </ChartCard>
      ) : null}

      {motion ? (
        <ChartCard title={t('state.tiltHistory')}>
          <TimeSeries
            series={tiltSeries}
            now={now}
            unit="°"
            height={180}
            formatValue={(value) => value.toFixed(1)}
            showStats
          />
        </ChartCard>
      ) : null}
    </div>
  );
}
