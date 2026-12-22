import { useEffect, useSyncExternalStore } from 'react';
import { sessionForId } from './hub';

export const REFRESH_INTERVAL_OPTIONS = [0, 5_000, 15_000, 30_000, 60_000, 300_000] as const;
const STORAGE_KEY = 'vanling.refreshInterval';
const listeners = new Set<() => void>();

function readStored(): number {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    const value = raw === null ? 0 : Number(raw);
    return (REFRESH_INTERVAL_OPTIONS as readonly number[]).includes(value) ? value : 0;
  } catch {
    return 0;
  }
}

let current = readStored();

export function refreshInterval(): number {
  return current;
}

export function setRefreshInterval(next: number): void {
  const value = (REFRESH_INTERVAL_OPTIONS as readonly number[]).includes(next) ? next : 0;
  if (value === current) {
    return;
  }
  current = value;
  try {
    if (value === 0) {
      localStorage.removeItem(STORAGE_KEY);
    } else {
      localStorage.setItem(STORAGE_KEY, String(value));
    }
  } catch {
    // Private mode keeps the chosen interval for this tab only.
  }
  for (const listener of listeners) {
    listener();
  }
}

export function subscribeRefreshInterval(listener: () => void): () => void {
  listeners.add(listener);
  const onStorage = (event: StorageEvent) => {
    if (event.key === STORAGE_KEY) {
      current = readStored();
      listener();
    }
  };
  window.addEventListener('storage', onStorage);
  return () => {
    listeners.delete(listener);
    window.removeEventListener('storage', onStorage);
  };
}

export function useRefreshInterval(): number {
  return useSyncExternalStore(subscribeRefreshInterval, refreshInterval, refreshInterval);
}

/** Re-reads the stored interval after tests or another tab reset localStorage. */
export function reloadRefreshInterval(): void {
  current = readStored();
  for (const listener of listeners) {
    listener();
  }
}

export function refreshSessions(ids: readonly string[]): void {
  for (const id of ids) {
    const session = sessionForId(id);
    if (session?.getSnapshot().status === 'open') {
      session.refresh();
    }
  }
}

/** Periodic full-state refresh for the visible online devices; shared by detail and list views. */
export function useAutoRefresh(ids: readonly string[], active = true): void {
  const interval = useRefreshInterval();
  const key = ids.join('\n');
  useEffect(() => {
    if (!active || interval <= 0) {
      return;
    }
    const timer = window.setInterval(() => {
      refreshSessions(key ? key.split('\n') : []);
    }, interval);
    return () => window.clearInterval(timer);
  }, [active, interval, key]);
}
