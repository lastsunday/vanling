import { useCallback, useEffect, useRef, useState } from 'react';
import { migrateSectionId, type SectionId } from './sections';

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


export interface CardSectionPrefs {
  pinned: SectionId[];
  collapsed: SectionId[];
  hidden: boolean;
}

const SECTION_STORAGE_KEY = 'vanling.card-sections';

function normalizeSectionIds(input: unknown): SectionId[] {
  if (!Array.isArray(input)) {
    return [];
  }
  const result: SectionId[] = [];
  for (const item of input) {
    const id = migrateSectionId(item);
    if (id && !result.includes(id)) {
      result.push(id);
    }
  }
  return result;
}

function normalizeSectionPrefs(value: unknown): CardSectionPrefs {
  if (!value || typeof value !== 'object') {
    return { pinned: [], collapsed: [], hidden: false };
  }
  const raw = value as { pinned?: unknown; collapsed?: unknown; hidden?: unknown };
  return {
    pinned: normalizeSectionIds(raw.pinned),
    collapsed: normalizeSectionIds(raw.collapsed),
    hidden: raw.hidden === true,
  };
}

function readSectionStore(): Record<string, CardSectionPrefs> {
  try {
    const parsed = JSON.parse(localStorage.getItem(SECTION_STORAGE_KEY) ?? '{}') as unknown;
    if (!parsed || typeof parsed !== 'object') {
      return {};
    }
    const store: Record<string, CardSectionPrefs> = {};
    for (const [address, prefs] of Object.entries(parsed as Record<string, unknown>)) {
      store[address] = normalizeSectionPrefs(prefs);
    }
    return store;
  } catch {
    return {};
  }
}

export function loadCardSectionPrefs(address: string): CardSectionPrefs {
  return readSectionStore()[address] ?? { pinned: [], collapsed: [], hidden: false };
}

/** Per-device pinned section prefs persisted in localStorage. */
export function useCardSectionPrefs(address: string): {
  prefs: CardSectionPrefs;
  update: (mutator: (current: CardSectionPrefs) => CardSectionPrefs) => void;
} {
  const [prefs, setPrefs] = useState<CardSectionPrefs>(() => loadCardSectionPrefs(address));
  useEffect(() => {
    setPrefs(loadCardSectionPrefs(address));
  }, [address]);
  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key === SECTION_STORAGE_KEY) {
        setPrefs(loadCardSectionPrefs(address));
      }
    };
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, [address]);
  const update = useCallback(
    (mutator: (current: CardSectionPrefs) => CardSectionPrefs) => {
      setPrefs((current) => {
        const next = mutator(current);
        saveCardSectionPrefs(address, next);
        return next;
      });
    },
    [address],
  );
  return { prefs, update };
}

export function saveCardSectionPrefs(address: string, prefs: CardSectionPrefs): void {
  try {
    const store = readSectionStore();
    store[address] = {
      pinned: [...new Set(prefs.pinned)],
      collapsed: [...new Set(prefs.collapsed)],
      hidden: prefs.hidden,
    };
    localStorage.setItem(SECTION_STORAGE_KEY, JSON.stringify(store));
  } catch {
    // Storage may be unavailable; section state still applies to this page.
  }
}
