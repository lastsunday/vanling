const RSSI_GOOD = -60;
const RSSI_FAIR = -80;
const HEAP_TIGHT = 85;
const HEAP_CRITICAL = 95;

export type AgeUnit = 'seconds' | 'minutes' | 'hours';

export const UPDATED_KEYS = {
  seconds: 'device.updatedSeconds',
  minutes: 'device.updatedMinutes',
  hours: 'device.updatedHours',
} as const;

const UPDATED_SHORT_KEYS = {
  seconds: 'device.updatedSecondsShort',
  minutes: 'device.updatedMinutesShort',
  hours: 'device.updatedHoursShort',
} as const;

type Translator = (key: string, options?: Record<string, unknown>) => string;

export const CHIP_TEMP_WARN_C10 = 700;
export const CHIP_TEMP_CRITICAL_C10 = 850;

export type SignalTier = 'good' | 'fair' | 'poor' | 'unknown';
export type HeapTier = 'ok' | 'tight' | 'critical';
export type ChipTempTier = 'ok' | 'warn' | 'critical' | 'unknown';

const RESET_REASON_KEYS = [
  'unknown',
  'powerOn',
  'software',
  'watchdog',
  'brownOut',
  'deepSleep',
  'other',
] as const;

export function chipTempTier(celsiusTenths: number | null | undefined): ChipTempTier {
  if (typeof celsiusTenths !== 'number' || !Number.isFinite(celsiusTenths)) {
    return 'unknown';
  }
  if (celsiusTenths >= CHIP_TEMP_CRITICAL_C10) {
    return 'critical';
  }
  return celsiusTenths >= CHIP_TEMP_WARN_C10 ? 'warn' : 'ok';
}

export function formatChipTemperature(celsiusTenths: number | null | undefined): string {
  if (typeof celsiusTenths !== 'number' || !Number.isFinite(celsiusTenths)) {
    return '—';
  }
  return `${(celsiusTenths / 10).toFixed(1)} °C`;
}

export function formatCpuLoad(load: number | null | undefined): string {
  if (typeof load !== 'number' || !Number.isFinite(load)) {
    return '—';
  }
  return `${Math.round(load)}%`;
}

export function resetReasonKey(code: number | null | undefined): string | null {
  if (typeof code !== 'number' || !Number.isInteger(code)) {
    return null;
  }
  return RESET_REASON_KEYS[code] ?? null;
}

export function formatResetReason(
  t: Translator,
  code: number | null | undefined,
): string {
  const key = resetReasonKey(code);
  return key ? t(`diagnostics.resetReasons.${key}`) : '—';
}

export function formatCrashedBoots(count: number | null | undefined): string {
  if (typeof count !== 'number' || !Number.isFinite(count)) {
    return '—';
  }
  return String(Math.max(0, Math.round(count)));
}

export function formatChipRevision(
  major: number | null | undefined,
  minor: number | null | undefined,
): string {
  if (
    typeof major !== 'number' ||
    typeof minor !== 'number' ||
    !Number.isFinite(major) ||
    !Number.isFinite(minor)
  ) {
    return '—';
  }
  return `${major}.${minor}`;
}

export function formatStackPeak(
  used: number | null | undefined,
  total: number | null | undefined,
): string {
  if (
    typeof used !== 'number' ||
    typeof total !== 'number' ||
    !Number.isFinite(used) ||
    !Number.isFinite(total)
  ) {
    return '—';
  }
  return `${used} / ${total} B`;
}

export function signalTier(rssi: number | null): SignalTier {
  if (rssi === null) {
    return 'unknown';
  }
  if (rssi >= RSSI_GOOD) {
    return 'good';
  }
  return rssi > RSSI_FAIR ? 'fair' : 'poor';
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
): { unit: AgeUnit; value: number } {
  const seconds = Math.max(0, Math.floor((now - updatedAt) / 1000));
  if (seconds < 60) {
    return { unit: 'seconds', value: seconds };
  }
  if (seconds < 3600) {
    return { unit: 'minutes', value: Math.floor(seconds / 60) };
  }
  return { unit: 'hours', value: Math.floor(seconds / 3600) };
}

/** Relative update age; the compact form drops the trailing verb for narrow surfaces. */
export function formatUpdated(
  t: Translator,
  now: number,
  updatedAt: number,
  compact = false,
): string {
  const age = ageOf(now, updatedAt);
  const keys = compact ? UPDATED_SHORT_KEYS : UPDATED_KEYS;
  return t(keys[age.unit], { count: age.value });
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

/** Compact uptime such as `3h 12m`, `4m 5s` or `9s`. */
export function formatDuration(seconds: number): string {
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const rest = seconds % 60;
  return hours > 0 ? `${hours}h ${minutes}m` : minutes > 0 ? `${minutes}m ${rest}s` : `${rest}s`;
}
