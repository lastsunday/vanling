/** Bounded consumer-side history plus min/max downsampling for the hand-drawn charts. */

export class RingBuffer<T> {
  private readonly items: (T | undefined)[];
  private start = 0;
  private count = 0;

  constructor(readonly capacity: number) {
    this.items = new Array<T | undefined>(Math.max(1, capacity));
  }

  push(item: T): void {
    if (this.count === this.items.length) {
      this.items[this.start] = item;
      this.start = (this.start + 1) % this.items.length;
      return;
    }
    this.items[(this.start + this.count) % this.items.length] = item;
    this.count += 1;
  }

  clear(): void {
    this.items.fill(undefined);
    this.start = 0;
    this.count = 0;
  }

  get size(): number {
    return this.count;
  }

  latest(): T | undefined {
    if (this.count === 0) {
      return undefined;
    }
    return this.items[(this.start + this.count - 1) % this.items.length];
  }

  toArray(): T[] {
    const out: T[] = [];
    for (let index = 0; index < this.count; index += 1) {
      out.push(this.items[(this.start + index) % this.items.length] as T);
    }
    return out;
  }
}

export interface HistorySample {
  t: number;
  heapFree: number;
  heapMin: number;
  level: number;
  rssi: number | null;
  accel: [number, number, number];
  gyro: [number, number, number];
  tilt: [number, number, number];
  dropped: number;
  served: number;
  actions: number;
}

export interface SeriesPoint {
  t: number;
  v: number;
}

export interface Bucket {
  column: number;
  min: number;
  max: number;
  first: number;
  last: number;
}

export const HISTORY_CAPACITY = 1_200;
export const HISTORY_MIN_INTERVAL_MS = 200;

export class DeviceHistory {
  readonly ring = new RingBuffer<HistorySample>(HISTORY_CAPACITY);

  push(sample: HistorySample): boolean {
    const latest = this.ring.latest();
    if (latest && sample.t - latest.t < HISTORY_MIN_INTERVAL_MS) {
      return false;
    }
    this.ring.push(sample);
    return true;
  }

  window(now: number, windowMs: number): HistorySample[] {
    const from = now - windowMs;
    return this.ring.toArray().filter((sample) => sample.t >= from && sample.t <= now);
  }
}

/** Groups points into `columns` time buckets across `[from, to]`, keeping first/last/min/max. */
export function downsampleMinMax(
  points: readonly SeriesPoint[],
  from: number,
  to: number,
  columns: number,
): Bucket[] {
  if (columns <= 0 || points.length === 0 || to <= from) {
    return [];
  }
  const span = to - from;
  const buckets = new Map<number, Bucket>();
  for (const point of points) {
    if (point.t < from || point.t > to || !Number.isFinite(point.v)) {
      continue;
    }
    const raw = Math.floor(((point.t - from) / span) * columns);
    const column = Math.max(0, Math.min(columns - 1, raw));
    const bucket = buckets.get(column);
    if (!bucket) {
      buckets.set(column, {
        column,
        min: point.v,
        max: point.v,
        first: point.v,
        last: point.v,
      });
    } else {
      bucket.min = Math.min(bucket.min, point.v);
      bucket.max = Math.max(bucket.max, point.v);
      bucket.last = point.v;
    }
  }
  return [...buckets.values()].sort((a, b) => a.column - b.column);
}

/** Value-series variant for sparklines; same envelope, index-based when no time window is given. */
export function minMaxBuckets(values: readonly number[], columns: number): Bucket[] {
  if (columns <= 0 || values.length === 0) {
    return [];
  }
  const buckets: Bucket[] = [];
  for (let column = 0; column < columns; column += 1) {
    const from = Math.floor((column * values.length) / columns);
    const to = Math.max(from + 1, Math.floor(((column + 1) * values.length) / columns));
    let min = Infinity;
    let max = -Infinity;
    let first = 0;
    let last = 0;
    let any = false;
    for (let index = from; index < Math.min(to, values.length); index += 1) {
      const value = values[index];
      if (!Number.isFinite(value)) {
        continue;
      }
      if (!any) {
        first = value;
        any = true;
      }
      last = value;
      min = Math.min(min, value);
      max = Math.max(max, value);
    }
    if (any) {
      buckets.push({ column, min, max, first, last });
    }
  }
  return buckets;
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes)) {
    return '—';
  }
  const kib = bytes / 1024;
  return `${kib >= 100 ? kib.toFixed(0) : kib.toFixed(kib >= 10 ? 1 : 2)} KiB`;
}
