/**
 * Small store/deflate ZIP writer for downloads assembled in the browser. Entries use plain
 * local headers (sizes are known before writing), UTF-8 names and no ZIP64.
 */

import { crc32 } from './crc32';

export { crc32 } from './crc32';

const LOCAL_HEADER = 30;
const CENTRAL_HEADER = 46;
const END_RECORD = 22;
const UTF8_FLAG = 0x0800;
export const ZIP_MAX_ENTRIES = 0xfffe;
export const ZIP_MAX_BYTES = 0xffffffff;
const MAX_ENTRIES = ZIP_MAX_ENTRIES;
const MAX_BYTES = ZIP_MAX_BYTES;

const COMPRESSIBLE_EXTENSIONS = new Set([
  'txt',
  'log',
  'csv',
  'json',
  'md',
  'ini',
  'cfg',
  'yaml',
  'yml',
  'xml',
  'html',
  'htm',
  'js',
  'mjs',
  'css',
  'ts',
  'tsx',
  'css',
]);

export class ZipLimitError extends Error {
  constructor(readonly code: 'too_many_entries' | 'too_large') {
    super(code);
    this.name = 'ZipLimitError';
  }
}

interface CentralRecord {
  name: Uint8Array;
  method: number;
  time: number;
  date: number;
  crc: number;
  compressed: number;
  uncompressed: number;
  offset: number;
  directory: boolean;
}

export interface ZipFileOptions {
  modified?: string;
  compress?: boolean;
  signal?: AbortSignal;
}

function abortError(): Error {
  return new DOMException('Aborted', 'AbortError');
}

function checkAbort(signal: AbortSignal | undefined): void {
  if (signal?.aborted) {
    throw abortError();
  }
}

function encodeName(name: string, directory = false): Uint8Array {
  const stored = directory ? `${name}/` : name;
  if (
    !name ||
    name.startsWith('/') ||
    name.includes('\\') ||
    name.split('/').some((part) => part === '' || part === '.' || part === '..')
  ) {
    throw new Error(`invalid archive path: ${stored}`);
  }
  return new TextEncoder().encode(stored);
}

function uint16(view: DataView, at: number, value: number): void {
  view.setUint16(at, value, true);
}

function uint32(view: DataView, at: number, value: number): void {
  view.setUint32(at, value >>> 0, true);
}

function dosDateTime(modified?: string): { time: number; date: number } {
  const parsed = modified ? new Date(modified) : new Date();
  const date = Number.isNaN(parsed.getTime()) ? new Date() : parsed;
  const year = Math.min(2107, Math.max(1980, date.getUTCFullYear()));
  return {
    date: ((year - 1980) << 9) | ((date.getUTCMonth() + 1) << 5) | date.getUTCDate(),
    time: (date.getUTCHours() << 11) | (date.getUTCMinutes() << 5) | (date.getUTCSeconds() >> 1),
  };
}

export function shouldCompressZipEntry(name: string): boolean {
  const dot = name.lastIndexOf('.');
  if (dot < 0) {
    return false;
  }
  return COMPRESSIBLE_EXTENSIONS.has(name.slice(dot + 1).toLowerCase());
}

async function deflateRaw(
  bytes: Uint8Array,
  signal?: AbortSignal,
): Promise<{ chunks: Uint8Array[]; size: number }> {
  checkAbort(signal);
  const stream = new CompressionStream('deflate-raw' as CompressionFormat);
  const writer = stream.writable.getWriter();
  const reader = stream.readable.getReader();
  const pending = (async () => {
    await writer.write(bytes as unknown as BufferSource);
    await writer.close();
  })();
  pending.catch(() => undefined);
  const chunks: Uint8Array[] = [];
  let size = 0;
  try {
    for (;;) {
      checkAbort(signal);
      const { done, value } = await reader.read();
      if (done) {
        break;
      }
      if (value && value.length > 0) {
        chunks.push(value);
        size += value.length;
      }
    }
    await pending;
  } catch (error) {
    await writer.abort().catch(() => undefined);
    await reader.cancel().catch(() => undefined);
    await pending.catch(() => undefined);
    throw error;
  }
  return { chunks, size };
}

export class ZipWriter {
  private readonly parts: Uint8Array[] = [];
  private readonly records: CentralRecord[] = [];
  private offset = 0;

  get entryCount(): number {
    return this.records.length;
  }

  addDirectory(name: string, modified?: string): void {
    const normalized = name.endsWith('/') ? name.slice(0, -1) : name;
    const encoded = encodeName(normalized, true);
    this.ensureCapacity(encoded.length, LOCAL_HEADER);
    const stamp = dosDateTime(modified);
    const local = new Uint8Array(LOCAL_HEADER + encoded.length);
    const view = new DataView(local.buffer);
    uint32(view, 0, 0x04034b50);
    uint16(view, 4, 20);
    uint16(view, 6, UTF8_FLAG);
    uint16(view, 8, 0);
    uint16(view, 10, stamp.time);
    uint16(view, 12, stamp.date);
    uint16(view, 26, encoded.length);
    local.set(encoded, LOCAL_HEADER);
    this.push(local);
    this.records.push({
      name: encoded,
      method: 0,
      time: stamp.time,
      date: stamp.date,
      crc: 0,
      compressed: 0,
      uncompressed: 0,
      offset: this.offset - local.length,
      directory: true,
    });
  }

