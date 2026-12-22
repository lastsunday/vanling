import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  clearFeedback,
  flashStopFeedback,
  getStopFeedback,
  subscribeStopFeedback,
} from '../src/feedback';

afterEach(() => {
  vi.useRealTimers();
  clearFeedback();
});

describe('stop feedback', () => {
  it('expires button-border feedback after 1.6s and notifies listeners', () => {
    vi.useFakeTimers();
    const listener = vi.fn();
    const off = subscribeStopFeedback(listener);
    flashStopFeedback('device-1', 'deviceFeedback.stopped', 'ok');
    expect(getStopFeedback('device-1')).toMatchObject({
      message: 'deviceFeedback.stopped',
      tone: 'ok',
    });
    expect(listener).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(1_599);
    expect(getStopFeedback('device-1')).not.toBeNull();
    vi.advanceTimersByTime(1);
    expect(getStopFeedback('device-1')).toBeNull();
    expect(listener).toHaveBeenCalledTimes(2);
    off();
  });
});
