import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { closeAllSessions, hasSession, sessionForId, syncSessions } from '../src/hub';
import { mediaControllerFor, mediaControllers } from '../src/mediaController';
import { PlaylistRepository } from '../src/playlistStore';
import { makeEntry } from './fixtures';
import { MemoryPlaylistStorage, makeFile } from './playlistFixtures';

class SilentSocket {
  readyState = 0;
  binaryType = '';
  onopen: (() => void) | null = null;
  onmessage: ((event: { data: string }) => void) | null = null;
  onclose: ((event: { code: number }) => void) | null = null;
  onerror: (() => void) | null = null;

  send() {}

  close() {
    this.readyState = 3;
  }
}

beforeEach(() => {
  localStorage.clear();
  vi.stubGlobal('BroadcastChannel', undefined);
  vi.stubGlobal('WebSocket', SilentSocket);
});

afterEach(() => {
  closeAllSessions();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('device list synchronization with sessions', () => {
  it('keeps the playlist when an endpoint is removed and clears it when the device record is removed', async () => {
    const entry = makeEntry({
      addresses: ['http://192.168.1.20', 'http://192.168.1.21'],
    });
    const storage = new MemoryPlaylistStorage();
    const repository = new PlaylistRepository(storage);

    syncSessions([entry]);
    const session = sessionForId(entry.id);
    expect(session).toBeDefined();
    const controller = mediaControllerFor(session!, { persistence: repository });
    await vi.waitFor(() =>
      expect(controller.getSnapshot().playlistReady).toBe(true),
    );
    controller.addFiles([makeFile('keep.mp3', 'keep')]);
    await vi.waitFor(() =>
      expect(storage.playlists.get(entry.id)?.tracks).toHaveLength(1),
    );

    syncSessions([{ ...entry, addresses: ['http://192.168.1.21'] }]);
    expect(hasSession(entry.id)).toBe(true);
    expect(mediaControllers()).toContain(controller);
    await Promise.resolve();
    expect(storage.playlists.get(entry.id)?.tracks).toHaveLength(1);
    expect(storage.payloads.size).toBe(1);

    syncSessions([]);
    expect(hasSession(entry.id)).toBe(false);
    expect(mediaControllers()).toHaveLength(0);
    await vi.waitFor(() =>
      expect(storage.playlists.has(entry.id)).toBe(false),
    );
    expect(storage.payloads.size).toBe(0);
  });
});
