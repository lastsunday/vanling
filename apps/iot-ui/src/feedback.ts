import type { ToastTone } from './toastTypes';

export interface InlineFeedback {
  id: number;
  message: string;
  tone: ToastTone;
  params?: Record<string, string | number>;
}

const entries = new Map<string, InlineFeedback>();
const timers = new Map<string, number>();
const listeners = new Set<() => void>();
let nextId = 1;

function emit(): void {
  for (const listener of listeners) {
    listener();
  }
}

export function subscribeFeedback(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function getFeedback(scope: string): InlineFeedback | null {
  return entries.get(scope) ?? null;
}

/** Shows a short-lived inline status for one device without shifting layout. */
export function flashFeedback(
  scope: string,
  message: string,
  tone: ToastTone = 'info',
  durationMs?: number,
  params?: Record<string, string | number>,
): number {
  const id = nextId;
  nextId += 1;
  entries.set(scope, { id, message, tone, params });
  const previous = timers.get(scope);
  if (previous !== undefined) {
    window.clearTimeout(previous);
  }
  const ttl = durationMs ?? (tone === 'error' || tone === 'warn' ? 3_200 : 2_200);
  const timer = window.setTimeout(() => {
    timers.delete(scope);
    if (entries.get(scope)?.id === id) {
      entries.delete(scope);
      emit();
    }
  }, ttl);
  timers.set(scope, timer);
  emit();
  return id;
}

export function clearFeedback(): void {
  for (const timer of timers.values()) {
    window.clearTimeout(timer);
  }
  timers.clear();
  if (entries.size > 0) {
    entries.clear();
    emit();
  }
}
