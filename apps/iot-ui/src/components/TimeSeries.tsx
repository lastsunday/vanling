import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Group, Menu, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { downsampleMinMax, type SeriesPoint } from '../ring';
import { statsOf } from '../telemetry';
import { CheckIcon, ChevronDownIcon } from './Icons';

export interface ChartSeries {
  id: string;
  label: string;
  color: string;
  points: readonly SeriesPoint[];
}

export const WINDOW_OPTIONS = [5_000, 15_000, 30_000, 60_000, 300_000, 900_000] as const;
const DEFAULT_WINDOW_MS = 60_000;

type Translator = (key: string, options?: Record<string, unknown>) => string;

/** Compact window label (`5s`, `15s`, `1m`) translated for menus and time ticks. */
export function windowLabel(ms: number, t?: Translator): string {
  const seconds = Math.max(1, Math.round(ms / 1_000));
  if (seconds < 60) {
    return t ? t('chart.windowSeconds', { count: seconds }) : `${seconds}s`;
  }
  const minutes = Math.round(seconds / 60);
  return t ? t('chart.windowMinutes', { count: minutes }) : `${minutes}m`;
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
  showStats = false,
}: {
  series: readonly ChartSeries[];
  now: number;
  height?: number;
  unit?: string;
  formatValue?: (value: number) => string;
  yMin?: number;
  yMax?: number;
  showStats?: boolean;
}) {
  const { t } = useTranslation();
  const [windowMs, setWindowMs] = useState<number>(DEFAULT_WINDOW_MS);
  const [pausedAt, setPausedAt] = useState<number | null>(null);
  const [width, setWidth] = useState(600);
  const panelRef = useRef<HTMLDivElement>(null);
  const effectiveNow = pausedAt ?? now;
  const from = effectiveNow - windowMs;
  const plotHeight = height - 28;
  const left = 42;
  const right = 8;
  const top = 8;
  const plotWidth = width - left - right;
  const columns = Math.max(2, Math.floor(plotWidth / 3));

  useEffect(() => {
    const node = panelRef.current;
    if (!node) {
      return;
    }
    const measure = () => {
      const next = Math.round(node.getBoundingClientRect().width);
      if (next > 0) {
        setWidth(Math.max(220, next));
      }
    };
    measure();
    if (typeof ResizeObserver === 'undefined') {
      return;
    }
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  const windowed = useMemo(
    () =>
      series.map((line) => ({
        line,
        points: line.points.filter((point) => point.t >= from && point.t <= effectiveNow),
      })),
    [series, from, effectiveNow],
  );

  const drawn = useMemo(
    () =>
      windowed.map(({ line, points }) => ({
        ...line,
        current: points.length > 0 ? points[points.length - 1]!.v : null,
        stats: statsOf(points),
        buckets: downsampleMinMax(points, from, effectiveNow, columns),
      })),
    [windowed, from, effectiveNow, columns],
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

  const empty = values.length === 0;
  const low = yMin ?? (empty ? 0 : Math.min(...values));
  const rawHigh = yMax ?? (empty ? 1 : Math.max(...values));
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
    <Stack gap={8} className="chart-panel" ref={panelRef}>
      <Group justify="space-between" align="center" gap="xs" wrap="wrap" className="chart-toolbar">
        <Group gap="sm" wrap="wrap" className="chart-legend">
          {drawn.map((line) => (
            <Group key={line.id} gap={6} wrap="nowrap">
              <span className="legend-dot" style={{ background: line.color }} />
              {drawn.length > 1 ? (
                <Text size="xs" c="dimmed">
                  {line.label}
                </Text>
              ) : null}
              <Text size="xs" className="mono">
                {line.current === null ? '—' : `${formatValue(line.current)}${unit}`}
              </Text>
            </Group>
          ))}
        </Group>
        <Group gap={6} wrap="nowrap" className="chart-controls">
          <Menu position="bottom-end" width={140} withinPortal>
            <Menu.Target>
              <Button
                size="compact-xs"
                variant="default"
                aria-label={t('chart.window')}
                title={t('chart.window')}
                rightSection={<ChevronDownIcon size={12} />}
              >
                {windowLabel(windowMs, t)}
              </Button>
            </Menu.Target>
            <Menu.Dropdown>
              <Menu.Label>{t('chart.window')}</Menu.Label>
              {WINDOW_OPTIONS.map((option) => {
                const active = option === windowMs;
                return (
                  <Menu.Item
                    key={option}
                    leftSection={active ? <CheckIcon size={12} /> : <span className="menu-check-space" />}
                    onClick={() => setWindowMs(option)}
                  >
                    {windowLabel(option, t)}
                  </Menu.Item>
                );
              })}
            </Menu.Dropdown>
          </Menu>
          <Button
            size="compact-xs"
            variant={pausedAt === null ? 'light' : 'filled'}
            onClick={() => setPausedAt((previous) => (previous === null ? now : null))}
          >
            {pausedAt === null ? t('chart.pause') : t('chart.resume')}
          </Button>
        </Group>
      </Group>
      {empty ? (
        <div className="chart-empty" style={{ height }}>
          <Text size="xs" c="dimmed">
            {t('chart.collecting')}
          </Text>
        </div>
      ) : (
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
              {tick.ratio === 1
                ? t('chart.now')
                : `-${windowLabel(windowMs * (1 - tick.ratio), t)}`}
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
      )}
      {showStats && !empty ? (
        <div className="chart-stats">
          {drawn.map((line) => (
            <div key={line.id} className="chart-stat-row">
              {drawn.length > 1 ? <span className="chart-stat-label">{line.label}</span> : null}
              {(['min', 'avg', 'max'] as const).map((key) => (
                <span key={key} className="chart-stat">
                  <span className="chart-stat-key">{t(`chart.stats.${key}`)}</span>
                  <span className="mono">
                    {line.stats[key] === null
                      ? '—'
                      : `${formatValue(line.stats[key]!)}${unit}`}
                  </span>
                </span>
              ))}
            </div>
          ))}
        </div>
      ) : null}
    </Stack>
  );
}
