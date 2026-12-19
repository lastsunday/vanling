import type { ToastTone } from './toastTypes';

export type { ToastTone };

export interface ToastItem {
  id: number;
  message: string;
  tone: ToastTone;
}

const listeners = new Set<() => void>();
let current: readonly ToastItem[] = [];
const timers = new Map<number, number>();
let nextId = 1;

function emit() {
  for (const listener of listeners) {
    listener();
  }
}

export function subscribeToasts(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function getToasts(): readonly ToastItem[] {
  return current;
}

export function dismissToast(id: number): void {
  const timer = timers.get(id);
  if (timer !== undefined) {
    window.clearTimeout(timer);
    timers.delete(id);
  }
  if (!current.some((item) => item.id === id)) {
    return;
  }
  current = current.filter((item) => item.id !== id);
  emit();
}

export function clearToasts(): void {
  for (const timer of timers.values()) {
    window.clearTimeout(timer);
  }
  timers.clear();
  if (current.length > 0) {
    current = [];
    emit();
  }
}

/** Shows one non-blocking message; failures and offline states linger longer than confirmations. */
export function notify(message: string, tone: ToastTone = 'info', durationMs?: number): number {
  const id = nextId;
  nextId += 1;
  const ttl = durationMs ?? (tone === 'error' || tone === 'warn' ? 6_000 : 3_200);
  current = [...current.slice(-3), { id, message, tone }];
  emit();
  if (ttl > 0) {
    const timer = window.setTimeout(() => dismissToast(id), ttl);
    timers.set(id, timer);
  }
  return id;
}
