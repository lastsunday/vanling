import { useMemo } from 'react';
import { minMaxBuckets } from '../ring';

export interface SparklineProps {
  values: readonly number[];
  color?: string;
  height?: number;
  min?: number;
  max?: number;
  label?: string;
  className?: string;
}

/** A small SVG trend line using the same min/max envelope as the full chart. */
export function Sparkline({
  values,
  color = 'var(--deck-accent)',
  height = 32,
  min,
  max,
  label,
  className,
}: SparklineProps) {
  const width = 160;
  const columns = 48;
  const buckets = useMemo(() => minMaxBuckets(values, columns), [values]);
  const range = useMemo(() => {
    const finite = values.filter((value) => Number.isFinite(value));
    if (finite.length === 0) {
      return null;
    }
    const low = min ?? Math.min(...finite);
    const high = max ?? Math.max(...finite);
    if (high === low) {
      return { low: low - 1, high: high + 1 };
    }
    return { low, high };
  }, [values, min, max]);

  if (!range || buckets.length === 0) {
    return (
      <svg
        className={`sparkline ${className ?? ''}`}
        viewBox={`0 0 ${width} ${height}`}
        preserveAspectRatio="none"
        role="img"
        aria-label={label}
      >
        <line x1="0" y1={height - 2} x2={width} y2={height - 2} className="sparkline-axis" />
      </svg>
    );
  }
  const span = range.high - range.low;
  const xOf = (column: number) => (column / Math.max(1, columns - 1)) * width;
  const yOf = (value: number) => height - 2 - ((value - range.low) / span) * (height - 4);
  const line = buckets
    .map((bucket, index) => `${index === 0 ? 'M' : 'L'}${xOf(bucket.column).toFixed(1)},${yOf(bucket.last).toFixed(1)}`)
    .join(' ');
  const band =
    buckets.map((bucket) => `${xOf(bucket.column).toFixed(1)},${yOf(bucket.max).toFixed(1)}`).join(' ') +
    ' ' +
    [...buckets]
      .reverse()
      .map((bucket) => `${xOf(bucket.column).toFixed(1)},${yOf(bucket.min).toFixed(1)}`)
      .join(' ');

  return (
    <svg
      className={`sparkline ${className ?? ''}`}
      viewBox={`0 0 ${width} ${height}`}
      preserveAspectRatio="none"
      role="img"
      aria-label={label}
    >
      <line x1="0" y1={height - 2} x2={width} y2={height - 2} className="sparkline-axis" />
      <polygon points={band} fill={color} opacity={0.14} />
      <path d={line} fill="none" stroke={color} strokeWidth={1.5} vectorEffect="non-scaling-stroke" />
    </svg>
  );
}
