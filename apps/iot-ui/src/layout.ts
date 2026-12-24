import { useCallback, useEffect, useRef, useState } from 'react';
import { migrateSectionId, type SectionId } from './sections';

export type ColumnMode = 'auto' | '1' | '2' | '3' | '4';
export type DeviceViewMode = 'cards' | 'list';
export type DeviceListColumn =
  | 'health'
  | 'network'
  | 'server'
  | 'resources'
  | 'tasks'
  | 'activity'
  | 'capabilities'
  | 'motion';

export interface DeviceViewPrefs {
  columns: ColumnMode;
  view: DeviceViewMode;
  listColumns: DeviceListColumn[];
}

const STORAGE_KEY = 'vanling.device-view';
const CHANNEL_NAME = 'vanling.device-view';
const COLUMN_MODES: readonly ColumnMode[] = ['auto', '1', '2', '3', '4'];
const VIEW_MODES: readonly DeviceViewMode[] = ['cards', 'list'];
const LIST_COLUMNS: readonly DeviceListColumn[] = [
  'health',
  'network',
  'server',
  'resources',
  'tasks',
  'activity',
  'capabilities',
  'motion',
];

let activeChannel: BroadcastChannel | null = null;

function isColumnMode(value: unknown): value is ColumnMode {
  return typeof value === 'string' && (COLUMN_MODES as readonly string[]).includes(value);
}

function isViewMode(value: unknown): value is DeviceViewMode {
  return typeof value === 'string' && (VIEW_MODES as readonly string[]).includes(value);
}

function isListColumn(value: unknown): value is DeviceListColumn {
  return typeof value === 'string' && (LIST_COLUMNS as readonly string[]).includes(value);
}

function defaultPrefs(): DeviceViewPrefs {
  return { columns: 'auto', view: 'cards', listColumns: [] };
}

function normalizeListColumns(value: unknown): DeviceListColumn[] {
  if (!Array.isArray(value)) {
    return [];
  }
  const selected = new Set(value.filter(isListColumn));
  return LIST_COLUMNS.filter((column) => selected.has(column));
}

function normalize(value: unknown): DeviceViewPrefs {
  if (!value || typeof value !== 'object') {
    return defaultPrefs();
  }
  const raw = value as { columns?: unknown; view?: unknown; listColumns?: unknown };
  return {
    columns: isColumnMode(raw.columns) ? raw.columns : 'auto',
    view: isViewMode(raw.view) ? raw.view : 'cards',
    listColumns: normalizeListColumns(raw.listColumns),
  };
}

function parse(raw: string | null): DeviceViewPrefs {
  if (!raw) {
    return defaultPrefs();
  }
  try {
    return normalize(JSON.parse(raw));
  } catch {
    return defaultPrefs();
  }
}

export function loadDeviceViewPrefs(): DeviceViewPrefs {
  try {
    return parse(localStorage.getItem(STORAGE_KEY));
  } catch {
    return defaultPrefs();
  }
}

function persist(prefs: DeviceViewPrefs): void {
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

export function useDeviceViewPrefs(): {
  prefs: DeviceViewPrefs;
  setColumns: (columns: ColumnMode) => void;
  setView: (view: DeviceViewMode) => void;
  setListColumns: (columns: readonly DeviceListColumn[]) => void;
} {
  const [prefs, setPrefs] = useState<DeviceViewPrefs>(loadDeviceViewPrefs);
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

  const change = useCallback((next: DeviceViewPrefs) => {
    latest.current = next;
    setPrefs(next);
    persist(next);
  }, []);

  const setColumns = useCallback(
    (columns: ColumnMode) => change({ ...latest.current, columns }),
    [change],
  );

  const setView = useCallback(
    (view: DeviceViewMode) => change({ ...latest.current, view }),
    [change],
  );

  const setListColumns = useCallback(
    (listColumns: readonly DeviceListColumn[]) =>
      change({ ...latest.current, listColumns: normalizeListColumns(listColumns) }),
    [change],
  );

  return { prefs, setColumns, setView, setListColumns };
}


const SIDEBAR_STORAGE_KEY = 'vanling.sidebar-collapsed';

export function loadSidebarCollapsed(): boolean {
  try {
    return localStorage.getItem(SIDEBAR_STORAGE_KEY) === 'true';
  } catch {
    return false;
  }
}

/** Desktop sidebar collapse preference persisted across reloads and tabs. */
export function useSidebarCollapsed(): { collapsed: boolean; toggle: () => void } {
  const [collapsed, setCollapsed] = useState<boolean>(loadSidebarCollapsed);
  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key === SIDEBAR_STORAGE_KEY) {
        setCollapsed(event.newValue === 'true');
      }
    };
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, []);
  const toggle = useCallback(() => {
    setCollapsed((current) => {
      const next = !current;
      try {
        localStorage.setItem(SIDEBAR_STORAGE_KEY, String(next));
      } catch {
        // Storage may be unavailable; the sidebar still collapses for this page.
      }
      return next;
    });
  }, []);
  return { collapsed, toggle };
}

