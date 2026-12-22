import { hasCapability } from './capabilities';
import { chipTempTier, heapTier, signalTier } from './deviceMetrics';
import { PHASES, type DeviceState } from './schemas';
import type { SessionStatus } from './session';

export const STALE_AFTER_MS = 30_000;
const DROPPED_RECENT_MS = 60_000;

interface DroppedObservation {
  count: number;
  increasedAt: number | null;
}

const droppedObservations = new Map<string, DroppedObservation>();

/** Flags a dropped-intent increment for a short window; the cumulative counter never alerts forever. */
export function droppedRecently(id: string, count: number, now: number): boolean {
  const previous = droppedObservations.get(id);
  if (!previous || count < previous.count) {
    droppedObservations.set(id, { count, increasedAt: null });
    return false;
  }
  if (count > previous.count) {
    droppedObservations.set(id, { count, increasedAt: now });
    return true;
  }
  return previous.increasedAt !== null && now - previous.increasedAt <= DROPPED_RECENT_MS;
}

export function resetDroppedTracking(): void {
  droppedObservations.clear();
}

export type AttentionCode =
  | 'connection'
  | 'error'
  | 'link'
  | 'heap-tight'
  | 'heap-critical'
  | 'chip-temp-warn'
  | 'chip-temp-critical'
  | 'signal'
  | 'dropped'
  | 'stale';

export type AttentionSeverity = 'warn' | 'alarm';

export interface AttentionReason {
  code: AttentionCode;
  severity: AttentionSeverity;
}

export interface AttentionContext {
  status: SessionStatus | string;
  state: DeviceState | null;
  error?: string | null;
  updatedAt?: number;
  heapTotal?: number;
  droppedRecent?: boolean;
  now: number;
}

/** Summarizes connection, network and runtime risks without inventing missing telemetry. */
export function attentionReasons({
  status,
  state,
  error,
  updatedAt,
  heapTotal,
  droppedRecent = false,
  now,
}: AttentionContext): AttentionReason[] {
  // Manual pause is a neutral operator choice, not a health alert.
  if (status === 'disconnected') {
    return [];
  }
  const reasons: AttentionReason[] = [];
  if (status === 'lost' || status === 'refused') {
    reasons.push({ code: 'connection', severity: 'alarm' });
  }
  if (error) {
    reasons.push({ code: 'error', severity: 'alarm' });
  }
  if (state) {
    if (hasCapability(state, 'network')) {
      const phase = PHASES[state.link.phase] ?? 'off';
      if (phase === 'failed' || state.link.error !== 0) {
        reasons.push({ code: 'link', severity: 'alarm' });
      }
      const rssi = state.link.rssi;
      if (rssi !== null && signalTier(rssi) === 'poor') {
        reasons.push({ code: 'signal', severity: 'warn' });
      }
    }
    if (heapTotal !== undefined && heapTotal > 0) {
      const used = Math.max(heapTotal - state.health.heapFree, 0);
      const tier = heapTier((used * 100) / heapTotal);
      if (tier === 'critical') {
        reasons.push({ code: 'heap-critical', severity: 'alarm' });
      } else if (tier === 'tight') {
        reasons.push({ code: 'heap-tight', severity: 'warn' });
      }
    }
    // CPU load is an estimate from the coordinator loop, so it never raises an alert.
    const tempTier = chipTempTier(state.health.temperatureC10);
    if (tempTier === 'critical') {
      reasons.push({ code: 'chip-temp-critical', severity: 'alarm' });
    } else if (tempTier === 'warn') {
      reasons.push({ code: 'chip-temp-warn', severity: 'warn' });
    }
    if (droppedRecent) {
      reasons.push({ code: 'dropped', severity: 'warn' });
    }
    if (status === 'open' && updatedAt !== undefined && now - updatedAt > STALE_AFTER_MS) {
      reasons.push({ code: 'stale', severity: 'warn' });
    }
  }
  return reasons;
}

export function attentionScore(reasons: readonly AttentionReason[]): number {
  let score = 0;
  for (const reason of reasons) {
    score += reason.severity === 'alarm' ? 10 : 1;
  }
  return score;
}

/** First alarm if any, otherwise the first warning; drives compact severity chips. */
export function primaryAttention(reasons: readonly AttentionReason[]): AttentionReason | null {
  return reasons.find((reason) => reason.severity === 'alarm') ?? reasons[0] ?? null;
}
