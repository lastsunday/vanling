import { describe, expect, it } from 'vitest';
import {
  DeviceHistory,
  RingBuffer,
  counterRate,
  downsampleMinMax,
  formatBytes,
  formatMessageCount,
  formatMessageRate,
  formatRate,
  formatTraffic,
  heapBytes,
  heapPair,
  minMaxBuckets,
  trafficParts,
  trafficRates,
  wsRates,
  type HistorySample,
} from '../src/ring';

const sample = (t: number, v: number): HistorySample => ({
  t,
  heapFree: v,
  heapMin: v,
  level: v,
  rssi: -50,
  accel: [0, 0, 1_000],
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
});

describe('the device ring buffer', () => {
  it('keeps the newest items in order once full', () => {
    const ring = new RingBuffer<number>(3);
    ring.push(1);
    ring.push(2);
    expect(ring.latest()).toBe(2);
    ring.push(3);
    ring.push(4);
    expect(ring.size).toBe(3);
    expect(ring.toArray()).toEqual([2, 3, 4]);
    ring.clear();
    expect(ring.size).toBe(0);
    expect(ring.latest()).toBeUndefined();
  });

  it('throttles samples and slices a time window', () => {
    const history = new DeviceHistory();
    expect(history.push(sample(1_000, 1))).toBe(true);
    expect(history.push(sample(1_100, 2))).toBe(false);
    expect(history.push(sample(1_300, 3))).toBe(true);
    expect(history.window(1_400, 200).map((item) => item.heapFree)).toEqual([3]);
    expect(history.window(2_000, 2_000).map((item) => item.heapFree)).toEqual([1, 3]);
  });

  it('groups time-series points into min/max columns', () => {
    const buckets = downsampleMinMax(
      [
        { t: 0, v: 1 },
        { t: 10, v: 5 },
        { t: 20, v: 2 },
        { t: 90, v: 8 },
        { t: 100, v: 9 },
        { t: 30, v: Number.NaN },
      ],
      0,
      100,
      2,
    );
    expect(buckets).toEqual([
      { column: 0, min: 1, max: 5, first: 1, last: 2 },
      { column: 1, min: 8, max: 9, first: 8, last: 9 },
    ]);
    expect(downsampleMinMax([], 0, 1, 2)).toEqual([]);
    expect(downsampleMinMax([{ t: 1, v: 1 }], 0, 1, 0)).toEqual([]);
  });

  it('splits a value series into envelope buckets and ignores non-finite points', () => {
    const buckets = minMaxBuckets([1, 4, Number.NaN, 2, 9, 3], 3);
    expect(buckets).toHaveLength(3);
    expect(buckets[0]).toMatchObject({ column: 0, min: 1, max: 4, first: 1, last: 4 });
    expect(buckets[1]).toMatchObject({ column: 1, min: 2, max: 2, first: 2, last: 2 });
    expect(buckets[2]).toMatchObject({ column: 2, min: 3, max: 9, first: 9, last: 3 });
    expect(minMaxBuckets([], 3)).toEqual([]);
  });

  it('formats byte sizes compactly', () => {
    expect(formatBytes(Number.NaN)).toBe('—');
    expect(formatBytes(undefined)).toBe('—');
    expect(formatBytes(512)).toBe('0.50 KiB');
    expect(formatBytes(20 * 1024)).toBe('20.0 KiB');
    expect(formatBytes(200 * 1024)).toBe('200 KiB');
    expect(formatBytes(2 * 1024 ** 2)).toBe('2.00 MiB');
    expect(formatBytes(20 * 1024 ** 2)).toBe('20.0 MiB');
    expect(formatBytes(3 * 1024 ** 3)).toBe('3.00 GiB');
  });

  it('formats traffic with fixed decimals and shared heap units', () => {
    expect(formatTraffic(null)).toBe('—');
    expect(formatTraffic(512)).toBe('512.00 B');
    expect(formatTraffic(3_072)).toBe('3.00 KiB');
    expect(formatTraffic(20 * 1024)).toBe('20.00 KiB');
    expect(formatTraffic(2 * 1024 ** 3)).toBe('2.00 GiB');
    expect(trafficParts(512)).toEqual({ number: '512.00', unit: 'B' });
    expect(trafficParts(null)).toBeNull();
    expect(heapPair(1_024, 2_048)).toEqual({ used: '1', total: '2 KiB' });
    expect(heapPair(5.5 * 1024 ** 2, 8 * 1024 ** 2)).toEqual({
      used: '5.50',
      total: '8.00 MiB',
    });
    expect(heapBytes(1_024, 2_048)).toBe('1 KiB');
    expect(heapBytes(1.5 * 1024 ** 2, 8 * 1024 ** 2)).toBe('1.50 MiB');
  });

  it('formats traffic rates and rejects counter resets', () => {
    expect(formatRate(null)).toBe('—');
    expect(formatRate(0)).toBe('0.00 B/s');
    expect(formatRate(512)).toBe('512.00 B/s');
    expect(formatRate(2048)).toBe('2.00 KiB/s');
    expect(formatRate(20 * 1024)).toBe('20.00 KiB/s');
    expect(counterRate(100, 300, 1_000)).toBe(200);
    expect(counterRate(300, 100, 1_000)).toBeNull();
    expect(counterRate(null, 100, 1_000)).toBeNull();
    expect(counterRate(100, 200, 0)).toBeNull();
  });

  it('derives upload and download rates from the newest two samples', () => {
    const history = new DeviceHistory();
    history.push({ ...sample(1_000, 0), rxBytes: 1_000, txBytes: 100 });
    history.push({ ...sample(2_000, 0), rxBytes: 3_048, txBytes: 612 });
    expect(trafficRates(history.ring.toArray())).toEqual({ rx: 2_048, tx: 512 });
    expect(trafficRates(history.ring.toArray().slice(1))).toEqual({ rx: null, tx: null });
  });

  it('derives WebSocket rates from counters and treats rollback as unknown', () => {
    const history = new DeviceHistory();
    history.push({
      ...sample(1_000, 0),
      wsRxBytes: 100,
      wsTxBytes: 10,
      wsRxMessages: 5,
      wsTxMessages: 2,
    });
    history.push({
      ...sample(2_000, 0),
      wsRxBytes: 300,
      wsTxBytes: 1_034,
      wsRxMessages: 17,
      wsTxMessages: 2,
    });
    expect(wsRates(history.ring.toArray())).toEqual({
      rxBytes: 200,
      txBytes: 1_024,
      rxMessages: 12,
      txMessages: 0,
    });
    expect(formatMessageRate(12)).toBe('12.00');
    expect(formatMessageRate(0)).toBe('0.00');
    expect(formatMessageRate(1.25)).toBe('1.25');
    expect(formatMessageRate(null)).toBeNull();
    expect(formatMessageCount(123)).toBe('123.00');
    expect(formatMessageCount(0)).toBe('0.00');
    expect(formatMessageCount(null)).toBeNull();

    const rolled = new DeviceHistory();
    rolled.push({ ...sample(1_000, 0), wsRxBytes: 300, wsTxBytes: 100, wsRxMessages: 9, wsTxMessages: 4 });
    rolled.push({ ...sample(2_000, 0), wsRxBytes: 100, wsTxBytes: 100, wsRxMessages: 8, wsTxMessages: 4 });
    expect(wsRates(rolled.ring.toArray())).toEqual({
      rxBytes: null,
      txBytes: 0,
      rxMessages: null,
      txMessages: 0,
    });
    expect(wsRates([])).toEqual({
      rxBytes: null,
      txBytes: null,
      rxMessages: null,
      txMessages: null,
    });
  });
});
