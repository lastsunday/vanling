import { useCallback, useEffect, useRef, useState } from 'react';

export type CardSize = 'half' | 'wide' | 'full' | 'compact';
export type ColumnMode = 'auto' | '1' | '2' | '3' | '4';

export interface GridPrefs {
  columns: ColumnMode;
  sizes: Record<string, CardSize>;
}

const STORAGE_KEY = 'vanling.device-grid';
const CHANNEL_NAME = 'vanling.device-grid';
const COLUMN_MODES: readonly ColumnMode[] = ['auto', '1', '2', '3', '4'];
const CARD_SIZES: readonly CardSize[] = ['half', 'wide', 'full', 'compact'];

let activeChannel: BroadcastChannel | null = null;

function isColumnMode(value: unknown): value is ColumnMode {
  return typeof value === 'string' && (COLUMN_MODES as readonly string[]).includes(value);
}

function isCardSize(value: unknown): value is CardSize {
  return typeof value === 'string' && (CARD_SIZES as readonly string[]).includes(value);
}

function normalize(value: unknown): GridPrefs {
  const fallback: GridPrefs = { columns: 'auto', sizes: {} };
  if (!value || typeof value !== 'object') {
    return fallback;
  }
  const raw = value as { columns?: unknown; sizes?: unknown };
  const columns = isColumnMode(raw.columns) ? raw.columns : 'auto';
  const sizes: Record<string, CardSize> = {};
  if (raw.sizes && typeof raw.sizes === 'object') {
    for (const [address, size] of Object.entries(raw.sizes as Record<string, unknown>)) {
      if (isCardSize(size)) {
        sizes[address] = size;
      }
    }
  }
  return { columns, sizes };
}

function parse(raw: string | null): GridPrefs {
  if (!raw) {
    return { columns: 'auto', sizes: {} };
  }
  try {
    return normalize(JSON.parse(raw));
  } catch {
    return { columns: 'auto', sizes: {} };
  }
}

export function loadGridPrefs(): GridPrefs {
  try {
    return parse(localStorage.getItem(STORAGE_KEY));
  } catch {
    return { columns: 'auto', sizes: {} };
  }
}

function persist(prefs: GridPrefs): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(prefs));
  } catch {
    // Storage may be unavailable; the layout still applies to this page.
  }
  try {
    activeChannel?.postMessage(prefs);
  } catch {
    // A closing channel rejects posts; the storage event still carries the change.
  }
}

export function useGridPrefs(): {
  prefs: GridPrefs;
  setColumns: (columns: ColumnMode) => void;
  setSize: (address: string, size: CardSize) => void;
} {
  const [prefs, setPrefs] = useState<GridPrefs>(loadGridPrefs);
  const latest = useRef(prefs);
  latest.current = prefs;

  useEffect(() => {
    let channel: BroadcastChannel | null = null;
    if (typeof BroadcastChannel !== 'undefined') {
      try {
        channel = new BroadcastChannel(CHANNEL_NAME);
        channel.onmessage = (event: MessageEvent) => setPrefs(normalize(event.data));
        activeChannel = channel;
      } catch {
        channel = null;
      }
    }
    const onStorage = (event: StorageEvent) => {
      if (event.key === STORAGE_KEY) {
        setPrefs(parse(event.newValue));
      }
    };
    window.addEventListener('storage', onStorage);
    return () => {
      window.removeEventListener('storage', onStorage);
      if (channel) {
        if (activeChannel === channel) {
          activeChannel = null;
        }
        channel.close();
      }
    };
  }, []);

  const change = useCallback((next: GridPrefs) => {
    latest.current = next;
    setPrefs(next);
    persist(next);
  }, []);

  const setColumns = useCallback(
    (columns: ColumnMode) => change({ ...latest.current, columns }),
    [change],
  );

  const setSize = useCallback(
    (address: string, size: CardSize) =>
      change({ ...latest.current, sizes: { ...latest.current.sizes, [address]: size } }),
    [change],
  );

  return { prefs, setColumns, setSize };
}
