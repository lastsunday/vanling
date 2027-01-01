import { describe, expect, it } from 'vitest';
import {
  archiveNameFor,
  buildArchive,
  planArchive,
  type ArchiveProgress,
} from '../src/fileArchive';
import type { FileEntry, FileListing } from '../src/fileProtocol';
import type { FileClient } from '../src/files';
import { readZipEntries, zipEntryBytes } from './zipEntries';

const vlrBytes = (() => {
  const payload = new Uint8Array([0, 2, 0xaa, 0xbb]);
  const bytes = new Uint8Array(28 + payload.length);
  bytes.set([0x56, 0x4c, 0x52, 0x31, 1, 2]);
  new DataView(bytes.buffer).setUint32(20, payload.length, true);
  bytes.set(payload, 28);
  return bytes;
})();

function entry(
  name: string,
  dir: boolean,
  size: number,
  path = name,
): FileEntry {
  return {
    name,
    path,
    dir,
    size,
    modified: '2026-01-02T03:04:05Z',
  };
}

function fakeClient(
  listings: Record<string, FileListing[]>,
  files: Record<string, Uint8Array>,
) {
  const listed: Array<{ path: string; cursor: number; limit: number }> = [];
  const downloaded: string[] = [];
  const client = {
    list: async (path: string, cursor = 0, limit = 50) => {
      listed.push({ path, cursor, limit });
      const pages = listings[path] ?? [];
      return (
        (cursor === 0 ? pages[0] : pages[cursor]) ?? {
          action: 'list',
          path,
          entries: [],
          total: 0,
        }
      );
    },
    download: async (
      path: string,
      onProgress?: (loaded: number, total: number) => void,
      signal?: AbortSignal,
    ) => {
      if (signal?.aborted) {
        throw new DOMException('Aborted', 'AbortError');
      }
      downloaded.push(path);
      const bytes = files[path] ?? new Uint8Array();
      onProgress?.(bytes.length, bytes.length);
      return { path, size: bytes.length, bytes };
    },
  };
  return {
    client: client as unknown as FileClient,
    listed,
    downloaded,
  };
}

function pagedListings(path: string, pages: FileEntry[][], total: number) {
  const out: FileListing[] = [];
  for (let index = 0; index < pages.length; index += 1) {
    out.push({
      action: 'list',
      path,
      entries: pages[index]!,
      total,
      ...(index + 1 < pages.length ? { next: index + 1 } : {}),
    });
  }
  return out;
}