  async addFile(
    name: string,
    bytes: Uint8Array,
    options: ZipFileOptions = {},
  ): Promise<void> {
    checkAbort(options.signal);
    const encoded = encodeName(name);
    if (bytes.length > MAX_BYTES) {
      throw new ZipLimitError('too_large');
    }
    const chosen = options.compress ?? shouldCompressZipEntry(name);
    let method = 0;
    let parts: Uint8Array[] = [bytes];
    let compressedSize = bytes.length;
    if (chosen && typeof CompressionStream !== 'undefined' && bytes.length > 0) {
      try {
        const compressed = await deflateRaw(bytes, options.signal);
        method = 8;
        parts = compressed.chunks;
        compressedSize = compressed.size;
        if (compressedSize >= bytes.length) {
          method = 0;
          parts = [bytes];
          compressedSize = bytes.length;
        }
      } catch (error) {
        if (options.signal?.aborted) {
          throw error;
        }
        method = 0;
        parts = [bytes];
        compressedSize = bytes.length;
      }
    }
    this.ensureCapacity(encoded.length + compressedSize, LOCAL_HEADER);
    const crc = crc32(bytes);
    const stamp = dosDateTime(options.modified);
    const local = new Uint8Array(LOCAL_HEADER + encoded.length);
    const view = new DataView(local.buffer);
    uint32(view, 0, 0x04034b50);
    uint16(view, 4, 20);
    uint16(view, 6, UTF8_FLAG);
    uint16(view, 8, method);
    uint16(view, 10, stamp.time);
    uint16(view, 12, stamp.date);
    uint32(view, 14, crc);
    uint32(view, 18, compressedSize);
    uint32(view, 22, bytes.length);
    uint16(view, 26, encoded.length);
    local.set(encoded, LOCAL_HEADER);
    const started = this.offset;
    this.push(local);
    for (const part of parts) {
      checkAbort(options.signal);
      this.push(part);
    }
    this.records.push({
      name: encoded,
      method,
      time: stamp.time,
      date: stamp.date,
      crc,
      compressed: compressedSize,
      uncompressed: bytes.length,
      offset: started,
      directory: false,
    });
  }

  finish(): Blob {
    if (this.records.length > MAX_ENTRIES) {
      throw new ZipLimitError('too_many_entries');
    }
    const centralOffset = this.offset;
    for (const record of this.records) {
      const header = new Uint8Array(CENTRAL_HEADER + record.name.length);
      const view = new DataView(header.buffer);
      uint32(view, 0, 0x02014b50);
      uint16(view, 4, 20);
      uint16(view, 6, 20);
      uint16(view, 8, UTF8_FLAG);
      uint16(view, 10, record.method);
      uint16(view, 12, record.time);
      uint16(view, 14, record.date);
      uint32(view, 16, record.crc);
      uint32(view, 20, record.compressed);
      uint32(view, 24, record.uncompressed);
      uint16(view, 28, record.name.length);
      uint16(view, 30, 0);
      uint16(view, 32, 0);
      uint16(view, 34, 0);
      uint16(view, 36, 0);
      uint32(view, 38, record.directory ? 0x10 : 0);
      uint32(view, 42, record.offset);
      header.set(record.name, CENTRAL_HEADER);
      if (this.offset + header.length > MAX_BYTES) {
        throw new ZipLimitError('too_large');
      }
      this.push(header);
    }
    const centralSize = this.offset - centralOffset;
    const end = new Uint8Array(END_RECORD);
    const view = new DataView(end.buffer);
    uint32(view, 0, 0x06054b50);
    uint16(view, 8, this.records.length);
    uint16(view, 10, this.records.length);
    uint32(view, 12, centralSize);
    uint32(view, 16, centralOffset);
    if (this.offset + end.length > MAX_BYTES) {
      throw new ZipLimitError('too_large');
    }
    this.push(end);
    return new Blob(this.parts as unknown as BlobPart[], {
      type: 'application/zip',
    });
  }

  private ensureCapacity(nameLength: number, headerSize: number): void {
    if (this.records.length >= MAX_ENTRIES) {
      throw new ZipLimitError('too_many_entries');
    }
    if (this.offset + headerSize + nameLength > MAX_BYTES) {
      throw new ZipLimitError('too_large');
    }
  }

  private push(part: Uint8Array): void {
    this.parts.push(part);
    this.offset += part.length;
  }
}
