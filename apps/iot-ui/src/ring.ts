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
  rxBytes: number | null;
  txBytes: number | null;
  wsSessions: number | null;
  wsRxBytes: number | null;
  wsTxBytes: number | null;
  wsRxMessages: number | null;
  wsTxMessages: number | null;
  temperatureC10?: number | null;
  cpuLoad?: number | null;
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

export function formatBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes)) {
    return '—';
  }
  if (bytes >= 1024 ** 3) {
    return scaled(bytes / 1024 ** 3, 'GiB');
  }
  if (bytes >= 1024 ** 2) {
    return scaled(bytes / 1024 ** 2, 'MiB');
  }
  return scaled(bytes / 1024, 'KiB');
}

function scaled(value: number, unit: string): string {
  return `${value >= 100 ? value.toFixed(0) : value.toFixed(value >= 10 ? 1 : 2)} ${unit}`;
}

const TRAFFIC_UNITS = ['B', 'KiB', 'MiB', 'GiB', 'TiB'] as const;

export interface TrafficParts {
  number: string;
  unit: string;
}

export function trafficParts(bytes: number | null | undefined): TrafficParts | null {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes)) {
    return null;
  }
  let value = Math.max(0, bytes);
  let unit = 0;
  while (value >= 1024 && unit < TRAFFIC_UNITS.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return { number: value.toFixed(2), unit: TRAFFIC_UNITS[unit] };
}

export function formatTraffic(bytes: number | null | undefined): string {
  const parts = trafficParts(bytes);
  return parts ? `${parts.number} ${parts.unit}` : '—';
}

export function formatRate(bytesPerSecond: number | null | undefined): string {
  const parts = trafficParts(bytesPerSecond);
  return parts ? `${parts.number} ${parts.unit}/s` : '—';
}

function heapUnit(total: number): { size: number; decimals: number; unit: string } {
  if (total >= 1024 ** 3) {
    return { size: 1024 ** 3, decimals: 2, unit: 'GiB' };
  }
  if (total >= 1024 ** 2) {
    return { size: 1024 ** 2, decimals: 2, unit: 'MiB' };
  }
  return { size: 1024, decimals: 0, unit: 'KiB' };
}

export function heapPair(used: number, total: number): { used: string; total: string } {
  const { size, decimals, unit } = heapUnit(total);
  return {
    used: (used / size).toFixed(decimals),
    total: `${(total / size).toFixed(decimals)} ${unit}`,
  };
}

export function heapBytes(bytes: number, total: number): string {
  const { size, decimals, unit } = heapUnit(total);
  return `${(bytes / size).toFixed(decimals)} ${unit}`;
}

/** Per-second counter growth between two samples; counter resets yield null. */
export function counterRate(
  previous: number | null | undefined,
  current: number | null | undefined,
  dtMs: number,
): number | null {
  if (
    previous === null ||
    previous === undefined ||
    current === null ||
    current === undefined ||
    !Number.isFinite(previous) ||
    !Number.isFinite(current) ||
    dtMs <= 0 ||
    current < previous
  ) {
    return null;
  }
  return ((current - previous) * 1000) / dtMs;
}

export interface TrafficRates {
  rx: number | null;
  tx: number | null;
}

export function trafficRates(samples: readonly HistorySample[]): TrafficRates {
  const latest = samples.at(-1);
  const previous = samples.at(-2);
  if (!latest || !previous) {
    return { rx: null, tx: null };
  }
  const dt = latest.t - previous.t;
  return {
    rx: counterRate(previous.rxBytes, latest.rxBytes, dt),
    tx: counterRate(previous.txBytes, latest.txBytes, dt),
  };
}

export interface WsRates {
  rxBytes: number | null;
  txBytes: number | null;
  rxMessages: number | null;
  txMessages: number | null;
}

export function wsRates(samples: readonly HistorySample[]): WsRates {
  const latest = samples.at(-1);
  const previous = samples.at(-2);
  if (!latest || !previous) {
    return { rxBytes: null, txBytes: null, rxMessages: null, txMessages: null };
  }
  const dt = latest.t - previous.t;
  return {
    rxBytes: counterRate(previous.wsRxBytes, latest.wsRxBytes, dt),
    txBytes: counterRate(previous.wsTxBytes, latest.wsTxBytes, dt),
    rxMessages: counterRate(previous.wsRxMessages, latest.wsRxMessages, dt),
    txMessages: counterRate(previous.wsTxMessages, latest.wsTxMessages, dt),
  };
}

/** Message rates and counts use the same two-decimal precision as traffic bytes. */
export function formatMessageRate(value: number | null | undefined): string | null {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return null;
  }
  return Math.max(0, value).toFixed(2);
}

export function formatMessageCount(value: number | null | undefined): string | null {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return null;
  }
  return Math.max(0, value).toFixed(2);
}
