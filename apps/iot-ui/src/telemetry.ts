/** Pure series builders and window statistics derived from browser-side device history. */

import { hasCapability } from './capabilities';
import {
  counterRate,
  trafficParts,
  type DeviceHistory,
  type HistorySample,
  type SeriesPoint,
} from './ring';
import type { DeviceState } from './schemas';

export interface SeriesStats {
  current: number | null;
  min: number | null;
  avg: number | null;
  max: number | null;
}

export function statsOf(points: readonly SeriesPoint[]): SeriesStats {
  let min = Infinity;
  let max = -Infinity;
  let sum = 0;
  let count = 0;
  let current: number | null = null;
  for (const point of points) {
    if (!Number.isFinite(point.v)) {
      continue;
    }
    min = Math.min(min, point.v);
    max = Math.max(max, point.v);
    sum += point.v;
    count += 1;
    current = point.v;
  }
  return count === 0
    ? { current: null, min: null, avg: null, max: null }
    : { current, min, avg: sum / count, max };
}

export function heapUsedPercent(heapFree: number, heapTotal: number): number | null {
  if (!Number.isFinite(heapTotal) || heapTotal <= 0) {
    return null;
  }
  return Math.max(0, Math.min(((heapTotal - heapFree) * 100) / heapTotal, 100));
}

export function heapUsagePoints(history: DeviceHistory | undefined, heapTotal: number): SeriesPoint[] {
  if (!history || !Number.isFinite(heapTotal) || heapTotal <= 0) {
    return [];
  }
  const points: SeriesPoint[] = [];
  for (const sample of history.ring.toArray()) {
    const used = heapUsedPercent(sample.heapFree, heapTotal);
    if (used !== null) {
      points.push({ t: sample.t, v: used });
    }
  }
  return points;
}

export function rssiPoints(history: DeviceHistory | undefined): SeriesPoint[] {
  if (!history) {
    return [];
  }
  const points: SeriesPoint[] = [];
  for (const sample of history.ring.toArray()) {
    if (sample.rssi !== null && Number.isFinite(sample.rssi)) {
      points.push({ t: sample.t, v: sample.rssi });
    }
  }
  return points;
}

export function levelPoints(history: DeviceHistory | undefined): SeriesPoint[] {
  if (!history) {
    return [];
  }
  return history.ring.toArray().map((sample) => ({ t: sample.t, v: sample.level }));
}

/** Per-second growth of any monotonic counter sample; resets and gaps are skipped. */
export function ratePoints(
  history: DeviceHistory | undefined,
  pick: (sample: HistorySample) => number | null,
): SeriesPoint[] {
  if (!history) {
    return [];
  }
  const samples = history.ring.toArray();
  const points: SeriesPoint[] = [];
  for (let index = 1; index < samples.length; index += 1) {
    const previous = samples[index - 1]!;
    const current = samples[index]!;
    const rate = counterRate(pick(previous), pick(current), current.t - previous.t);
    if (rate !== null) {
      points.push({ t: current.t, v: rate });
    }
  }
  return points;
}

export function trafficRatePoints(
  history: DeviceHistory | undefined,
  direction: 'rx' | 'tx',
): SeriesPoint[] {
  return ratePoints(history, (sample) =>
    direction === 'rx' ? sample.rxBytes : sample.txBytes,
  );
}

export function wsMessageRatePoints(
  history: DeviceHistory | undefined,
  direction: 'rx' | 'tx',
): SeriesPoint[] {
  return ratePoints(history, (sample) =>
    direction === 'rx' ? sample.wsRxMessages : sample.wsTxMessages,
  );
}

export function temperaturePoints(history: DeviceHistory | undefined): SeriesPoint[] {
  if (!history) {
    return [];
  }
  const points: SeriesPoint[] = [];
  for (const sample of history.ring.toArray()) {
    if (
      typeof sample.temperatureC10 === 'number' &&
      Number.isFinite(sample.temperatureC10)
    ) {
      points.push({ t: sample.t, v: sample.temperatureC10 / 10 });
    }
  }
  return points;
}

export function cpuLoadPoints(history: DeviceHistory | undefined): SeriesPoint[] {
  if (!history) {
    return [];
  }
  const points: SeriesPoint[] = [];
  for (const sample of history.ring.toArray()) {
    if (typeof sample.cpuLoad === 'number' && Number.isFinite(sample.cpuLoad)) {
      points.push({ t: sample.t, v: sample.cpuLoad });
    }
  }
  return points;
}

export function tiltPoints(
  history: DeviceHistory | undefined,
  axis: 0 | 1 | 2,
): SeriesPoint[] {
  if (!history) {
    return [];
  }
  return history.ring.toArray().map((sample) => ({
    t: sample.t,
    v: (sample.tilt[axis] ?? 0) / 10,
  }));
}

/** Short axis/legend label for byte rates, e.g. `1.2K` (unit `/s` is appended by the chart). */
export function formatCompactRate(value: number): string {
  const parts = trafficParts(value);
  if (!parts) {
    return '—';
  }
  const numeric = Number(parts.number);
  const unit = parts.unit === 'B' ? 'B' : parts.unit.replace('iB', '');
  return `${numeric >= 100 ? numeric.toFixed(0) : numeric.toFixed(1)}${unit}`;
}

export type TelemetryMetricId =
  | 'heap'
  | 'rssi'
  | 'level'
  | 'http'
  | 'intents'
  | 'traffic'
  | 'wsMessages';

const METRIC_ORDER: readonly TelemetryMetricId[] = [
  'heap',
  'rssi',
  'level',
  'http',
  'intents',
  'traffic',
  'wsMessages',
];

export function availableTelemetryMetrics(
  state: DeviceState,
  heapTotal: number | undefined,
): TelemetryMetricId[] {
  const network = hasCapability(state, 'network');
  const audio = hasCapability(state, 'audio');
  return METRIC_ORDER.filter((id) => {
    if (id === 'heap') {
      return heapTotal !== undefined && heapTotal > 0;
    }
    if (id === 'rssi' || id === 'traffic' || id === 'wsMessages') {
      return network;
    }
    if (id === 'level') {
      return audio;
    }
    return true;
  });
}
