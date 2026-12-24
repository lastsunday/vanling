import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MediaSession } from '../src/media';
import {
  MediaController,
  disposeMediaController,
  disposeMediaControllers,
  forgetMediaPlaylist,
  mediaControllerFor,
} from '../src/mediaController';
import type { DeviceEntry } from '../src/devices';
import { clearFeedback, getFeedback } from '../src/feedback';
import {
  PlaylistRepository,
  type PlaylistPersistence,
} from '../src/playlistStore';
import type { DeviceSession, DeviceSnapshot } from '../src/session';
import { makeEntry, state } from './fixtures';
import {
  FakeFileHandle,
  MemoryPlaylistStorage,
  addInput,
  asFileHandle,
  makeFile,
  makeMeta,
} from './playlistFixtures';

const entry: DeviceEntry = makeEntry({
  addresses: ['http://192.168.1.30'],
  key: 'ABCD2345',
  addedAt: 1,
});

class FakeSession {
  private readonly listeners = new Set<() => void>();
  snapshot: DeviceSnapshot = {
    status: 'open',
    device: null,
    manifest: null,
    state,
    error: null,
    revision: 0,
    updatedAt: 1,
    localPermission: null,
    serverPauseUntil: null,
  };

  getEntry = () => entry;
  getSnapshot = () => this.snapshot;
  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };
  setFields = () => {};
  clearFields = () => {};
  sendMedia = () => true;
  sendAction = () => true;
  openVideo = () => {};
  closeVideo = () => {};
  flushSpeaker = () => true;
  sendBinary = () => true;
  sendVideo = () => true;
  onBinary = () => () => {};
  onVideoBinary = () => () => {};
}

function session(): DeviceSession {
  return new FakeSession() as unknown as DeviceSession;
}

const controllers: MediaController[] = [];

function createController(persistence: PlaylistPersistence): MediaController {
  const controller = new MediaController(session(), { persistence });
  controllers.push(controller);
  return controller;
}

function stubPlayback() {
  const start = vi
    .spyOn(MediaSession.prototype, 'startPlayback')
    .mockImplementation(() => {});
  const stop = vi
    .spyOn(MediaSession.prototype, 'stopFile')
    .mockImplementation(() => {});
  const waveform = vi
    .spyOn(MediaSession.prototype, 'fileWaveform')
    .mockResolvedValue([1]);
  const play = vi
    .spyOn(MediaSession.prototype, 'playFile')
    .mockResolvedValue();
  return { start, stop, waveform, play };
}

class GatedStorage extends MemoryPlaylistStorage {
  private gate: Promise<void> | null = null;
  private release: (() => void) | null = null;

  hold(): void {
    this.gate = new Promise((resolve) => {
      this.release = resolve;
    });
  }

  unhold(): void {
    this.release?.();
    this.release = null;
    this.gate = null;
  }

  override async readPlaylist(deviceId: string) {
    if (this.gate) {
      await this.gate;
    }
    return super.readPlaylist(deviceId);
  }
}

beforeEach(async () => {
  await import('../src/i18n');
  localStorage.clear();
});

afterEach(() => {
  for (const controller of controllers.splice(0)) {
    controller.dispose();
  }
  disposeMediaControllers();
  clearFeedback();
  vi.restoreAllMocks();
});

