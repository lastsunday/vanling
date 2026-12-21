import { createHash } from 'node:crypto';
import { describe, expect, it } from 'vitest';
import {
  PlaylistConflictError,
  PlaylistRepository,
  sha256Blob,
} from '../src/playlistStore';
import {
  FakeDirectoryHandle,
  FakeFileHandle,
  MemoryPlaylistStorage,
  addInput,
  asDirectoryHandle,
  asFileHandle,
  makeFile,
  makeMeta,
} from './playlistFixtures';

const ADDRESS = 'http://192.168.1.20';
const OTHER = 'http://192.168.1.21';
const HASH_ABC =
  'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad';

function blobHash(content: string): string {
  return `sha256-${createHash('sha256').update(content).digest('hex')}`;
}

describe('playlistStore hashing and repository', () => {
  it('hashes blobs through incremental streams and arrayBuffer fallback', async () => {
    expect(await sha256Blob(new File(['abc'], 'abc.mp3'))).toBe(HASH_ABC);

    const content = '0123456789abcdef'.repeat(17);
    const chunks = [
      content.slice(0, 1),
      '',
      content.slice(1, 63),
      content.slice(63, 64),
      content.slice(64, 130),
      content.slice(130),
    ];
    let index = 0;
    const encoder = new TextEncoder();
    const streamed = {
      stream() {
        return {
          getReader() {
            return {
              async read() {
                if (index < chunks.length) {
                  return {
                    done: false,
                    value: encoder.encode(chunks[index++]!),
                  };
                }
                return { done: true, value: undefined };
              },
              releaseLock() {},
            };
          },
        };
      },
      async arrayBuffer() {
        throw new Error('stream should be preferred');
      },
    } as unknown as Blob;
    const expected = createHash('sha256').update(content).digest('hex');
    expect(await sha256Blob(streamed)).toBe(expected);
  });

  it('dedupes blobs by content across and within playlists and refcounts payloads', async () => {
    const storage = new MemoryPlaylistStorage();
    const repository = new PlaylistRepository(storage);

    const revision = await repository.add(
      ADDRESS,
      0,
      makeMeta({ currentTrackId: 1, selectedTrackId: 1 }),
      [
        addInput(1, 'same.mp3', 'alpha', { path: 'a/same.mp3' }),
        addInput(2, 'same.mp3', 'bravo', { path: 'b/same.mp3' }),
        addInput(3, 'copy.mp3', 'alpha', { path: 'c/copy.mp3' }),
      ],
    );
    expect(revision).toBe(1);
    expect(storage.contents.size).toBe(2);
    expect(storage.payloads.size).toBe(2);
    const alphaId = blobHash('alpha');
    const bravoId = blobHash('bravo');
    expect(storage.contents.get(alphaId)?.refs).toBe(2);
    expect(storage.contents.get(bravoId)?.refs).toBe(1);

    const loaded = await repository.load(ADDRESS);
    expect(loaded.revision).toBe(1);
    expect(loaded.currentTrackId).toBe(1);
    expect(loaded.selectedTrackId).toBe(1);
    expect(loaded.tracks.map((track) => track.path)).toEqual([
      'a/same.mp3',
      'b/same.mp3',
      'c/copy.mp3',
    ]);
    expect(loaded.tracks.every((track) => track.availability === 'ready')).toBe(
      true,
    );
    expect(await loaded.tracks[0]!.file!.text()).toBe('alpha');
    expect(await loaded.tracks[1]!.file!.text()).toBe('bravo');
    expect(await loaded.tracks[2]!.file!.text()).toBe('alpha');

    expect(
      await repository.add(OTHER, 0, makeMeta(), [
        addInput(10, 'renamed.mp3', 'alpha'),
      ]),
    ).toBe(1);
    expect(storage.contents.size).toBe(2);
    expect(storage.payloads.size).toBe(2);
    expect(storage.contents.get(alphaId)?.refs).toBe(3);

    expect(
      await repository.removeTrack(
        ADDRESS,
        1,
        1,
        makeMeta({ currentTrackId: 2, selectedTrackId: 2 }),
      ),
    ).toBe(2);
    expect(storage.contents.get(alphaId)?.refs).toBe(2);
    expect(
      await repository.removeTrack(
        ADDRESS,
        2,
        3,
        makeMeta({ currentTrackId: 2, selectedTrackId: 2 }),
      ),
    ).toBe(3);
    expect(storage.contents.get(alphaId)?.refs).toBe(1);

    expect(await repository.removeTrack(OTHER, 1, 10, makeMeta())).toBe(0);
    expect(storage.playlists.has(OTHER)).toBe(false);
    expect(storage.contents.has(alphaId)).toBe(false);
    expect(storage.payloads.has(alphaId)).toBe(false);
    expect(storage.contents.has(bravoId)).toBe(true);
    expect(storage.contents.get(bravoId)?.refs).toBe(1);

    expect(await repository.clear(ADDRESS, 3)).toBe(0);
    expect(storage.playlists.has(ADDRESS)).toBe(false);
    expect(storage.contents.size).toBe(0);
    expect(storage.payloads.size).toBe(0);
  });

  it('dedupes file handles by isSameEntry rather than name or size', async () => {
    const storage = new MemoryPlaylistStorage();
    const repository = new PlaylistRepository(storage);
    const file = makeFile('track.mp3', 'one');
    const original = new FakeFileHandle('file-1', 'track.mp3', file);
    const alias = new FakeFileHandle(
      'file-1',
      'track.mp3',
      makeFile('track.mp3', 'one'),
    );
    const other = new FakeFileHandle(
      'file-2',
      'track.mp3',
      makeFile('track.mp3', 'two'),
    );

    await repository.add(ADDRESS, 0, makeMeta(), [
      addInput(1, 'track.mp3', file, { handle: asFileHandle(original) }),
      addInput(2, 'track.mp3', makeFile('track.mp3', 'two'), {
        handle: asFileHandle(other),
      }),
    ]);
    expect(storage.contents.size).toBe(2);
    expect(storage.payloads.size).toBe(2);

    await repository.add(OTHER, 0, makeMeta(), [
      addInput(3, 'alias.mp3', makeFile('alias.mp3', 'one'), {
        handle: asFileHandle(alias),
      }),
    ]);
    expect(storage.contents.size).toBe(2);
    expect(storage.payloads.size).toBe(2);
    const shared = [...storage.contents.values()].filter(
      (content) => content.refs === 2,
    );
    expect(shared).toHaveLength(1);
    expect(shared[0]!.kind).toBe('handle');

    const loaded = await repository.load(ADDRESS);
    expect(loaded.tracks.map((track) => track.availability)).toEqual([
      'ready',
      'ready',
    ]);
    expect(loaded.tracks[0]!.file?.name).toBe('track.mp3');
  });

  it('dedupes directory roots, resolves nested paths and releases them with tracks', async () => {
    const storage = new MemoryPlaylistStorage();
    const repository = new PlaylistRepository(storage);
    const leaf1 = new FakeFileHandle(
      'leaf-1',
      '01.mp3',
      makeFile('01.mp3', 'one'),
    );
    const leaf2 = new FakeFileHandle(
      'leaf-2',
      '02.mp3',
      makeFile('02.mp3', 'two'),
    );
    const leaf3 = new FakeFileHandle(
      'leaf-3',
      '03.mp3',
      makeFile('03.mp3', 'three'),
    );
    const nested = new FakeDirectoryHandle('set', 'Set', {
      '01.mp3': leaf1,
      '02.mp3': leaf2,
      '03.mp3': leaf3,
    });
    const root = new FakeDirectoryHandle('root-1', 'Music', { Set: nested });
    const alias = new FakeDirectoryHandle('root-1', 'Music', { Set: nested });

    await repository.add(
      ADDRESS,
      0,
      makeMeta({ currentTrackId: 11, selectedTrackId: 11 }),
      [
        addInput(11, '01.mp3', makeFile('01.mp3', 'one'), {
          path: 'Music/Set/01.mp3',
          handle: asFileHandle(leaf1),
          root: {
            handle: asDirectoryHandle(root),
            relativePath: 'Set/01.mp3',
          },
        }),
        addInput(12, '02.mp3', makeFile('02.mp3', 'two'), {
          path: 'Music/Set/02.mp3',
          handle: asFileHandle(leaf2),
          root: {
            handle: asDirectoryHandle(root),
            relativePath: 'Set/02.mp3',
          },
        }),
      ],
    );
    expect(storage.roots.size).toBe(1);
    const rootRecord = [...storage.roots.values()][0]!;
    expect(rootRecord.refs).toBe(2);

    await repository.add(OTHER, 0, makeMeta({ currentTrackId: 21 }), [
      addInput(21, '03.mp3', makeFile('03.mp3', 'three'), {
        path: 'Music/Set/03.mp3',
        handle: asFileHandle(leaf3),
        root: {
          handle: asDirectoryHandle(alias),
          relativePath: 'Set/03.mp3',
        },
      }),
    ]);
    expect(storage.roots.size).toBe(1);
    expect([...storage.roots.values()][0]!.refs).toBe(3);
    expect(storage.contents.size).toBe(3);

    const loaded = await repository.load(ADDRESS);
    expect(loaded.tracks.map((track) => track.availability)).toEqual([
      'ready',
      'ready',
    ]);
    expect(await loaded.tracks[0]!.file!.text()).toBe('one');
    expect(await loaded.tracks[1]!.file!.text()).toBe('two');

    await repository.removeTrack(
      ADDRESS,
      1,
      11,
      makeMeta({ currentTrackId: 12, selectedTrackId: 12 }),
    );
    await repository.removeTrack(
      ADDRESS,
      2,
      12,
      makeMeta({ currentTrackId: null, selectedTrackId: null }),
    );
    expect([...storage.roots.values()][0]!.refs).toBe(1);
    await repository.removeTrack(OTHER, 1, 21, makeMeta());
    expect(storage.roots.size).toBe(0);
    expect(storage.contents.size).toBe(0);
    expect(storage.payloads.size).toBe(0);
  });

  it('restores permissions without prompting, marks missing files and authorizes on demand', async () => {
    const storage = new MemoryPlaylistStorage();
    const repository = new PlaylistRepository(storage);
    const grantedFile = makeFile('ok.mp3', 'ok');
    const promptFile = makeFile('prompt.mp3', 'prompt');
    const missingFile = makeFile('gone.mp3', 'gone');
    const granted = new FakeFileHandle('granted', 'ok.mp3', grantedFile);
    const prompted = new FakeFileHandle(
      'prompted',
      'prompt.mp3',
      promptFile,
      'prompt',
    );
    const missing = new FakeFileHandle('missing', 'gone.mp3', new Error('gone'));
    const denied = new FakeFileHandle(
      'denied',
      'denied.mp3',
      makeFile('denied.mp3', 'denied'),
      'denied',
      false,
    );
    const inside = new FakeFileHandle(
      'inside',
      'inside.mp3',
      makeFile('inside.mp3', 'inside'),
    );
    const root = new FakeDirectoryHandle(
      'root-prompt',
      'Folder',
      { 'inside.mp3': inside },
      'prompt',
    );

    await repository.add(
      ADDRESS,
      0,
      makeMeta({
        nextTrackId: 50,
        playMode: 'repeat-all',
        currentTrackId: 2,
        selectedTrackId: 6,
      }),
      [
        addInput(1, 'ok.mp3', grantedFile, {
          handle: asFileHandle(granted),
        }),
        addInput(2, 'prompt.mp3', promptFile, {
          handle: asFileHandle(prompted),
        }),
        addInput(3, 'gone.mp3', missingFile, {
          handle: asFileHandle(missing),
        }),
        addInput(4, 'denied.mp3', makeFile('denied.mp3', 'denied'), {
          handle: asFileHandle(denied),
        }),
        addInput(5, 'inside.mp3', makeFile('inside.mp3', 'inside'), {
          path: 'Folder/inside.mp3',
          handle: asFileHandle(inside),
          root: { handle: asDirectoryHandle(root), relativePath: 'inside.mp3' },
        }),
        addInput(6, 'blob.mp3', 'blob'),
      ],
    );

    const loaded = await repository.load(ADDRESS);
    expect(loaded).toMatchObject({
      revision: 1,
      nextTrackId: 50,
      playMode: 'repeat-all',
      currentTrackId: 2,
      selectedTrackId: 6,
    });
    expect(loaded.tracks.map((track) => track.availability)).toEqual([
      'ready',
      'needs-permission',
      'missing',
      'needs-permission',
      'needs-permission',
      'ready',
    ]);
    expect(loaded.tracks.map((track) => track.file !== null)).toEqual([
      true,
      false,
      false,
      false,
      false,
      true,
    ]);
    expect(await loaded.tracks[5]!.file!.text()).toBe('blob');
    expect(granted.queryCalls).toHaveLength(1);
    expect(prompted.queryCalls).toHaveLength(1);
    expect(missing.queryCalls).toHaveLength(1);
    expect(denied.queryCalls).toHaveLength(1);
    expect(root.queryCalls).toHaveLength(1);
    expect(prompted.queryCalls[0]).toEqual({ mode: 'read' });
    expect(prompted.requestCalls).toHaveLength(0);
    expect(denied.requestCalls).toHaveLength(0);
    expect(root.requestCalls).toHaveLength(0);

    const authorized = await repository.authorize(ADDRESS, 2);
    expect(authorized.availability).toBe('ready');
    expect(authorized.file?.name).toBe('prompt.mp3');
    expect(await authorized.file?.text()).toBe('prompt');
    expect(prompted.requestCalls).toEqual([{ mode: 'read' }]);

    const refused = await repository.authorize(ADDRESS, 4);
    expect(refused).toEqual({ availability: 'needs-permission', file: null });
    expect(denied.requestCalls).toHaveLength(1);

    const gone = await repository.authorize(ADDRESS, 3);
    expect(gone).toEqual({ availability: 'missing', file: null });

    const folder = await repository.authorize(ADDRESS, 5);
    expect(folder.availability).toBe('ready');
    expect(await folder.file?.text()).toBe('inside');
    expect(root.requestCalls).toEqual([{ mode: 'read' }]);

    const blob = await repository.authorize(ADDRESS, 6);
    expect(blob.availability).toBe('ready');
    expect(await blob.file?.text()).toBe('blob');
    expect((await repository.authorize(ADDRESS, 999)).availability).toBe(
      'missing',
    );
  });

  it('retries a forced clear if another tab writes before its commit', async () => {
    const storage = new MemoryPlaylistStorage();
    const repository = new PlaylistRepository(storage);
    await repository.add(ADDRESS, 0, makeMeta(), [
      addInput(1, 'a.mp3', 'a'),
    ]);
    const other = new PlaylistRepository(storage);
    const originalCommit = storage.commit.bind(storage);
    let injected = false;
    storage.commit = async (plan) => {
      if (!injected && plan.playlist === null) {
        injected = true;
        await other.add(ADDRESS, 1, makeMeta(), [
          addInput(2, 'b.mp3', 'b'),
        ]);
      }
      return originalCommit(plan);
    };
    expect(await repository.clear(ADDRESS, null)).toBe(0);
    expect(injected).toBe(true);
    expect(storage.playlists.size).toBe(0);
    expect(storage.contents.size).toBe(0);
    expect(storage.payloads.size).toBe(0);
  });

  it('rejects stale revisions atomically and allows forced device removal', async () => {
    const storage = new MemoryPlaylistStorage();
    const repository = new PlaylistRepository(storage);
    expect(await repository.updateMeta(ADDRESS, 0, makeMeta())).toBe(0);
    expect(storage.playlists.size).toBe(0);

    await repository.add(ADDRESS, 0, makeMeta({ nextTrackId: 10 }), [
      addInput(1, 'a.mp3', 'a'),
    ]);
    const same = makeMeta({
      nextTrackId: 10,
      playMode: 'shuffle',
      currentTrackId: 1,
      selectedTrackId: 1,
    });
    expect(await repository.updateMeta(ADDRESS, 1, same)).toBe(2);
    expect(await repository.updateMeta(ADDRESS, 2, same)).toBe(2);
    expect(storage.contents.size).toBe(1);
    expect(await repository.add(ADDRESS, 2, same, [])).toBe(2);

    const stale = new PlaylistRepository(storage);
    const staleMeta = makeMeta({ selectedTrackId: 2, nextTrackId: 11 });
    await expect(
      stale.add(ADDRESS, 1, staleMeta, [addInput(2, 'b.mp3', 'b')]),
    ).rejects.toBeInstanceOf(PlaylistConflictError);
    await expect(stale.updateMeta(ADDRESS, 1, staleMeta)).rejects.toBeInstanceOf(
      PlaylistConflictError,
    );
    await expect(
      stale.removeTrack(ADDRESS, 1, 1, staleMeta),
    ).rejects.toBeInstanceOf(PlaylistConflictError);
    await expect(stale.clear(ADDRESS, 1)).rejects.toBeInstanceOf(
      PlaylistConflictError,
    );

    const current = await stale.load(ADDRESS);
    expect(current.revision).toBe(2);
    expect(current.tracks.map((track) => track.id)).toEqual([1]);
    expect(current.playMode).toBe('shuffle');
    expect(storage.contents.size).toBe(1);
    expect(storage.payloads.size).toBe(1);

    expect(await stale.clear(ADDRESS, null)).toBe(0);
    expect(storage.playlists.has(ADDRESS)).toBe(false);
    expect(storage.contents.size).toBe(0);
    expect(storage.payloads.size).toBe(0);
    expect(await stale.load(ADDRESS)).toMatchObject({
      revision: 0,
      tracks: [],
      nextTrackId: 1,
      playMode: 'order',
      currentTrackId: null,
      selectedTrackId: null,
    });
  });
});
