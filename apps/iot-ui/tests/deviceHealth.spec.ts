import { beforeEach, describe, expect, it } from 'vitest';
import {
  attentionReasons,
  attentionScore,
  droppedRecently,
  primaryAttention,
  resetDroppedTracking,
  STALE_AFTER_MS,
  type AttentionCode,
} from '../src/deviceHealth';
import {
  chipTempTier,
  formatChipRevision,
  formatChipTemperature,
  formatClock,
  formatCpuLoad,
  formatCrashedBoots,
  formatDuration,
  formatStackPeak,
} from '../src/deviceMetrics';
import type { DeviceState } from '../src/schemas';
import { info, state } from './fixtures';

const NOW = 1_000_000;

function withState(patch: Partial<DeviceState>): DeviceState {
  return { ...state, ...patch };
}

function codes(reasons: readonly { code: AttentionCode }[]): AttentionCode[] {
  return reasons.map((reason) => reason.code);
}

beforeEach(() => {
  resetDroppedTracking();
});

describe('device attention helpers', () => {
  it('is quiet for a fresh, healthy online device', () => {
    const reasons = attentionReasons({
      status: 'open',
      state,
      error: null,
      updatedAt: NOW - 2_000,
      heapTotal: info.heapTotal,
      now: NOW,
    });
    expect(reasons).toEqual([]);
    expect(attentionScore(reasons)).toBe(0);
  });

  it('treats manual pause as neutral even with stale or alarming data', () => {
    const reasons = attentionReasons({
      status: 'disconnected',
      state: withState({ dropped: 4, link: { ...state.link, phase: 4, error: 1 } }),
      error: 'boom',
      updatedAt: NOW - 60_000,
      heapTotal: info.heapTotal,
      now: NOW,
    });
    expect(reasons).toEqual([]);
  });

  it('reports connection and snapshot errors as alarms', () => {
    for (const status of ['lost', 'refused']) {
      const reasons = attentionReasons({
        status,
        state: null,
        updatedAt: NOW,
        now: NOW,
      });
      expect(codes(reasons)).toEqual(['connection']);
      expect(reasons[0].severity).toBe('alarm');
    }
    expect(
      attentionReasons({ status: 'connecting', state: null, now: NOW }),
    ).toEqual([]);
    const errored = attentionReasons({
      status: 'open',
      state,
      error: 'socket closed',
      updatedAt: NOW,
      now: NOW,
    });
    expect(codes(errored)).toEqual(['error']);
    expect(errored[0].severity).toBe('alarm');
  });

  it('reports link failures only when the device has a network capability', () => {
    const failed = withState({
      link: { ...state.link, phase: 4, error: 0 },
    });
    expect(
      codes(
        attentionReasons({
          status: 'open',
          state: failed,
          updatedAt: NOW,
          now: NOW,
        }),
      ),
    ).toEqual(['link']);
    expect(
      codes(
        attentionReasons({
          status: 'open',
          state: withState({ link: { ...state.link, error: 2 } }),
          updatedAt: NOW,
          now: NOW,
        }),
      ),
    ).toEqual(['link']);

    const noNetwork = withState({ backed: state.backed & ~16, dropped: 0 });
    expect(
      attentionReasons({
        status: 'open',
        state: { ...noNetwork, link: { ...state.link, phase: 4, error: 1, rssi: -90 } },
        updatedAt: NOW,
        now: NOW,
      }),
    ).toEqual([]);
  });

  it('flags weak signal, heap pressure, dropped intents and stale data', () => {
    expect(
      codes(
        attentionReasons({
          status: 'open',
          state: withState({ link: { ...state.link, rssi: -80 } }),
          updatedAt: NOW,
          now: NOW,
        }),
      ),
    ).toEqual(['signal']);
    expect(
      attentionReasons({
        status: 'open',
        state: withState({ link: { ...state.link, rssi: -75 } }),
        updatedAt: NOW,
        now: NOW,
      }),
    ).toEqual([]);

    const tight = attentionReasons({
      status: 'open',
      state: withState({ health: { ...state.health, heapFree: 100 } }),
      heapTotal: 1_000,
      updatedAt: NOW,
      now: NOW,
    });
    expect(codes(tight)).toEqual(['heap-tight']);
    expect(tight[0].severity).toBe('warn');

    const critical = attentionReasons({
      status: 'open',
      state: withState({ health: { ...state.health, heapFree: 40 } }),
      heapTotal: 1_000,
      updatedAt: NOW,
      now: NOW,
    });
    expect(codes(critical)).toEqual(['heap-critical']);
    expect(critical[0].severity).toBe('alarm');

    expect(
      codes(
        attentionReasons({
          status: 'open',
          state: withState({ dropped: 1 }),
          updatedAt: NOW,
          now: NOW,
        }),
      ),
    ).toEqual([]);
    expect(
      codes(
        attentionReasons({
          status: 'open',
          state: withState({ dropped: 1 }),
          droppedRecent: true,
          updatedAt: NOW,
          now: NOW,
        }),
      ),
    ).toEqual(['dropped']);

    expect(
      codes(
        attentionReasons({
          status: 'open',
          state,
          updatedAt: NOW - STALE_AFTER_MS,
          now: NOW,
        }),
      ),
    ).toEqual([]);
    expect(
      codes(
        attentionReasons({
          status: 'open',
          state,
          updatedAt: NOW - STALE_AFTER_MS - 1,
          now: NOW,
        }),
      ),
    ).toEqual(['stale']);
  });

  it('raises chip temperature warnings without turning CPU load into an alert', () => {
    const at = (temperatureC10: number | null | undefined, cpuLoad = 99) =>
      attentionReasons({
        status: 'open',
        state: withState({
          health: { ...state.health, temperatureC10, cpuLoad },
        }),
        updatedAt: NOW,
        now: NOW,
      });
    expect(at(699)).toEqual([]);
    expect(at(700)).toEqual([{ code: 'chip-temp-warn', severity: 'warn' }]);
    expect(at(849)).toEqual([{ code: 'chip-temp-warn', severity: 'warn' }]);
    expect(at(850)).toEqual([{ code: 'chip-temp-critical', severity: 'alarm' }]);
    expect(at(null)).toEqual([]);
    expect(at(undefined)).toEqual([]);
    expect(at(427, 100)).toEqual([]);
  });

  it('formats diagnostics and renders missing values as dashes', () => {
    expect(chipTempTier(699)).toBe('ok');
    expect(chipTempTier(700)).toBe('warn');
    expect(chipTempTier(849)).toBe('warn');
    expect(chipTempTier(850)).toBe('critical');
    expect(chipTempTier(null)).toBe('unknown');
    expect(formatChipTemperature(427)).toBe('42.7 °C');
    expect(formatChipTemperature(null)).toBe('—');
    expect(formatCpuLoad(0)).toBe('0%');
    expect(formatCpuLoad(undefined)).toBe('—');
    expect(formatCrashedBoots(0)).toBe('0');
    expect(formatCrashedBoots(null)).toBe('—');
    expect(formatChipRevision(0, 2)).toBe('0.2');
    expect(formatChipRevision(undefined, 2)).toBe('—');
    expect(formatStackPeak(4_780, 8_192)).toBe('4780 / 8192 B');
    expect(formatStackPeak(null, 8_192)).toBe('—');
  });

  it('flags dropped intents only when the counter increases during observation', () => {
    expect(droppedRecently('device-a', 2, NOW)).toBe(false);
    expect(droppedRecently('device-a', 2, NOW + 10_000)).toBe(false);
    expect(droppedRecently('device-a', 3, NOW + 11_000)).toBe(true);
    expect(droppedRecently('device-a', 3, NOW + 70_000)).toBe(true);
    expect(droppedRecently('device-a', 3, NOW + 71_001)).toBe(false);
    expect(droppedRecently('device-a', 0, NOW + 72_000)).toBe(false);
    expect(droppedRecently('device-a', 1, NOW + 73_000)).toBe(true);
  });

  it('scores alarms above warnings and formats task clocks', () => {
    expect(
      attentionScore([
        { code: 'connection', severity: 'alarm' },
        { code: 'signal', severity: 'warn' },
        { code: 'stale', severity: 'warn' },
      ]),
    ).toBe(12);
    expect(formatClock(0)).toBe('0:00');
    expect(formatClock(65_000)).toBe('1:05');
    expect(formatClock(3_665_000)).toBe('1:01:05');
    expect(formatDuration(9)).toBe('9s');
    expect(formatDuration(245)).toBe('4m 5s');
    expect(formatDuration(3 * 3600 + 12 * 60)).toBe('3h 12m');
  });

  it('picks the first alarm before warnings for compact chips', () => {
    expect(primaryAttention([])).toBeNull();
    expect(
      primaryAttention([
        { code: 'signal', severity: 'warn' },
        { code: 'heap-critical', severity: 'alarm' },
      ]),
    ).toEqual({ code: 'heap-critical', severity: 'alarm' });
    expect(
      primaryAttention([
        { code: 'signal', severity: 'warn' },
        { code: 'dropped', severity: 'warn' },
      ]),
    ).toEqual({ code: 'signal', severity: 'warn' });
  });
});
