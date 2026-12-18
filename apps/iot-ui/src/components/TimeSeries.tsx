import { useMemo, useState } from 'react';
import { Button, Group, SegmentedControl, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { downsampleMinMax, type SeriesPoint } from '../ring';

export interface ChartSeries {
  id: string;
  label: string;
  color: string;
  points: readonly SeriesPoint[];
}

export const WINDOW_OPTIONS = [60_000, 300_000, 900_000] as const;

function windowLabel(ms: number): string {
  const minutes = Math.round(ms / 60_000);
  return `${minutes}m`;
}

/** Pausable time-series canvas drawn as SVG, with min/max buckets per pixel column. */
export function TimeSeries({
  series,
  now,
  height = 190,
  unit = '',
  formatValue = (value: number) => value.toFixed(1),
  yMin,
  yMax,
}: {
  series: readonly ChartSeries[];
  now: number;
  height?: number;
  unit?: string;
  formatValue?: (value: number) => string;
  yMin?: number;
  yMax?: number;
}) {
  const { t } = useTranslation();
  const [windowMs, setWindowMs] = useState<number>(WINDOW_OPTIONS[0]);
  const [pausedAt, setPausedAt] = useState<number | null>(null);
  const effectiveNow = pausedAt ?? now;
  const from = effectiveNow - windowMs;
  const width = 600;
  const plotHeight = height - 28;
  const left = 42;
  const right = 8;
  const top = 8;
  const plotWidth = width - left - right;
  const columns = Math.max(2, Math.floor(plotWidth / 3));

  const drawn = useMemo(
    () =>
      series.map((line) => ({
        ...line,
        buckets: downsampleMinMax(line.points, from, effectiveNow, columns),
      })),
    [series, from, effectiveNow, columns],
  );

  const values = useMemo(() => {
    const all: number[] = [];
    for (const line of drawn) {
      for (const bucket of line.buckets) {
        all.push(bucket.min, bucket.max);
      }
    }
    return all;
  }, [drawn]);

  const low = yMin ?? (values.length > 0 ? Math.min(...values) : 0);
  const rawHigh = yMax ?? (values.length > 0 ? Math.max(...values) : 1);
  const high = rawHigh === low ? rawHigh + 1 : rawHigh;
  const span = high - low;
  const yOf = (value: number) => top + plotHeight - ((value - low) / span) * plotHeight;
  const bucketX = (column: number) => left + ((column + 0.5) / columns) * plotWidth;

  const ticks = [0, 0.5, 1].map((ratio) => {
    const value = low + span * ratio;
    return { value, y: yOf(value) };
  });
  const timeTicks = [0, 0.5, 1].map((ratio) => ({
    ratio,
    at: from + windowMs * ratio,
    x: left + plotWidth * ratio,
  }));

  return (
    <Stack gap={8} className="chart-panel">
      <Group justify="space-between" align="center" gap="xs" wrap="wrap">
        <Group gap="sm" wrap="wrap">
          {series.map((line) => {
            const latest = line.points.length > 0 ? line.points[line.points.length - 1].v : null;
            return (
              <Group key={line.id} gap={6} wrap="nowrap">
                <span className="legend-dot" style={{ background: line.color }} />
                <Text size="xs" c="dimmed">
                  {line.label}
                </Text>
                <Text size="xs" className="mono">
                  {latest === null ? '—' : `${formatValue(latest)}${unit}`}
                </Text>
              </Group>
            );
          })}
        </Group>
        <Group gap={6} wrap="nowrap">
          <SegmentedControl
            size="xs"
            value={String(windowMs)}
            onChange={(value) => setWindowMs(Number(value))}
            data={WINDOW_OPTIONS.map((option) => ({ label: windowLabel(option), value: String(option) }))}
          />
          <Button
            size="compact-xs"
            variant={pausedAt === null ? 'light' : 'filled'}
            onClick={() => setPausedAt((previous) => (previous === null ? now : null))}
          >
            {pausedAt === null ? t('chart.pause') : t('chart.resume')}
          </Button>
        </Group>
      </Group>
      <svg
        viewBox={`0 0 ${width} ${height}`}
        className="chart-svg"
        role="img"
        aria-label={t('chart.title')}
      >
        <rect x={left} y={top} width={plotWidth} height={plotHeight} className="chart-plot" rx="4" />
        {ticks.map((tick) => (
          <g key={tick.value}>
            <line x1={left} y1={tick.y} x2={left + plotWidth} y2={tick.y} className="chart-grid" />
            <text x={left - 6} y={tick.y + 3} textAnchor="end" className="chart-tick">
              {formatValue(tick.value)}
            </text>
          </g>
        ))}
        {timeTicks.map((tick) => (
          <text
            key={tick.at}
            x={tick.x}
            y={height - 8}
            textAnchor={tick.ratio === 0 ? 'start' : tick.ratio === 1 ? 'end' : 'middle'}
            className="chart-tick"
          >
            {tick.ratio === 0 ? `-${windowLabel(windowMs)}` : tick.ratio === 1 ? t('chart.now') : ''}
          </text>
        ))}
        {drawn.map((line) => {
          if (line.buckets.length === 0) {
            return null;
          }
          const envelope = line.buckets
            .map(
              (bucket) =>
                `M${bucketX(bucket.column).toFixed(1)},${yOf(bucket.max).toFixed(1)}V${yOf(bucket.min).toFixed(1)}`,
            )
            .join(' ');
          const path = line.buckets
            .map((bucket, index) => {
              const x = bucketX(bucket.column);
              return `${index === 0 ? 'M' : 'L'}${x.toFixed(1)},${yOf(bucket.last).toFixed(1)}`;
            })
            .join(' ');
          return (
            <g key={line.id}>
              <path d={envelope} stroke={line.color} strokeWidth={1} opacity={0.32} fill="none" />
              <path d={path} stroke={line.color} strokeWidth={1.8} fill="none" strokeLinejoin="round" />
            </g>
          );
        })}
      </svg>
    </Stack>
  );
}
