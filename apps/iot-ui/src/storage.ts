/**
 * Discards console data from earlier storage layouts on first boot of this build.
 * No migration: device lists and prefs are keyed by the new MAC-derived device id.
 */

export const STORAGE_VERSION_KEY = 'vanling.storage-version';
export const STORAGE_VERSION = '2';
const LEGACY_PLAYLIST_DB = 'vanling-iot-playlist';

export function resetStaleStorage(): boolean {
  if (typeof localStorage === 'undefined') {
    return false;
  }
  try {
    if (localStorage.getItem(STORAGE_VERSION_KEY) === STORAGE_VERSION) {
      return false;
    }
  } catch {
    return false;
  }
  try {
    const stale: string[] = [];
    for (let index = 0; index < localStorage.length; index += 1) {
      const key = localStorage.key(index);
      if (key?.startsWith('vanling.')) {
        stale.push(key);
      }
    }
    for (const key of stale) {
      localStorage.removeItem(key);
    }
    localStorage.setItem(STORAGE_VERSION_KEY, STORAGE_VERSION);
  } catch {
    // Storage may be unavailable; the console still runs with in-memory state.
  }
  try {
    if (typeof indexedDB !== 'undefined') {
      indexedDB.deleteDatabase(LEGACY_PLAYLIST_DB);
    }
  } catch {
    // A blocked delete leaves the unused old database behind; the new DB has another name.
  }
  return true;
}

resetStaleStorage();
