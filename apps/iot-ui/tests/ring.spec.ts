import { describe, expect, it } from 'vitest';
import {
  DeviceHistory,
  RingBuffer,
  downsampleMinMax,
  formatBytes,
  minMaxBuckets,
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
    expect(formatBytes(512)).toBe('0.50 KiB');
    expect(formatBytes(20 * 1024)).toBe('20.0 KiB');
    expect(formatBytes(200 * 1024)).toBe('200 KiB');
  });
});
