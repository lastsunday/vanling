import { hasCapability } from './capabilities';
import { heapTier, signalTier } from './deviceMetrics';
import { PHASES, type DeviceState } from './schemas';
import type { SessionStatus } from './session';

export const STALE_AFTER_MS = 15_000;

export type AttentionCode =
  | 'connection'
  | 'error'
  | 'link'
  | 'heap-tight'
  | 'heap-critical'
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
  now: number;
}

/** Summarizes connection, network and runtime risks without inventing missing telemetry. */
export function attentionReasons({
  status,
  state,
  error,
  updatedAt,
  heapTotal,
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
    if (state.dropped > 0) {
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