describe('browser archive planning', () => {
  it('names single-folder archives after the folder', () => {
    expect(archiveNameFor([entry('recording-0.vlr', false, 1)])).toBe('files.zip');
    expect(
      archiveNameFor([entry('logs', true, 0)]),
    ).toBe('logs.zip');
  });

  it('counts only convertible recordings while planning', async () => {
    const folder = entry('logs', true, 0);
    const { client, downloaded } = fakeClient(
      {
        logs: [
          {
            action: 'list',
            path: 'logs',
            entries: [
              entry('note.txt', false, 4, 'logs/note.txt'),
              entry('one.VLR', false, vlrBytes.length, 'logs/one.VLR'),
              entry('nested', true, 0, 'logs/nested'),
            ],
            total: 3,
          },
        ],
        'logs/nested': [
          {
            action: 'list',
            path: 'logs/nested',
            entries: [entry('two.vlr', false, vlrBytes.length, 'logs/nested/two.vlr')],
            total: 1,
          },
        ],
      },
      {},
    );
    const plan = await planArchive(client, [folder], new AbortController().signal);
    expect(plan.convertibleCount).toBe(2);
    expect(plan.files).toHaveLength(3);
    expect(downloaded).toEqual([]);
  });

  it('plans a plain-text folder without convertible recordings', async () => {
    const folder = entry('notes', true, 0);
    const { client } = fakeClient(
      {
        notes: [
          {
            action: 'list',
            path: 'notes',
            entries: [entry('readme.txt', false, 4, 'notes/readme.txt')],
            total: 1,
          },
        ],
      },
      {},
    );
    const plan = await planArchive(client, [folder], new AbortController().signal);
    expect(plan.convertibleCount).toBe(0);
    expect(plan.files).toHaveLength(1);
  });

  it('walks paginated folders, keeps empty directories and preserves originals', async () => {
    const folder = entry('folder', true, 0);
    const listings = {
      folder: pagedListings(
        'folder',
        [
          [
            entry('sub', true, 0, 'folder/sub'),
            entry('empty', true, 0, 'folder/empty'),
          ],
          [
            entry('recording-0.vlr', false, vlrBytes.length, 'folder/recording-0.vlr'),
            entry('note.bin', false, 4, 'folder/note.bin'),
          ],
        ],
        4,
      ),
      'folder/sub': pagedListings(
        'folder/sub',
        [[entry('deep.bin', false, 3, 'folder/sub/deep.bin')]],
        1,
      ),
      'folder/empty': pagedListings('folder/empty', [[]], 0),
    };
    const files = {
      'folder/recording-0.vlr': vlrBytes,
      'folder/note.bin': new Uint8Array([1, 2, 3, 4]),
      'folder/sub/deep.bin': new Uint8Array([5, 6, 7]),
    };
    const { client, listed, downloaded } = fakeClient(listings, files);
    const progress: ArchiveProgress[] = [];
    const signal = new AbortController().signal;
    const result = await buildArchive(client, [folder], {
      convertRecordings: false,
      signal,
      onProgress: (update) => progress.push(update),
    });
    expect(result.name).toBe('folder.zip');
    expect(listed.some((call) => call.path === 'folder' && call.cursor === 0)).toBe(true);
    expect(listed.some((call) => call.path === 'folder' && call.cursor === 1)).toBe(true);
    expect([...downloaded].sort()).toEqual([
      'folder/note.bin',
      'folder/recording-0.vlr',
      'folder/sub/deep.bin',
    ]);
    expect(progress[0]?.phase).toBe('listing');
    expect(progress.at(-1)?.phase).toBe('packing');
    expect(progress.some((update) => update.phase === 'fetching')).toBe(true);

    const bytes = new Uint8Array(await result.blob.arrayBuffer());
    const parsed = readZipEntries(bytes);
    expect(parsed.entries.map((item) => item.name).sort()).toEqual([
      'folder/',
      'folder/empty/',
      'folder/note.bin',
      'folder/recording-0.vlr',
      'folder/sub/',
      'folder/sub/deep.bin',
    ]);
    const recording = parsed.entries.find(
      (item) => item.name === 'folder/recording-0.vlr',
    )!;
    expect(recording.method).toBe(0);
    expect(Array.from(await zipEntryBytes(recording))).toEqual(Array.from(vlrBytes));
    const empty = parsed.entries.find((item) => item.name === 'folder/empty/')!;
    expect(empty.method).toBe(0);
    expect(empty.compressedSize).toBe(0);
  });

  it('converts recordings to Opus inside the archive on request', async () => {
    const folder = entry('folder', true, 0);
    const listings = {
      folder: pagedListings(
        'folder',
        [[entry('recording-0.vlr', false, vlrBytes.length, 'folder/recording-0.vlr')]],
        1,
      ),
    };
    const { client } = fakeClient(listings, {
      'folder/recording-0.vlr': vlrBytes,
    });
    const progress: ArchiveProgress[] = [];
    const result = await buildArchive(client, [folder], {
      convertRecordings: true,
      signal: new AbortController().signal,
      onProgress: (update) => progress.push(update),
    });
    expect(progress.some((update) => update.phase === 'converting')).toBe(true);
    const parsed = readZipEntries(new Uint8Array(await result.blob.arrayBuffer()));
    expect(parsed.entries.map((item) => item.name)).toContain(
      'folder/recording-0.opus',
    );
    expect(parsed.entries.map((item) => item.name)).not.toContain(
      'folder/recording-0.vlr',
    );
    const converted = parsed.entries.find(
      (item) => item.name === 'folder/recording-0.opus',
    )!;
    const opus = await zipEntryBytes(converted);
    expect(new TextDecoder().decode(opus.subarray(0, 4))).toBe('OggS');
  });

  it('keeps an invalid recording available as an original but refuses a broken conversion', async () => {
    const target = entry('bad.vlr', false, 3);
    const listings = {};
    const bad = new Uint8Array([0, 9, 1]);
    const { client } = fakeClient(listings, { 'bad.vlr': bad });

    const original = await buildArchive(client, [target], {
      convertRecordings: false,
      signal: new AbortController().signal,
      onProgress: () => undefined,
    });
    const parsed = readZipEntries(new Uint8Array(await original.blob.arrayBuffer()));
    expect(parsed.entries[0]?.name).toBe('bad.vlr');
    expect(Array.from(await zipEntryBytes(parsed.entries[0]!))).toEqual(Array.from(bad));

    await expect(
      buildArchive(client, [target], {
        convertRecordings: true,
        signal: new AbortController().signal,
        onProgress: () => undefined,
      }),
    ).rejects.toThrow('cannot convert bad.vlr: not a VLR1 recording');
  });

  it('stops planning when the download is cancelled', async () => {
    const folder = entry('folder', true, 0);
    const { client } = fakeClient({}, {});
    const controller = new AbortController();
    controller.abort();
    await expect(
      buildArchive(client, [folder], {
        convertRecordings: false,
        signal: controller.signal,
        onProgress: () => undefined,
      }),
    ).rejects.toMatchObject({ name: 'AbortError' });
  });
});