export interface CardSectionPrefs {
  pinned: SectionId[];
  collapsed: SectionId[];
  hidden: boolean;
}

const SECTION_STORAGE_KEY = 'vanling.card-sections';

/** New cards start with the health summary pinned; explicit empty prefs still win. */
function defaultSectionPrefs(): CardSectionPrefs {
  return { pinned: ['basic-info'], collapsed: [], hidden: false };
}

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
    return defaultSectionPrefs();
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
    for (const [deviceId, prefs] of Object.entries(parsed as Record<string, unknown>)) {
      store[deviceId] = normalizeSectionPrefs(prefs);
    }
    return store;
  } catch {
    return {};
  }
}

export function loadCardSectionPrefs(deviceId: string): CardSectionPrefs {
  return readSectionStore()[deviceId] ?? defaultSectionPrefs();
}

/** Per-device pinned section prefs persisted in localStorage. */
export function useCardSectionPrefs(deviceId: string): {
  prefs: CardSectionPrefs;
  update: (mutator: (current: CardSectionPrefs) => CardSectionPrefs) => void;
} {
  const [prefs, setPrefs] = useState<CardSectionPrefs>(() => loadCardSectionPrefs(deviceId));
  useEffect(() => {
    setPrefs(loadCardSectionPrefs(deviceId));
  }, [deviceId]);
  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key === SECTION_STORAGE_KEY) {
        setPrefs(loadCardSectionPrefs(deviceId));
      }
    };
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, [deviceId]);
  const update = useCallback(
    (mutator: (current: CardSectionPrefs) => CardSectionPrefs) => {
      setPrefs((current) => {
        const next = mutator(current);
        saveCardSectionPrefs(deviceId, next);
        return next;
      });
    },
    [deviceId],
  );
  return { prefs, update };
}

export function saveCardSectionPrefs(deviceId: string, prefs: CardSectionPrefs): void {
  try {
    const store = readSectionStore();
    store[deviceId] = {
      pinned: [...new Set(prefs.pinned)],
      collapsed: [...new Set(prefs.collapsed)],
      hidden: prefs.hidden,
    };
    localStorage.setItem(SECTION_STORAGE_KEY, JSON.stringify(store));
  } catch {
    // Storage may be unavailable; section state still applies to this page.
  }
}

export type AudioSourceId = 'file' | 'mic' | 'tone';

const AUDIO_SOURCE_IDS: readonly AudioSourceId[] = ['file', 'mic', 'tone'];
const DEFAULT_AUDIO_SOURCES: readonly AudioSourceId[] = ['file'];
const AUDIO_SOURCES_STORAGE_KEY = 'vanling.media-sources';
const AUDIO_SOURCE_COLLAPSED_STORAGE_KEY = 'vanling.media-source-collapsed';

function normalizeAudioSourceIds(value: unknown): AudioSourceId[] {
  if (!Array.isArray(value)) {
    return [];
  }
  const result: AudioSourceId[] = [];
  for (const item of value) {
    if (
      typeof item === 'string' &&
      (AUDIO_SOURCE_IDS as readonly string[]).includes(item)
    ) {
      const id = item as AudioSourceId;
      if (!result.includes(id)) {
        result.push(id);
      }
    }
  }
  return result;
}

function normalizeAudioSources(value: unknown): AudioSourceId[] {
  if (!Array.isArray(value)) {
    return [...DEFAULT_AUDIO_SOURCES];
  }
  const result = normalizeAudioSourceIds(value);
  if (result.length === 0 && value.length > 0) {
    return [...DEFAULT_AUDIO_SOURCES];
  }
  return result;
}

function readAudioSourceStore(): Record<string, AudioSourceId[]> {
  try {
    const parsed = JSON.parse(
      localStorage.getItem(AUDIO_SOURCES_STORAGE_KEY) ?? '{}',
    ) as unknown;
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      return {};
    }
    const store: Record<string, AudioSourceId[]> = {};
    for (const [deviceId, sources] of Object.entries(parsed as Record<string, unknown>)) {
      store[deviceId] = normalizeAudioSources(sources);
    }
    return store;
  } catch {
    return {};
  }
}

