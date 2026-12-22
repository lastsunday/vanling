import type { ToastTone } from './toastTypes';

export interface InlineFeedback {
  id: number;
  message: string;
  tone: ToastTone;
  params?: Record<string, string | number>;
}

export interface StopFeedback {
  id: number;
  message: string;
  tone: ToastTone;
}

const entries = new Map<string, InlineFeedback>();
const timers = new Map<string, number>();
const listeners = new Set<() => void>();
const stopEntries = new Map<string, StopFeedback>();
const stopTimers = new Map<string, number>();
const stopListeners = new Set<() => void>();
let nextId = 1;
let nextStopId = 1;

function emit(): void {
  for (const listener of listeners) {
    listener();
  }
}

function emitStop(): void {
  for (const listener of stopListeners) {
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

export function subscribeStopFeedback(listener: () => void): () => void {
  stopListeners.add(listener);
  return () => {
    stopListeners.delete(listener);
  };
}

export function getStopFeedback(scope: string): StopFeedback | null {
  return stopEntries.get(scope) ?? null;
}

/** Shows a short border-color flash on a stop-tasks button instead of a checkmark. */
export function flashStopFeedback(
  scope: string,
  message: string,
  tone: ToastTone = 'info',
  durationMs = 1_600,
): number {
  const id = nextStopId;
  nextStopId += 1;
  stopEntries.set(scope, { id, message, tone });
  const previous = stopTimers.get(scope);
  if (previous !== undefined) {
    window.clearTimeout(previous);
  }
  const timer = window.setTimeout(() => {
    stopTimers.delete(scope);
    if (stopEntries.get(scope)?.id === id) {
      stopEntries.delete(scope);
      emitStop();
    }
  }, durationMs);
  stopTimers.set(scope, timer);
  emitStop();
  return id;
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
  for (const timer of stopTimers.values()) {
    window.clearTimeout(timer);
  }
  stopTimers.clear();
  const hadInline = entries.size > 0;
  const hadStop = stopEntries.size > 0;
  entries.clear();
  stopEntries.clear();
  if (hadInline) {
    emit();
  }
  if (hadStop) {
    emitStop();
  }
}
