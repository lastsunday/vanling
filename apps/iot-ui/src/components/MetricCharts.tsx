import { useMemo, type CSSProperties } from 'react';
import { minMaxBuckets } from '../ring';

export interface MiniBarsProps {
  values: readonly number[];
  columns?: number;
  color?: string;
  label?: string;
  className?: string;
  max?: number;
}

/** Compact bar trend; empty columns stay as a baseline until samples arrive. */
export function MiniBars({
  values,
  columns = 20,
  color = 'var(--deck-accent)',
  label,
  className,
  max,
}: MiniBarsProps) {
  const buckets = useMemo(() => minMaxBuckets(values, columns), [values, columns]);
  const finite = useMemo(() => values.filter((value) => Number.isFinite(value)), [values]);
  const low = finite.length > 0 ? Math.min(...finite) : 0;
  const high = finite.length > 0 ? Math.max(...finite) : 1;
  const span = high - low;
  const byColumn = new Map(buckets.map((bucket) => [bucket.column, bucket]));
  const lastColumn = buckets.length > 0 ? buckets[buckets.length - 1].column : -1;
  const style = { '--mini-bar-color': color } as CSSProperties;

  return (
    <span
      className={`mini-bars ${className ?? ''}`}
      style={style}
      role="img"
      aria-label={label}
    >
      {Array.from({ length: columns }, (_, index) => {
        const bucket = byColumn.get(index);
        if (!bucket) {
          return <span key={index} className="mini-bar is-empty" />;
        }
        const ratio =
          max !== undefined && max > 0
            ? Math.min(1, Math.max(0, bucket.last / max))
            : span > 0
              ? (bucket.last - low) / span
              : 0.6;
        const height =
          max !== undefined
            ? Math.max(4, Math.round(ratio * 100))
            : Math.max(18, Math.round(ratio * 100));
        return (
          <span
            key={index}
            className={`mini-bar${index === lastColumn ? ' is-last' : ''}`}
            style={{ height: `${height}%` }}
          />
        );
      })}
    </span>
  );
}

export type MeterTone = 'ok' | 'warn' | 'alarm' | 'muted';

export interface SegmentMeterProps {
  segments: number;
  filled: number;
  tone?: MeterTone;
  label?: string;
  className?: string;
}

/** Discrete segmented meter shared by signal quality and the audio VU display. */
export function SegmentMeter({
  segments,
  filled,
  tone = 'muted',
  label,
  className,
}: SegmentMeterProps) {
  const total = Math.max(1, Math.floor(segments));
  const count = Math.max(0, Math.min(total, Math.round(filled)));

  return (
    <span
      className={`segment-meter tone-${tone} ${className ?? ''}`}
      role="img"
      aria-label={label}
    >
      {Array.from({ length: total }, (_, index) => (
        <span key={index} className={`segment${index < count ? ' is-on' : ''}`} />
      ))}
    </span>
  );
}