describe('persisted playlist controller integration', () => {
  it('restores playlist metadata without autoplay and skips unavailable tracks', async () => {
    const storage = new MemoryPlaylistStorage();
    const repository = new PlaylistRepository(storage);
    const granted = new FakeFileHandle(
      'granted',
      '01.mp3',
      makeFile('01.mp3', 'ok'),
    );
    const prompted = new FakeFileHandle(
      'prompted',
      '02.mp3',
      makeFile('02.mp3', 'prompt'),
      'prompt',
    );
    const missing = new FakeFileHandle(
      'missing',
      '03.mp3',
      new Error('gone'),
    );
    await repository.add(
      entry.id,
      0,
      makeMeta({ nextTrackId: 5, currentTrackId: 1, selectedTrackId: 2 }),
      [
        addInput(1, '01.mp3', makeFile('01.mp3', 'ok'), {
          handle: asFileHandle(granted),
        }),
        addInput(2, '02.mp3', makeFile('02.mp3', 'prompt'), {
          handle: asFileHandle(prompted),
        }),
        addInput(3, '03.mp3', makeFile('03.mp3', 'gone'), {
          handle: asFileHandle(missing),
        }),
        addInput(4, '04.mp3', 'blob song'),
      ],
    );
    const { start, play } = stubPlayback();
    const controller = createController(repository);
    expect(controller.getSnapshot().playlistReady).toBe(false);

    await vi.waitFor(() =>
      expect(controller.getSnapshot().playlistReady).toBe(true),
    );
    const snapshot = controller.getSnapshot();
    expect(snapshot.playlist.map((track) => track.path)).toEqual([
      '01.mp3',
      '02.mp3',
      '03.mp3',
      '04.mp3',
    ]);
    expect(snapshot.currentTrackId).toBe(1);
    expect(snapshot.selectedTrackId).toBe(2);
    expect(snapshot.playMode).toBe('order');
    expect(snapshot.playlistAvailability).toEqual({
      2: 'needs-permission',
      3: 'missing',
    });
    expect(snapshot.file?.name).toBe('01.mp3');
    expect(snapshot.fileName).toBe('01.mp3');
    expect(snapshot.filePlaying).toBe(false);
    expect(snapshot.filePreparing).toBe(false);
    expect(play).not.toHaveBeenCalled();
    expect(start).not.toHaveBeenCalled();
    expect(granted.queryCalls).toHaveLength(1);
    expect(prompted.queryCalls).toHaveLength(1);
    expect(prompted.requestCalls).toHaveLength(0);

    controller.stepTrack(1);
    expect(controller.getSnapshot().currentTrackId).toBe(4);
    expect(controller.getSnapshot().file?.name).toBe('04.mp3');
    expect(controller.getSnapshot().filePlaying).toBe(false);
    controller.stepTrack(-1);
    expect(controller.getSnapshot().currentTrackId).toBe(1);
    controller.playTrack(2);
    expect(controller.getSnapshot().currentTrackId).toBe(1);
    expect(play).not.toHaveBeenCalled();

    await vi.waitFor(() =>
      expect(storage.playlists.get(entry.id)?.tracks).toHaveLength(4),
    );
    controller.dispose();
    expect(storage.playlists.has(entry.id)).toBe(true);
  });

  it('authorizes a current handle track on demand without autoplay', async () => {
    const storage = new MemoryPlaylistStorage();
    const repository = new PlaylistRepository(storage);
    const rest = new FakeFileHandle(
      'rest',
      'rest.mp3',
      makeFile('rest.mp3', 'rest content'),
      'prompt',
    );
    const denied = new FakeFileHandle(
      'denied',
      'denied.mp3',
      makeFile('denied.mp3', 'denied content'),
      'denied',
      false,
    );
    await repository.add(
      entry.id,
      0,
      makeMeta({ nextTrackId: 4, currentTrackId: 1, selectedTrackId: 1 }),
      [
        addInput(1, 'rest.mp3', makeFile('rest.mp3', 'rest content'), {
          handle: asFileHandle(rest),
        }),
        addInput(2, 'denied.mp3', makeFile('denied.mp3', 'denied content'), {
          handle: asFileHandle(denied),
        }),
        addInput(3, 'blob.mp3', 'blob'),
      ],
    );
    const { start, play } = stubPlayback();
    const controller = createController(repository);
    await vi.waitFor(() =>
      expect(controller.getSnapshot().playlistReady).toBe(true),
    );
    expect(controller.getSnapshot().playlistAvailability).toEqual({
      1: 'needs-permission',
      2: 'needs-permission',
    });
    expect(controller.getSnapshot().file).toBeNull();
    expect(controller.getSnapshot().fileName).toBe('rest.mp3');
    expect(rest.requestCalls).toHaveLength(0);

    await expect(controller.authorizeTrack(1)).resolves.toBe(true);
    expect(rest.requestCalls).toEqual([{ mode: 'read' }]);
    expect(controller.getSnapshot().playlistAvailability).toEqual({
      2: 'needs-permission',
    });
    expect(controller.getSnapshot().file?.name).toBe('rest.mp3');
    expect(await controller.getSnapshot().file?.text()).toBe('rest content');
    expect(play).not.toHaveBeenCalled();
    expect(start).not.toHaveBeenCalled();

    await expect(controller.authorizeTrack(1)).resolves.toBe(true);
    expect(rest.requestCalls).toHaveLength(1);

    await expect(controller.authorizeTrack(2)).resolves.toBe(false);
    expect(denied.requestCalls).toHaveLength(1);
    expect(controller.getSnapshot().playlistAvailability[2]).toBe(
      'needs-permission',
    );
    expect(getFeedback(entry.id)).toMatchObject({
      message: 'media.permissionDenied',
      params: { name: 'denied.mp3' },
    });
    await expect(controller.authorizeTrack(999)).resolves.toBe(false);
  });

  it('persists add, meta changes, remove and clear while dispose leaves storage alone', async () => {
    const storage = new MemoryPlaylistStorage();
    const repository = new PlaylistRepository(storage);
    stubPlayback();
    const controller = createController(repository);
    await vi.waitFor(() =>
      expect(controller.getSnapshot().playlistReady).toBe(true),
    );

    expect(controller.addFiles([makeFile('one.mp3', 'one')])).toEqual({
      added: 1,
      ignored: 0,
    });
    expect(controller.getSnapshot().playlist.map((track) => track.name)).toEqual(
      ['one.mp3'],
    );
    await vi.waitFor(() =>
      expect(storage.playlists.get(entry.id)?.tracks).toHaveLength(1),
    );
    expect(storage.playlists.get(entry.id)).toMatchObject({
      revision: 1,
      currentTrackId: 1,
      selectedTrackId: 1,
      nextTrackId: 2,
      playMode: 'order',
    });
    expect(storage.contents.size).toBe(1);
    expect(storage.payloads.size).toBe(1);

    controller.setPlayMode('repeat-all');
    await vi.waitFor(() =>
      expect(storage.playlists.get(entry.id)?.playMode).toBe('repeat-all'),
    );
    expect(storage.playlists.get(entry.id)?.revision).toBe(2);

    controller.removeTrack(1);
    expect(controller.getSnapshot().playlist).toEqual([]);
    await vi.waitFor(() =>
      expect(storage.playlists.has(entry.id)).toBe(false),
    );
    expect(storage.contents.size).toBe(0);
    expect(storage.payloads.size).toBe(0);

    controller.addFiles([makeFile('two.mp3', 'two')]);
    await vi.waitFor(() =>
      expect(storage.playlists.get(entry.id)?.tracks).toHaveLength(1),
    );
    controller.clearFile();
    expect(controller.getSnapshot().playlist).toEqual([]);
    await vi.waitFor(() =>
      expect(storage.playlists.has(entry.id)).toBe(false),
    );
    expect(storage.contents.size).toBe(0);
    expect(storage.payloads.size).toBe(0);
  });

  it('keeps storage on pagehide and dispose, restores in a new controller, and forgets on device removal', async () => {
    const storage = new MemoryPlaylistStorage();
    const repository = new PlaylistRepository(storage);
    stubPlayback();
    const controller = mediaControllerFor(session(), {
      persistence: repository,
    });
    await vi.waitFor(() =>
      expect(controller.getSnapshot().playlistReady).toBe(true),
    );
    controller.addFiles([makeFile('keep.mp3', 'keep')]);
    await vi.waitFor(() =>
      expect(storage.playlists.get(entry.id)?.tracks).toHaveLength(1),
    );

    window.dispatchEvent(new Event('pagehide'));
    expect(storage.playlists.has(entry.id)).toBe(true);
    disposeMediaController(entry.id);
    await Promise.resolve();
    await Promise.resolve();
    expect(storage.playlists.has(entry.id)).toBe(true);
    expect(storage.contents.size).toBe(1);

    const reopened = mediaControllerFor(session(), {
      persistence: repository,
    });
    await vi.waitFor(() =>
      expect(reopened.getSnapshot().playlistReady).toBe(true),
    );
    expect(
      reopened.getSnapshot().playlist.map((track) => track.name),
    ).toEqual(['keep.mp3']);
    expect(reopened.getSnapshot().file?.name).toBe('keep.mp3');

    forgetMediaPlaylist(entry.id);
    await vi.waitFor(() =>
      expect(storage.playlists.has(entry.id)).toBe(false),
    );
    expect(storage.contents.size).toBe(0);
    expect(storage.payloads.size).toBe(0);
  });

  it('reloads the latest playlist when another tab wrote first', async () => {
    const storage = new MemoryPlaylistStorage();
    const repoA = new PlaylistRepository(storage);
    const repoB = new PlaylistRepository(storage);
    const { play } = stubPlayback();
    const controllerA = createController(repoA);
    const controllerB = createController(repoB);
    await vi.waitFor(() => {
      expect(controllerA.getSnapshot().playlistReady).toBe(true);
      expect(controllerB.getSnapshot().playlistReady).toBe(true);
    });

    controllerA.addFiles([makeFile('a.mp3', 'alpha')]);
    await vi.waitFor(() =>
      expect(storage.playlists.get(entry.id)?.tracks).toHaveLength(1),
    );
    expect(controllerB.getSnapshot().playlist).toEqual([]);
    expect(storage.playlists.get(entry.id)?.revision).toBe(1);

    controllerB.addFiles([makeFile('b.mp3', 'bravo')]);
    await vi.waitFor(() =>
      expect(controllerB.getSnapshot().playlist.map((track) => track.name)).toEqual(
        ['a.mp3'],
      ),
    );
    await vi.waitFor(() =>
      expect(getFeedback(entry.id)?.message).toBe(
        'media.playlistConflict',
      ),
    );
    expect(controllerB.getSnapshot().file?.name).toBe('a.mp3');
    expect(controllerB.getSnapshot().currentTrackId).toBe(1);
    expect(storage.playlists.get(entry.id)?.tracks).toHaveLength(1);
    expect(storage.playlists.get(entry.id)?.revision).toBe(1);
    expect(play).not.toHaveBeenCalled();
  });

  it('clears a saved playlist when clear is requested while restore is pending', async () => {
    const storage = new GatedStorage();
    const repository = new PlaylistRepository(storage);
    await repository.add(
      entry.id,
      0,
      makeMeta({ currentTrackId: 1, selectedTrackId: 1 }),
      [addInput(1, 'old.mp3', 'old')],
    );
    storage.hold();
    const controller = createController(repository);
    expect(controller.getSnapshot().playlistReady).toBe(false);
    controller.clearFile();
    expect(controller.getSnapshot().playlist).toEqual([]);
    storage.unhold();
    await vi.waitFor(() =>
      expect(controller.getSnapshot().playlistReady).toBe(true),
    );
    await vi.waitFor(() =>
      expect(storage.playlists.has(entry.id)).toBe(false),
    );
    expect(storage.contents.size).toBe(0);
    expect(controller.getSnapshot().playlist).toEqual([]);
    expect(controller.getSnapshot().playlistError).toBeNull();
  });
});
