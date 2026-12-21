import { useSyncExternalStore } from 'react';
import { normalizeAddress } from './endpoint';
import { deviceIdFromMac, isDeviceId, normalizeMac, verifyDeviceIdentity } from './identity';

/** One device identity with the endpoints known to reach it; persisted per browser. */
export interface DeviceEntry {
  /** `sha256(canonical MAC)` as 64 lowercase hex characters; the stable list key. */
  id: string;
  mac: string;
  addresses: string[];
  key: string;
  label?: string;
  addedAt: number;
}

const STORAGE_KEY = 'vanling.devices';
export const KEY_PATTERN = /^[A-Z2-7]{8}$/;

export function normalizeKey(input: string): string {
  return input.trim().toUpperCase();
}

export function validKey(key: string): boolean {
  return KEY_PATTERN.test(key);
}

/** Canonicalizes an endpoint list, dropping invalid or duplicate origins. */
export function normalizeAddresses(input: readonly string[]): string[] {
  const result: string[] = [];
  for (const item of input) {
    try {
      const address = normalizeAddress(item);
      if (!result.includes(address)) {
        result.push(address);
      }
    } catch {
      // Ignore malformed endpoints; a stored entry needs at least one valid one.
    }
  }
  return result;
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
    if (
      typeof row.id !== 'string' ||
      typeof row.mac !== 'string' ||
      !isDeviceId(row.id)
    ) {
      continue;
    }
    let mac: string;
    try {
      mac = normalizeMac(row.mac);
    } catch {
      continue;
    }
    if (!verifyDeviceIdentity(mac, row.id) || seen.has(row.id)) {
      continue;
    }
    const rawAddresses = Array.isArray(row.addresses)
      ? row.addresses.filter((address): address is string => typeof address === 'string')
      : [];
    const addresses = normalizeAddresses(rawAddresses);
    if (addresses.length === 0) {
      continue;
    }
    const key = typeof row.key === 'string' ? normalizeKey(row.key) : '';
    if (!validKey(key)) {
      continue;
    }
    seen.add(row.id);
    const entry: DeviceEntry = {
      id: row.id,
      mac,
      addresses,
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

  private mutate(map: (entry: DeviceEntry) => DeviceEntry): DeviceEntry | undefined {
    let updated: DeviceEntry | undefined;
    const next = this.entries.map((entry) => {
      const candidate = map(entry);
      if (candidate !== entry) {
        updated = candidate;
      }
      return candidate;
    });
    if (updated) {
      this.commit(next);
    }
    return updated;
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

  get(id: string): DeviceEntry | undefined {
    this.ensure();
    return this.entries.find((entry) => entry.id === id);
  }

  /**
   * Saves a device whose MAC was verified by a probe. One record per MAC; another
   * verified endpoint for the same device joins its address list.
   */
  add(address: string, key: string, device: { mac: string }, label?: string): DeviceEntry {
    this.ensure();
    const normalized = normalizeAddress(address);
    const upper = normalizeKey(key);
    if (!validKey(upper)) {
      throw new Error('the key is eight characters from A-Z and 2-7');
    }
    const mac = normalizeMac(device.mac);
    const id = deviceIdFromMac(mac);
    const cleanLabel = label?.trim() || undefined;
    const existing = this.entries.find((entry) => entry.id === id);
    if (existing) {
      const addresses = [normalized, ...existing.addresses.filter((item) => item !== normalized)];
      const updated: DeviceEntry = {
        ...existing,
        mac,
        addresses,
        key: upper,
      };
      if (cleanLabel) {
        updated.label = cleanLabel;
      } else {
        delete updated.label;
      }
      const next = this.entries
        .map((entry) => {
          if (entry.id === id) {
            return updated;
          }
          return entry.addresses.includes(normalized)
            ? {
                ...entry,
                addresses: entry.addresses.filter((item) => item !== normalized),
              }
            : entry;
        })
        .filter((entry) => entry.id === id || entry.addresses.length > 0);
      this.commit(next);
      return updated;
    }
    const entry: DeviceEntry = {
      id,
      mac,
      addresses: [normalized],
      key: upper,
      addedAt: Date.now(),
      ...(cleanLabel ? { label: cleanLabel } : {}),
    };
    const next = this.entries
      .map((other) =>
        other.addresses.includes(normalized)
          ? { ...other, addresses: other.addresses.filter((item) => item !== normalized) }
          : other,
      )
      .filter((other) => other.addresses.length > 0);
    this.commit([...next, entry]);
    return entry;
  }

  update(id: string, patch: { key?: string; label?: string }): DeviceEntry | undefined {
    this.ensure();
    let nextKey: string | undefined;
    if (patch.key !== undefined) {
      nextKey = normalizeKey(patch.key);
      if (!validKey(nextKey)) {
        throw new Error('the key is eight characters from A-Z and 2-7');
      }
    }
    if (!this.entries.some((entry) => entry.id === id)) {
      return undefined;
    }
    return this.mutate((entry) => {
      if (entry.id !== id) {
        return entry;
      }
      const updated: DeviceEntry = {
        id: entry.id,
        mac: entry.mac,
        addresses: [...entry.addresses],
        key: nextKey ?? entry.key,
        addedAt: entry.addedAt,
      };
      const label = patch.label === undefined ? entry.label : patch.label.trim() || undefined;
      if (label) {
        updated.label = label;
      }
      return updated;
    });
  }

  /** Adds a verified endpoint to an existing device without creating another record. */
  addAddress(id: string, address: string): DeviceEntry | undefined {
    this.ensure();
    let normalized: string;
    try {
      normalized = normalizeAddress(address);
    } catch {
      return undefined;
    }
    if (!this.entries.some((entry) => entry.id === id)) {
      return undefined;
    }
    const next = this.entries
      .map((entry) =>
        entry.id === id
          ? {
              ...entry,
              addresses: entry.addresses.includes(normalized)
                ? entry.addresses
                : [normalized, ...entry.addresses],
            }
          : { ...entry, addresses: entry.addresses.filter((item) => item !== normalized) },
      )
      .filter((entry) => entry.addresses.length > 0);
    const updated = next.find((entry) => entry.id === id);
    if (updated) {
      this.commit(next);
    }
    return updated;
  }

  /** Removes one endpoint; the device record and its playlist stay while another endpoint exists. */
  removeAddress(id: string, address: string): boolean {
    this.ensure();
    let normalized: string;
    try {
      normalized = normalizeAddress(address);
    } catch {
      return false;
    }
    const existing = this.entries.find((entry) => entry.id === id);
    if (!existing || existing.addresses.length <= 1 || !existing.addresses.includes(normalized)) {
      return false;
    }
    this.commit(
      this.entries.map((entry) =>
        entry.id === id
          ? { ...entry, addresses: entry.addresses.filter((item) => item !== normalized) }
          : entry,
      ),
    );
    return true;
  }

  move(id: string, delta: number): void {
    this.ensure();
    const index = this.entries.findIndex((entry) => entry.id === id);
    const target = index + Math.trunc(delta);
    if (index < 0 || target < 0 || target >= this.entries.length || target === index) {
      return;
    }
    const next = [...this.entries];
    [next[index], next[target]] = [next[target]!, next[index]!];
    this.commit(next);
  }

  /** Moves one entry into another's slot and persists the resulting order. */
  place(id: string, targetId: string): void {
    this.ensure();
    if (id === targetId) {
      return;
    }
    const from = this.entries.findIndex((entry) => entry.id === id);
    const to = this.entries.findIndex((entry) => entry.id === targetId);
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

  remove(id: string): void {
    this.ensure();
    const next = this.entries.filter((entry) => entry.id !== id);
    if (next.length !== this.entries.length) {
      this.commit(next);
    }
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
