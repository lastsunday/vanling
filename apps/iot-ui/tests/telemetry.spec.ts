import { describe, expect, it } from 'vitest';
import {
  availableTelemetryMetrics,
  cpuLoadPoints,
  heapUsagePoints,
  levelPoints,
  rssiPoints,
  statsOf,
  temperaturePoints,
  tiltPoints,
  trafficRatePoints,
  wsMessageRatePoints,
} from '../src/telemetry';
import { DeviceHistory, type HistorySample } from '../src/ring';
import { BACKED } from '../src/schemas';
import { state } from './fixtures';

function historyOf(samples: Partial<HistorySample>[]): DeviceHistory {
  const history = new DeviceHistory();
  samples.forEach((sample, index) => {
    history.push({
      t: index * 1_000,
      heapFree: 1_024,
      heapMin: 1_024,
      level: 0,
      rssi: null,
      accel: [0, 0, 0],
      gyro: [0, 0, 0],
      tilt: [0, 0, 0],
      dropped: 0,
      served: 0,
      actions: 0,
      rxBytes: null,
      txBytes: null,
      wsSessions: null,
      wsRxBytes: null,
      wsTxBytes: null,
      wsRxMessages: null,
      wsTxMessages: null,
      ...sample,
    });
  });
  return history;
}

describe('telemetry series', () => {
  it('computes heap usage percentage, RSSI, level and tilt points', () => {
    const history = historyOf([
      { heapFree: 1_536, rssi: -50, level: 10, tilt: [10, -20, 30] },
      { heapFree: 1_024, rssi: null, level: 20, tilt: [20, -10, 40] },
    ]);
    expect(heapUsagePoints(history, 2_048).map((point) => point.v)).toEqual([25, 50]);
    expect(heapUsagePoints(history, 0)).toEqual([]);
    expect(rssiPoints(history)).toEqual([{ t: 0, v: -50 }]);
    expect(levelPoints(history).map((point) => point.v)).toEqual([10, 20]);
    expect(tiltPoints(history, 0).map((point) => point.v)).toEqual([1, 2]);
    expect(tiltPoints(history, 2).map((point) => point.v)).toEqual([3, 4]);
  });

  it('builds chip temperature and CPU load series while skipping missing samples', () => {
    const history = historyOf([
      { temperatureC10: 427, cpuLoad: 37 },
      { temperatureC10: null, cpuLoad: null },
      { temperatureC10: 510, cpuLoad: 64 },
    ]);
    expect(temperaturePoints(history)).toEqual([
      { t: 0, v: 42.7 },
      { t: 2_000, v: 51 },
    ]);
    expect(cpuLoadPoints(history)).toEqual([
      { t: 0, v: 37 },
      { t: 2_000, v: 64 },
    ]);
    expect(temperaturePoints(historyOf([{ temperatureC10: null }]))).toEqual([]);
  });

  it('derives per-second traffic and WebSocket message rates and skips counter resets', () => {
    const history = historyOf([
      { rxBytes: 1_000, txBytes: 0, wsRxMessages: 10, wsTxMessages: 0 },
      { rxBytes: 3_000, txBytes: 500, wsRxMessages: 14, wsTxMessages: 5 },
      { rxBytes: 500, txBytes: 1_500, wsRxMessages: 20, wsTxMessages: 5 },
    ]);
    expect(trafficRatePoints(history, 'rx').map((point) => point.v)).toEqual([2_000]);
    expect(trafficRatePoints(history, 'tx').map((point) => point.v)).toEqual([500, 1_000]);
    expect(wsMessageRatePoints(history, 'rx').map((point) => point.v)).toEqual([4, 6]);
    expect(wsMessageRatePoints(history, 'tx').map((point) => point.v)).toEqual([5, 0]);
  });

  it('summarizes finite points and ignores gaps', () => {
    expect(statsOf([])).toEqual({ current: null, min: null, avg: null, max: null });
    const stats = statsOf([
      { t: 0, v: 10 },
      { t: 1, v: Number.NaN },
      { t: 2, v: 20 },
      { t: 3, v: 30 },
    ]);
    expect(stats.current).toBe(30);
    expect(stats.min).toBe(10);
    expect(stats.max).toBe(30);
    expect(stats.avg).toBe(20);
  });

  it('filters overview metrics by capabilities and heap total', () => {
    expect(availableTelemetryMetrics(state, 2_048)).toEqual([
      'heap',
      'rssi',
      'level',
      'http',
      'intents',
      'traffic',
      'wsMessages',
    ]);
    const noNetwork = { ...state, backed: state.backed & ~BACKED.network };
    expect(availableTelemetryMetrics(noNetwork, 0)).toEqual(['level', 'http', 'intents']);
  });
});
