import { useSyncExternalStore } from 'react';
import { normalizeAddress } from './endpoint';

/** One device the browser knows how to reach: all state lives on the device, this is the entry. */
export interface DeviceEntry {
  /** Canonical origin; also the stable list key. */
  address: string;
  key: string;
  label?: string;
  addedAt: number;
}

const STORAGE_KEY = 'vanling.devices';
export const LEGACY_KEY_STORAGE = 'vanling.device-key';
export const KEY_PATTERN = /^[A-Z2-7]{8}$/;

export function getLegacyKey(): string | null {
  try {
    return localStorage.getItem(LEGACY_KEY_STORAGE);
  } catch {
    return null;
  }
}

function parseStored(raw: string | null): DeviceEntry[] {
  if (!raw) {
    return [];
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) {
    return [];
  }
  const seen = new Set<string>();
  const entries: DeviceEntry[] = [];
  for (const item of parsed) {
    if (!item || typeof item !== 'object') {
      continue;
    }
    const row = item as Record<string, unknown>;
    if (typeof row.address !== 'string') {
      continue;
    }
    let address: string;
    try {
      address = normalizeAddress(row.address);
    } catch {
      continue;
    }
    if (seen.has(address)) {
      continue;
    }
    seen.add(address);
    const key = typeof row.key === 'string' ? row.key.trim().toUpperCase() : '';
    const entry: DeviceEntry = {
      address,
      key,
      addedAt: typeof row.addedAt === 'number' ? row.addedAt : Date.now(),
    };
    if (typeof row.label === 'string' && row.label.trim()) {
      entry.label = row.label.trim();
    }
    entries.push(entry);
  }
  return entries;
}

export function normalizeKey(input: string): string {
  return input.trim().toUpperCase();
}

export function validKey(key: string): boolean {
  return KEY_PATTERN.test(key);
}

class DeviceStore {
  private entries: DeviceEntry[] = [];
  private loaded = false;
  private readonly listeners = new Set<() => void>();

  private ensure() {
    if (this.loaded) {
      return;
    }
    this.loaded = true;
    this.entries = parseStored(localStorage.getItem(STORAGE_KEY));
  }

  private commit(next: DeviceEntry[]) {
    this.entries = next;
    localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
    for (const listener of this.listeners) {
      listener();
    }
  }

  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): DeviceEntry[] => {
    this.ensure();
    return this.entries;
  };

  get(address: string): DeviceEntry | undefined {
    this.ensure();
    let normalized: string;
    try {
      normalized = normalizeAddress(address);
    } catch {
      return undefined;
    }
    return this.entries.find((entry) => entry.address === normalized);
  }

  add(address: string, key: string, label?: string): DeviceEntry {
    this.ensure();
    const normalized = normalizeAddress(address);
    const upper = normalizeKey(key);
    if (!validKey(upper)) {
      throw new Error('the key is eight characters from A-Z and 2-7');
    }
    const existing = this.entries.find((entry) => entry.address === normalized);
    const cleanLabel = label?.trim() || undefined;
    if (existing) {
      const updated: DeviceEntry = {
        ...existing,
        key: upper,
      };
      if (cleanLabel) {
        updated.label = cleanLabel;
      } else {
        delete updated.label;
      }
      this.commit(this.entries.map((entry) => (entry.address === normalized ? updated : entry)));
      return updated;
    }
    const entry: DeviceEntry = {
      address: normalized,
      key: upper,
      addedAt: Date.now(),
      ...(cleanLabel ? { label: cleanLabel } : {}),
    };
    this.commit([...this.entries, entry]);
    return entry;
  }

  update(address: string, patch: { key?: string; label?: string }): void {
    this.ensure();
    let normalized: string;
    try {
      normalized = normalizeAddress(address);
    } catch {
      return;
    }
    let nextKey: string | undefined;
    if (patch.key !== undefined) {
      nextKey = normalizeKey(patch.key);
      if (!validKey(nextKey)) {
        throw new Error('the key is eight characters from A-Z and 2-7');
      }
    }
    this.commit(
      this.entries.map((entry) => {
        if (entry.address !== normalized) {
          return entry;
        }
        const updated: DeviceEntry = {
          address: entry.address,
          key: nextKey ?? entry.key,
          addedAt: entry.addedAt,
        };
        const label = patch.label === undefined ? entry.label : patch.label.trim() || undefined;
        if (label) {
          updated.label = label;
        }
        return updated;
      }),
    );
  }

  move(address: string, delta: number): void {
    this.ensure();
    let normalized: string;
    try {
      normalized = normalizeAddress(address);
    } catch {
      return;
    }
    const index = this.entries.findIndex((entry) => entry.address === normalized);
    const target = index + Math.trunc(delta);
    if (index < 0 || target < 0 || target >= this.entries.length || target === index) {
      return;
    }
    const next = [...this.entries];
    [next[index], next[target]] = [next[target]!, next[index]!];
    this.commit(next);
  }

  /** Moves one entry into another's slot and persists the resulting order. */
  place(address: string, targetAddress: string): void {
    this.ensure();
    let source: string;
    let target: string;
    try {
      source = normalizeAddress(address);
      target = normalizeAddress(targetAddress);
    } catch {
      return;
    }
    if (source === target) {
      return;
    }
    const from = this.entries.findIndex((entry) => entry.address === source);
    const to = this.entries.findIndex((entry) => entry.address === target);
    if (from < 0 || to < 0) {
      return;
    }
    const next = [...this.entries];
    const [moved] = next.splice(from, 1);
    if (!moved) {
      return;
    }
    next.splice(to, 0, moved);
    this.commit(next);
  }

  remove(address: string): void {
    this.ensure();
    let normalized: string;
    try {
      normalized = normalizeAddress(address);
    } catch {
      return;
    }
    this.commit(this.entries.filter((entry) => entry.address !== normalized));
  }

  /** Reloads after another tab writes the list; storage events do not fire in the writer tab. */
  reload(): void {
    this.entries = parseStored(localStorage.getItem(STORAGE_KEY));
    for (const listener of this.listeners) {
      listener();
    }
  }
}

export const deviceStore = new DeviceStore();

if (typeof window !== 'undefined') {
  window.addEventListener('storage', (event) => {
    if (event.key === STORAGE_KEY) {
      deviceStore.reload();
    }
  });
}

export function useDevices(): DeviceEntry[] {
  return useSyncExternalStore(deviceStore.subscribe, deviceStore.getSnapshot, deviceStore.getSnapshot);
}
