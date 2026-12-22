const RSSI_GOOD = -60;
const RSSI_FAIR = -75;
const HEAP_TIGHT = 85;
const HEAP_CRITICAL = 95;
const AGE_FRESH_SECONDS = 5;

export const UPDATED_KEYS = {
  now: 'device.updatedNow',
  seconds: 'device.updatedSeconds',
  minutes: 'device.updatedMinutes',
  hours: 'device.updatedHours',
} as const;

export type SignalTier = 'good' | 'fair' | 'poor' | 'unknown';
export type HeapTier = 'ok' | 'tight' | 'critical';

export function signalTier(rssi: number | null): SignalTier {
  if (rssi === null) {
    return 'unknown';
  }
  if (rssi >= RSSI_GOOD) {
    return 'good';
  }
  return rssi >= RSSI_FAIR ? 'fair' : 'poor';
}

export function signalBars(rssi: number | null): number {
  if (rssi === null) {
    return 0;
  }
  if (rssi >= -50) {
    return 5;
  }
  if (rssi >= -60) {
    return 4;
  }
  if (rssi >= -70) {
    return 3;
  }
  if (rssi >= -80) {
    return 2;
  }
  return 1;
}

export function heapTier(percent: number): HeapTier {
  if (percent >= HEAP_CRITICAL) {
    return 'critical';
  }
  return percent >= HEAP_TIGHT ? 'tight' : 'ok';
}

export function ageOf(
  now: number,
  updatedAt: number,
): { unit: keyof typeof UPDATED_KEYS; value: number } {
  const seconds = Math.max(0, Math.floor((now - updatedAt) / 1000));
  if (seconds < AGE_FRESH_SECONDS) {
    return { unit: 'now', value: 0 };
  }
  if (seconds < 60) {
    return { unit: 'seconds', value: seconds };
  }
  if (seconds < 3600) {
    return { unit: 'minutes', value: Math.floor(seconds / 60) };
  }
  return { unit: 'hours', value: Math.floor(seconds / 3600) };
}

/** Compact mm:ss or h:mm:ss for media task elapsed/total time. */
export function formatClock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1_000));
  const hours = Math.floor(total / 3_600);
  const minutes = Math.floor((total % 3_600) / 60);
  const seconds = String(total % 60).padStart(2, '0');
  return hours > 0
    ? `${hours}:${String(minutes).padStart(2, '0')}:${seconds}`
    : `${minutes}:${seconds}`;
}