export function loadAudioSourcePrefs(deviceId: string): AudioSourceId[] {
  const saved = readAudioSourceStore()[deviceId];
  return saved ? [...saved] : [...DEFAULT_AUDIO_SOURCES];
}

export function saveAudioSourcePrefs(deviceId: string, sources: readonly AudioSourceId[]): void {
  try {
    const store = readAudioSourceStore();
    store[deviceId] = normalizeAudioSources(sources);
    localStorage.setItem(AUDIO_SOURCES_STORAGE_KEY, JSON.stringify(store));
  } catch {
    // Storage may be unavailable; the source list still applies to this page.
  }
}

/** Per-device audio source cards shown inside the playback section. */
export function useAudioSourcePrefs(deviceId: string): {
  sources: AudioSourceId[];
  update: (mutator: (current: AudioSourceId[]) => AudioSourceId[]) => void;
} {
  const [sources, setSources] = useState<AudioSourceId[]>(() => loadAudioSourcePrefs(deviceId));
  useEffect(() => {
    setSources(loadAudioSourcePrefs(deviceId));
  }, [deviceId]);
  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key === AUDIO_SOURCES_STORAGE_KEY) {
        setSources(loadAudioSourcePrefs(deviceId));
      }
    };
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, [deviceId]);
  const update = useCallback(
    (mutator: (current: AudioSourceId[]) => AudioSourceId[]) => {
      setSources((current) => {
        const next = normalizeAudioSources(mutator(current));
        saveAudioSourcePrefs(deviceId, next);
        return next;
      });
    },
    [deviceId],
  );
  return { sources, update };
}

function readAudioSourceCollapsedStore(): Record<string, AudioSourceId[]> {
  try {
    const parsed = JSON.parse(
      localStorage.getItem(AUDIO_SOURCE_COLLAPSED_STORAGE_KEY) ?? '{}',
    ) as unknown;
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      return {};
    }
    const store: Record<string, AudioSourceId[]> = {};
    for (const [deviceId, collapsed] of Object.entries(parsed as Record<string, unknown>)) {
      store[deviceId] = normalizeAudioSourceIds(collapsed);
    }
    return store;
  } catch {
    return {};
  }
}

export function loadAudioSourceCollapsed(deviceId: string): AudioSourceId[] {
  return readAudioSourceCollapsedStore()[deviceId] ?? [];
}

export function saveAudioSourceCollapsed(
  deviceId: string,
  collapsed: readonly AudioSourceId[],
): void {
  try {
    const store = readAudioSourceCollapsedStore();
    store[deviceId] = normalizeAudioSourceIds(collapsed);
    localStorage.setItem(AUDIO_SOURCE_COLLAPSED_STORAGE_KEY, JSON.stringify(store));
  } catch {
    // Storage may be unavailable; collapse state still applies to this page.
  }
}

/** Per-device collapsed state for audio source cards, independent from their order. */
export function useAudioSourceCollapsed(deviceId: string): {
  collapsed: AudioSourceId[];
  toggle: (id: AudioSourceId) => void;
  prune: (sources: readonly AudioSourceId[]) => void;
} {
  const [collapsed, setCollapsed] = useState<AudioSourceId[]>(() =>
    loadAudioSourceCollapsed(deviceId),
  );
  useEffect(() => {
    setCollapsed(loadAudioSourceCollapsed(deviceId));
  }, [deviceId]);
  useEffect(() => {
    const onStorage = (event: StorageEvent) => {
      if (event.key === AUDIO_SOURCE_COLLAPSED_STORAGE_KEY) {
        setCollapsed(loadAudioSourceCollapsed(deviceId));
      }
    };
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, [deviceId]);
  const toggle = useCallback(
    (id: AudioSourceId) => {
      setCollapsed((current) => {
        const next = current.includes(id)
          ? current.filter((item) => item !== id)
          : [...current, id];
        saveAudioSourceCollapsed(deviceId, next);
        return next;
      });
    },
    [deviceId],
  );
  const prune = useCallback(
    (sources: readonly AudioSourceId[]) => {
      setCollapsed((current) => {
        const next = current.filter((id) => sources.includes(id));
        if (next.length === current.length) {
          return current;
        }
        saveAudioSourceCollapsed(deviceId, next);
        return next;
      });
    },
    [deviceId],
  );
  return { collapsed, toggle, prune };
}
