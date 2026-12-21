import { afterEach, describe, expect, it, vi } from 'vitest';

const STORAGE_VERSION_KEY = 'vanling.storage-version';
const STORAGE_VERSION = '2';
const LEGACY_PLAYLIST_DB = 'vanling-iot-playlist';

afterEach(() => {
  vi.resetModules();
  vi.unstubAllGlobals();
  localStorage.clear();
});

async function loadStorage() {
  vi.resetModules();
  return import('../src/storage');
}

describe('startup storage reset', () => {
  it('clears vanling.* keys, writes the version marker and deletes the old playlist database on mismatch', async () => {
    const deleteDatabase = vi.fn();
    vi.stubGlobal('indexedDB', { deleteDatabase });
    localStorage.setItem('vanling.devices', JSON.stringify([{ id: 'addr:http://192.168.1.20' }]));
    localStorage.setItem('vanling.paused.192.168.1.20', '1');
    localStorage.setItem('vanling.device-grid', '{}');
    localStorage.setItem('vanling.storage-version', '1');
    localStorage.setItem('vanling.theme', 'dark');
    localStorage.setItem('unrelated.key', 'keep');

    const storage = await loadStorage();

    expect(storage.resetStaleStorage()).toBe(false);
    expect(localStorage.getItem(STORAGE_VERSION_KEY)).toBe(STORAGE_VERSION);
    for (const key of [
      'vanling.devices',
      'vanling.paused.192.168.1.20',
      'vanling.device-grid',
      'vanling.theme',
    ]) {
      expect(localStorage.getItem(key)).toBeNull();
    }
    expect(localStorage.getItem('unrelated.key')).toBe('keep');
    expect(deleteDatabase).toHaveBeenCalledTimes(1);
    expect(deleteDatabase).toHaveBeenCalledWith(LEGACY_PLAYLIST_DB);
  });

  it('is a no-op when the stored schema version already matches', async () => {
    const deleteDatabase = vi.fn();
    vi.stubGlobal('indexedDB', { deleteDatabase });
    localStorage.setItem('vanling.storage-version', STORAGE_VERSION);
    localStorage.setItem('vanling.lang', 'zh');
    localStorage.setItem('vanling.devices', '[]');
    localStorage.setItem('unrelated.key', 'keep');

    const storage = await loadStorage();

    expect(storage.resetStaleStorage()).toBe(false);
    expect(localStorage.getItem('vanling.lang')).toBe('zh');
    expect(localStorage.getItem('vanling.devices')).toBe('[]');
    expect(localStorage.getItem('unrelated.key')).toBe('keep');
    expect(deleteDatabase).not.toHaveBeenCalled();
  });

  it('treats a missing marker as stale and tolerates a missing IndexedDB', async () => {
    vi.stubGlobal('indexedDB', undefined);
    localStorage.setItem('vanling.lang', 'zh');
    localStorage.setItem('vanling.devices', '[]');

    await loadStorage();

    expect(localStorage.getItem(STORAGE_VERSION_KEY)).toBe(STORAGE_VERSION);
    expect(localStorage.getItem('vanling.lang')).toBeNull();
    expect(localStorage.getItem('vanling.devices')).toBeNull();
  });
});
