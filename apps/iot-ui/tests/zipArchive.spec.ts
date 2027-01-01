import { describe, expect, it } from 'vitest';
import {
  ZIP_MAX_ENTRIES,
  ZipLimitError,
  ZipWriter,
  crc32,
  shouldCompressZipEntry,
} from '../src/zipArchive';
import { readZipEntries, zipEntryBytes } from './zipEntries';

describe('browser ZIP writer', () => {
  it('computes the standard CRC-32 vector and picks compressible extensions', () => {
    expect(crc32(new TextEncoder().encode('123456789'))).toBe(0xcbf43926);
    expect(shouldCompressZipEntry('logs/system-20260101.log')).toBe(true);
    expect(shouldCompressZipEntry('README.TXT')).toBe(true);
    expect(shouldCompressZipEntry('recordings/recording-0.vlr')).toBe(false);
    expect(shouldCompressZipEntry('recording-0.opus')).toBe(false);
    expect(shouldCompressZipEntry('no-extension')).toBe(false);
  });

  it('writes directories and stored or deflated files with a central directory', async () => {
    const writer = new ZipWriter();
    writer.addDirectory('empty/');
    const text = new TextEncoder().encode('hello zip\n'.repeat(80));
    await writer.addFile('nested/readme.txt', text, {
      modified: '2026-01-02T03:04:05Z',
    });
    const vlr = new Uint8Array([0x56, 0x4c, 0x52, 0x31, 1, 2, 0, 0]);
    await writer.addFile('录音/clip.vlr', vlr, {
      modified: '2026-01-02T03:04:05Z',
    });
    const blob = writer.finish();
    expect(blob.type).toBe('application/zip');
    const bytes = new Uint8Array(await blob.arrayBuffer());
    const parsed = readZipEntries(bytes);
    expect(parsed.entries.map((entry) => entry.name)).toEqual([
      'empty/',
      'nested/readme.txt',
      '录音/clip.vlr',
    ]);
    const [empty, readme, clip] = parsed.entries;
    expect(empty!.method).toBe(0);
    expect(empty!.compressedSize).toBe(0);
    expect(empty!.flags & 0x0800).toBe(0x0800);
    expect(clip!.method).toBe(0);
    expect(Array.from(await zipEntryBytes(clip!))).toEqual(Array.from(vlr));
    expect(Array.from(await zipEntryBytes(readme!))).toEqual(Array.from(text));
    if (typeof CompressionStream !== 'undefined') {
      expect(readme!.method).toBe(8);
      expect(readme!.compressedSize).toBeLessThan(text.length);
    }
    expect(parsed.view.getUint32(parsed.centralOffset, true)).toBe(0x02014b50);
    expect(parsed.view.getUint32(parsed.endOffset, true)).toBe(0x06054b50);
    expect(parsed.view.getUint16(parsed.endOffset + 10, true)).toBe(3);
  });

  it('rejects invalid names, aborted writes and ZIP32 overflow', async () => {
    const writer = new ZipWriter();
    expect(() => writer.addDirectory('../escape')).toThrow('invalid archive path');
    expect(() => writer.addDirectory('/absolute')).toThrow('invalid archive path');
    expect(() => writer.addDirectory('a//b')).toThrow('invalid archive path');
    await expect(writer.addFile('a\\b', new Uint8Array([1]))).rejects.toThrow(
      'invalid archive path',
    );
    const aborted = new AbortController();
    aborted.abort();
    await expect(
      writer.addFile('clip.bin', new Uint8Array([1]), { signal: aborted.signal }),
    ).rejects.toMatchObject({ name: 'AbortError' });

    const full = new ZipWriter();
    for (let index = 0; index < ZIP_MAX_ENTRIES; index += 1) {
      full.addDirectory(`d${index}`);
    }
    expect(() => full.addDirectory('overflow')).toThrow(ZipLimitError);
  });
});
