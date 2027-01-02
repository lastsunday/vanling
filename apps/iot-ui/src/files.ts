import {
  FILE_CHUNK_BYTES,
  FILE_FLAG_FIN,
  FILE_LIST_LIMIT,
  FILE_WINDOW_BYTES,
  LANE_FILES_IN,
  LANE_FILES_OUT,
  encodeFileFrame,
  parseFileFrame,
  type FileEntry,
  type FileListing,
  type FilesEvent,
  type FilesRequest,
} from './fileProtocol';
import type { DeviceSession } from './session';
import { crc32 } from './crc32';
import { parseRecordingPackets, recordingOgg } from './media';

/** Uploads keep this many unacknowledged bytes in flight; the device writes each frame once. */
export const UPLOAD_WINDOW_BYTES = FILE_WINDOW_BYTES;
const TRANSFER_TIMEOUT_MS = 30_000;
const PREVIEW_TEXT_BYTES = 256 * 1024;

export type FileProgress = (loaded: number, total: number) => void;

export interface DownloadResult {
  path: string;
  size: number;
  bytes: Uint8Array;
}

export interface UploadResult {
  path: string;
  size: number;
}

function abortError(): Error {
  const error = new Error('cancelled');
  error.name = 'AbortError';
  return error;
}

export function isAbortError(error: unknown): boolean {
  return error instanceof Error && error.name === 'AbortError';
}

function asNumber(record: Record<string, unknown>, key: string): number {
  const value = record[key];
  if (typeof value !== 'number' || !Number.isFinite(value) || value < 0) {
    throw new Error(`the device sent an invalid ${key}`);
  }
  return value;
}

function asString(record: Record<string, unknown>, key: string): string {
  const value = record[key];
  if (typeof value !== 'string') {
    throw new Error(`the device sent an invalid ${key}`);
  }
  return value;
}

function asEntry(value: unknown): FileEntry {
  if (!value || typeof value !== 'object') {
    throw new Error('the device sent an invalid file entry');
  }
  const record = value as Record<string, unknown>;
  const name = asString(record, 'name');
  const path = typeof record.path === 'string' ? record.path : name;
  return {
    name,
    path,
    dir: record.dir === true,
    size: asNumber(record, 'size'),
    ...(typeof record.modified === 'string' ? { modified: record.modified } : {}),
  };
}

function asListing(body: Record<string, unknown>, requestedPath: string): FileListing {
  if (body.action !== 'list' || !Array.isArray(body.entries)) {
    throw new Error('the device sent an invalid listing');
  }
  const spaceRecord =
    body.space && typeof body.space === 'object'
      ? (body.space as Record<string, unknown>)
      : null;
  return {
    action: 'list',
    path: typeof body.path === 'string' ? body.path : requestedPath,
    entries: body.entries.map(asEntry),
    total: asNumber(body, 'total'),
    ...(typeof body.next === 'number' ? { next: body.next } : {}),
    ...(spaceRecord
      ? {
          space: {
            total: asNumber(spaceRecord, 'total'),
            free:
              typeof spaceRecord.free === 'number'
                ? spaceRecord.free
                : null,
          },
        }
      : {}),
  };
}

interface PendingDownload {
  path: string;
  size: number;
  chunks: Map<number, Uint8Array>;
  nextOffset: number;
  acked: number;
  received: number;
  resolve: (result: DownloadResult) => void;
  reject: (error: Error) => void;
  onProgress?: FileProgress;
  timer: number;
  signal?: AbortSignal;
  onAbort?: () => void;
}

interface PendingUpload {
  transfer: number;
  path: string;
  name: string;
  total: number;
  chunk: number;
  blob: Blob;
  nextOffset: number;
  acked: number;
  finSent: boolean;
  pumping: boolean;
  settled: boolean;
  resolve: (result: UploadResult) => void;
  reject: (error: Error) => void;
  onProgress?: FileProgress;
  timer: number;
  signal?: AbortSignal;
  onAbort?: () => void;
}

/** File verbs and windowed binary transfers on one device session. */
export class FileClient {
  private readonly downloads = new Map<number, PendingDownload>();
  private readonly uploads = new Map<number, PendingUpload>();
  private readonly pendingStarts = new Set<(error: Error) => void>();
  private readonly unsubscribeEvents: () => void;
  private readonly unsubscribeBinary: () => void;
  private disposed = false;

  constructor(private readonly session: DeviceSession) {
    this.unsubscribeEvents = session.onFilesEvent((event) =>
      this.onEvent(event),
    );
    this.unsubscribeBinary = session.onBinary((payload) =>
      this.onBinary(payload),
    );
  }

  private request(body: FilesRequest): Promise<Record<string, unknown>> {
    if (this.disposed) {
      return Promise.reject(new Error('file client closed'));
    }
    return this.session.requestFiles(body as unknown as Record<string, unknown>);
  }

  async list(path: string, cursor = 0, limit = FILE_LIST_LIMIT): Promise<FileListing> {
    const body = await this.request({ action: 'list', path, cursor, limit });
    return asListing(body, path);
  }

  async stat(path: string): Promise<FileEntry> {
    const body = await this.request({ action: 'stat', path });
    if (body.action !== 'stat' || !('entry' in body)) {
      throw new Error('the device sent an invalid stat');
    }
    return asEntry(body.entry);
  }

  async mkdir(path: string): Promise<void> {
    const body = await this.request({ action: 'mkdir', path });
    if (body.action !== 'mkdir') {
      throw new Error('the device sent an invalid mkdir reply');
    }
  }

  async rename(from: string, to: string): Promise<void> {
    const body = await this.request({ action: 'rename', from, to });
    if (body.action !== 'rename') {
      throw new Error('the device sent an invalid rename reply');
    }
  }

  async remove(path: string): Promise<void> {
    const body = await this.request({ action: 'delete', path });
    if (body.action !== 'delete') {
      throw new Error('the device sent an invalid delete reply');
    }
  }

  async openText(path: string): Promise<void> {
    const body = await this.request({ action: 'openText', path });
    if (body.action !== 'openText') {
      throw new Error('the device sent an invalid openText reply');
    }
  }

  async playMedia(path: string): Promise<void> {
    const body = await this.request({ action: 'playMedia', path });
    if (body.action !== 'playMedia') {
      throw new Error('the device sent an invalid playMedia reply');
    }
  }

  async stopMedia(): Promise<void> {
    const body = await this.request({ action: 'stopMedia' });
    if (body.action !== 'stopMedia') {
      throw new Error('the device sent an invalid stopMedia reply');
    }
  }

  async pauseMedia(): Promise<void> {
    const body = await this.request({ action: 'pauseMedia' });
    if (body.action !== 'pauseMedia') {
      throw new Error('the device sent an invalid pauseMedia reply');
    }
  }

  async resumeMedia(): Promise<void> {
    const body = await this.request({ action: 'resumeMedia' });
    if (body.action !== 'resumeMedia') {
      throw new Error('the device sent an invalid resumeMedia reply');
    }
  }

  async cancel(transfer: number): Promise<void> {
    try {
      // Cancellation stays available after dispose so the device can drop its staged file.
      await this.session.requestFiles({ action: 'cancel', transfer });
    } catch {
      // The transfer may already be gone; cancellation is best-effort.
    }
  }

  private acknowledge(transfer: number, offset: number): void {
    void this.request({ action: 'ack', transfer, offset }).catch(() => undefined);
  }

  private armDownloadTimeout(transfer: number, state: PendingDownload): void {
    window.clearTimeout(state.timer);
    state.timer = window.setTimeout(
      () => state.reject(new Error('download timed out')),
      TRANSFER_TIMEOUT_MS,
    );
  }

  download(
    path: string,
    onProgress?: FileProgress,
    signal?: AbortSignal,
  ): Promise<DownloadResult> {
    if (this.disposed) {
      return Promise.reject(new Error('file client closed'));
    }
    if (signal?.aborted) {
      return Promise.reject(abortError());
    }
    return new Promise((resolve, reject) => {
      let transfer = 0;
      let settled = false;
      let timer = 0;
      const cleanupPending = () => {
        if (timer) {
          window.clearTimeout(timer);
        }
        signal?.removeEventListener('abort', onAbort);
      };
      const fail = (error: Error) => {
        if (settled) {
          return;
        }
        settled = true;
        this.pendingStarts.delete(fail);
        cleanupPending();
        if (transfer !== 0) {
          const state = this.downloads.get(transfer);
          if (state) {
            window.clearTimeout(state.timer);
            if (state.signal && state.onAbort) {
              state.signal.removeEventListener('abort', state.onAbort);
            }
            this.downloads.delete(transfer);
            void this.cancel(transfer);
          }
        }
        reject(error);
      };
      const onAbort = () => fail(abortError());
      timer = window.setTimeout(
        () => fail(new Error('download timed out')),
        TRANSFER_TIMEOUT_MS,
      );
      signal?.addEventListener('abort', onAbort, { once: true });
      this.pendingStarts.add(fail);
      this.request({ action: 'download', path }).then(
        (body) => {
          if (settled) {
            if (typeof body.transfer === 'number') {
              void this.cancel(body.transfer);
            }
            return;
          }
          if (body.action !== 'download') {
            fail(new Error('the device sent an invalid download reply'));
            return;
          }
          transfer = asNumber(body, 'transfer');
          const size = asNumber(body, 'size');
          this.pendingStarts.delete(fail);
          window.clearTimeout(timer);
          this.downloads.set(transfer, {
            path: typeof body.path === 'string' ? body.path : path,
            size,
            chunks: new Map(),
            nextOffset: 0,
            acked: 0,
            received: 0,
            resolve,
            reject: fail,
            onProgress,
            timer: window.setTimeout(
              () => fail(new Error('download timed out')),
              TRANSFER_TIMEOUT_MS,
            ),
            signal,
            onAbort,
          });
        },
        (error: unknown) =>
          fail(error instanceof Error ? error : new Error(String(error))),
      );
    });
  }

  upload(
    blob: Blob,
    dir: string,
    name: string,
    options: {
      overwrite?: boolean;
      onProgress?: FileProgress;
      signal?: AbortSignal;
    } = {},
  ): Promise<UploadResult> {
    if (this.disposed) {
      return Promise.reject(new Error('file client closed'));
    }
    if (options.signal?.aborted) {
      return Promise.reject(abortError());
    }
    const total = blob.size;
    if (!Number.isInteger(total) || total < 0 || total > 0xffff_ffff) {
      return Promise.reject(new Error('file is too large'));
    }
    return new Promise((resolve, reject) => {
      let settled = false;
      let transfer = 0;
      let beginTimer = 0;
      const cleanupPending = () => {
        if (beginTimer) {
          window.clearTimeout(beginTimer);
        }
        options.signal?.removeEventListener('abort', onAbort);
      };
      const fail = (error: Error) => {
        if (settled) {
          return;
        }
        settled = true;
        this.pendingStarts.delete(fail);
        cleanupPending();
        if (transfer !== 0) {
          const state = this.uploads.get(transfer);
          if (state) {
            state.settled = true;
            this.cleanupUpload(state);
            void this.cancel(transfer);
          }
        }
        reject(error);
      };
      const onAbort = () => fail(abortError());
      beginTimer = window.setTimeout(
        () => fail(new Error('upload timed out')),
        TRANSFER_TIMEOUT_MS,
      );
      options.signal?.addEventListener('abort', onAbort, { once: true });
      this.pendingStarts.add(fail);
      this.request({
        action: 'upload',
        dir,
        name,
        size: total,
        overwrite: options.overwrite === true,
      }).then(
        (body) => {
          if (settled) {
            if (typeof body.transfer === 'number') {
              void this.cancel(body.transfer);
            }
            return;
          }
          if (body.action !== 'upload') {
            fail(new Error('the device sent an invalid upload reply'));
            return;
          }
          transfer = asNumber(body, 'transfer');
          this.pendingStarts.delete(fail);
          window.clearTimeout(beginTimer);
          const state: PendingUpload = {
            transfer,
            path: typeof body.path === 'string' ? body.path : joinPath(dir, name),
            name: typeof body.name === 'string' ? body.name : name,
            total,
            chunk:
              typeof body.chunk === 'number' && body.chunk > 0
                ? body.chunk
                : FILE_CHUNK_BYTES,
            blob,
            nextOffset: 0,
            acked: 0,
            finSent: false,
            pumping: false,
            settled: false,
            resolve,
            reject: fail,
            onProgress: options.onProgress,
            timer: window.setTimeout(
              () => fail(new Error('upload timed out')),
              TRANSFER_TIMEOUT_MS,
            ),
            signal: options.signal,
            onAbort,
          };
          this.uploads.set(transfer, state);
          void this.pumpUpload(state);
        },
        (error: unknown) =>
          fail(error instanceof Error ? error : new Error(String(error))),
      );
    });
  }

  private async pumpUpload(state: PendingUpload): Promise<void> {
    if (state.pumping || state.settled) {
      return;
    }
    state.pumping = true;
    try {
      if (state.total === 0) {
        if (!state.finSent) {
          state.finSent = true;
          this.sendUploadFrame(state, 0, new Uint8Array(0), FILE_FLAG_FIN);
        }
        return;
      }
      while (
        !state.settled &&
        state.nextOffset < state.total &&
        state.nextOffset - state.acked < UPLOAD_WINDOW_BYTES
      ) {
        const start = state.nextOffset;
        const end = Math.min(start + state.chunk, state.total);
        const payload = new Uint8Array(
          await state.blob.slice(start, end).arrayBuffer(),
        );
        if (state.settled) {
          return;
        }
        state.nextOffset = end;
        const fin = end === state.total;
        this.sendUploadFrame(
          state,
          start,
          payload,
          fin ? FILE_FLAG_FIN : 0,
        );
      }
    } catch (error) {
      if (!state.settled) {
        state.settled = true;
        this.cleanupUpload(state);
        void this.cancel(state.transfer);
        state.reject(error instanceof Error ? error : new Error(String(error)));
      }
    } finally {
      state.pumping = false;
    }
  }

  private sendUploadFrame(
    state: PendingUpload,
    offset: number,
    payload: Uint8Array,
    flags: number,
  ): void {
    const frame = encodeFileFrame(
      LANE_FILES_IN,
      flags,
      state.transfer,
      state.total,
      offset,
      payload,
    );
    if (!this.session.sendBinary(frame)) {
      state.settled = true;
      this.cleanupUpload(state);
      void this.cancel(state.transfer);
      state.reject(new Error('not connected'));
    }
  }

  private onEvent(event: FilesEvent): void {
    const upload = this.uploads.get(event.transfer);
    if (upload) {
      window.clearTimeout(upload.timer);
      upload.timer = window.setTimeout(
        () => upload.reject(new Error('upload timed out')),
        TRANSFER_TIMEOUT_MS,
      );
      if (event.event === 'progress') {
        upload.acked = Math.max(upload.acked, event.offset);
        upload.onProgress?.(event.offset, event.total || upload.total);
        void this.pumpUpload(upload);
        return;
      }
      if (event.event === 'complete') {
        if (upload.settled) {
          return;
        }
        upload.settled = true;
        this.cleanupUpload(upload);
        upload.onProgress?.(upload.total, upload.total);
        upload.resolve({ path: event.path, size: event.size });
        return;
      }
      if (!upload.settled) {
        upload.settled = true;
        this.cleanupUpload(upload);
        upload.reject(new Error(event.msg));
      }
      return;
    }
    const download = this.downloads.get(event.transfer);
    if (!download) {
      return;
    }
    this.armDownloadTimeout(event.transfer, download);
    if (event.event === 'complete') {
      this.finishDownload(event.transfer, download);
      return;
    }
    if (event.event === 'error') {
      this.dropDownload(event.transfer, download);
      download.reject(new Error(event.msg));
    }
  }

  private dropDownload(transfer: number, state: PendingDownload): void {
    this.downloads.delete(transfer);
    window.clearTimeout(state.timer);
    if (state.signal && state.onAbort) {
      state.signal.removeEventListener('abort', state.onAbort);
    }
  }

  private finishDownload(transfer: number, state: PendingDownload): void {
    this.dropDownload(transfer, state);
    if (state.received < state.size) {
      state.reject(new Error('the download ended early'));
      return;
    }
    const bytes = new Uint8Array(state.received);
    let at = 0;
    for (const [, chunk] of [...state.chunks.entries()].sort(
      (left, right) => left[0] - right[0],
    )) {
      bytes.set(chunk, at);
      at += chunk.length;
    }
    state.resolve({ path: state.path, size: state.size, bytes });
  }

  private onBinary(payload: ArrayBuffer): void {
    const frame = parseFileFrame(payload);
    if (!frame || frame.lane !== LANE_FILES_OUT) {
      return;
    }
    const download = this.downloads.get(frame.transfer);
    if (!download) {
      return;
    }
    if (frame.offset !== download.nextOffset) {
      this.dropDownload(frame.transfer, download);
      void this.cancel(frame.transfer);
      download.reject(new Error('the download arrived out of order'));
      return;
    }
    if (frame.total !== download.size) {
      this.dropDownload(frame.transfer, download);
      void this.cancel(frame.transfer);
      download.reject(new Error('the download size did not match'));
      return;
    }
    const end = frame.offset + frame.payload.length;
    if (end > download.size) {
      this.dropDownload(frame.transfer, download);
      void this.cancel(frame.transfer);
      download.reject(new Error('the download exceeded its size'));
      return;
    }
    if (frame.flags & FILE_FLAG_FIN) {
      // The FIN frame closes an exact-size stream; an empty file sends offset 0.
      if (frame.payload.length > 0) {
        download.chunks.set(frame.offset, frame.payload);
        download.nextOffset += frame.payload.length;
        download.received += frame.payload.length;
        download.onProgress?.(download.received, download.size);
        if (download.nextOffset > download.acked) {
          download.acked = download.nextOffset;
          this.acknowledge(frame.transfer, download.acked);
        }
      }
      return;
    }
    if (frame.payload.length === 0) {
      return;
    }
    this.armDownloadTimeout(frame.transfer, download);
    download.chunks.set(frame.offset, frame.payload);
    download.nextOffset += frame.payload.length;
    download.received += frame.payload.length;
    download.onProgress?.(download.received, download.size);
    if (download.nextOffset > download.acked) {
      download.acked = download.nextOffset;
      this.acknowledge(frame.transfer, download.acked);
    }
  }

  private cleanupUpload(state: PendingUpload): void {
    window.clearTimeout(state.timer);
    if (state.signal && state.onAbort) {
      state.signal.removeEventListener('abort', state.onAbort);
    }
    this.uploads.delete(state.transfer);
  }

  /** Rejects active transfers and stops listening; the device cancels its `.part` files. */
  dispose(): void {
    if (this.disposed) {
      return;
    }
    this.disposed = true;
    this.unsubscribeEvents();
    this.unsubscribeBinary();
    for (const fail of [...this.pendingStarts]) {
      fail(new Error('file client closed'));
    }
    this.pendingStarts.clear();
    for (const [transfer, state] of [...this.uploads]) {
      state.settled = true;
      this.cleanupUpload(state);
      void this.cancel(transfer);
      state.reject(new Error('file client closed'));
    }
    this.uploads.clear();
    for (const [transfer, state] of [...this.downloads]) {
      this.dropDownload(transfer, state);
      void this.cancel(transfer);
      state.reject(new Error('file client closed'));
    }
    this.downloads.clear();
  }
}

export function joinPath(dir: string, name: string): string {
  return dir ? `${dir}/${name}` : name;
}

export function parentPath(path: string): string {
  const index = path.lastIndexOf('/');
  return index <= 0 ? '' : path.slice(0, index);
}

export function baseName(path: string): string {
  const index = path.lastIndexOf('/');
  return index < 0 ? path : path.slice(index + 1);
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) {
    return '—';
  }
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(bytes < 10 * 1024 ? 1 : 0)} KiB`;
  }
  if (bytes < 1024 * 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
  }
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GiB`;
}

export function fileMimeType(name: string): string {
  const extension = name.slice(name.lastIndexOf('.') + 1).toLowerCase();
  switch (extension) {
    case 'png':
      return 'image/png';
    case 'jpg':
    case 'jpeg':
      return 'image/jpeg';
    case 'gif':
      return 'image/gif';
    case 'webp':
      return 'image/webp';
    case 'bmp':
      return 'image/bmp';
    case 'svg':
      return 'image/svg+xml';
    case 'avif':
      return 'image/avif';
    case 'ico':
      return 'image/x-icon';
    case 'mp3':
      return 'audio/mpeg';
    case 'wav':
      return 'audio/wav';
    case 'ogg':
    case 'opus':
      return 'audio/ogg';
    case 'm4a':
    case 'aac':
      return 'audio/mp4';
    case 'flac':
      return 'audio/flac';
    case 'txt':
    case 'log':
    case 'csv':
    case 'json':
    case 'md':
    case 'ini':
    case 'cfg':
    case 'yaml':
    case 'yml':
    case 'xml':
      return 'text/plain';
    default:
      return 'application/octet-stream';
  }
}

export function isImageName(name: string): boolean {
  return fileMimeType(name).startsWith('image/');
}

export function isAudioName(name: string): boolean {
  return (
    name.toLowerCase().endsWith('.vlr') || fileMimeType(name).startsWith('audio/')
  );
}

export function isTextName(name: string): boolean {
  return fileMimeType(name).startsWith('text/');
}

const MUSIC_EXTENSIONS = new Set(['opus', 'ogg', 'wav', 'mp3', 'flac']);
const VIDEO_EXTENSIONS = new Set(['mjpg', 'mjpeg']);

function extensionOf(name: string): string | null {
  const dot = name.lastIndexOf('.');
  if (dot <= 0 || dot === name.length - 1) {
    return null;
  }
  return name.slice(dot + 1).toLowerCase();
}

/** Formats the device's own music decoder accepts; other audio stays browser-preview only. */
export function isMusicName(name: string): boolean {
  const ext = extensionOf(name);
  return ext !== null && MUSIC_EXTENSIONS.has(ext);
}

/** MJPEG frame sequences the device's panel can play locally. */
export function isVideoName(name: string): boolean {
  const ext = extensionOf(name);
  return ext !== null && VIDEO_EXTENSIONS.has(ext);
}

/** Decodes text files for preview; binary or oversized payloads come back as null. */
export function previewText(
  bytes: Uint8Array,
): { text: string; truncated: boolean } | null {
  const truncated = bytes.length > PREVIEW_TEXT_BYTES;
  const sample = truncated ? bytes.subarray(0, PREVIEW_TEXT_BYTES) : bytes;
  if (sample.length === 0) {
    return { text: '', truncated };
  }
  let suspicious = 0;
  for (let index = 0; index < Math.min(sample.length, 4096); index += 1) {
    const byte = sample[index]!;
    if (byte === 0) {
      return null;
    }
    if (byte < 9 || (byte > 13 && byte < 32)) {
      suspicious += 1;
    }
  }
  if (suspicious > 16) {
    return null;
  }
  try {
    const text = new TextDecoder('utf-8', { fatal: true }).decode(sample);
    return { text, truncated };
  } catch {
    return null;
  }
}

export function isVlrFile(name: string): boolean {
  return name.toLowerCase().endsWith('.vlr');
}

const VLR_META_BYTES = 28;
const VLR_VERSION = 1;
const VLR_READY = 2;

function framedRecordingCount(payload: Uint8Array): number {
  try {
    return parseRecordingPackets(payload).length;
  } catch {
    return 0;
  }
}

/** Wraps a streamed framed-Opus payload in the metadata header the device stores as VLR1. */
export function encodeVlrRecording(
  id: number,
  ms: number,
  payload: Uint8Array,
): Uint8Array {
  const out = new Uint8Array(VLR_META_BYTES + payload.length);
  out.set([0x56, 0x4c, 0x52, 0x31, VLR_VERSION, VLR_READY]);
  out[6] = id & 0xff;
  const view = new DataView(out.buffer);
  view.setUint32(12, framedRecordingCount(payload), true);
  view.setUint32(16, ms >>> 0, true);
  view.setUint32(20, payload.length >>> 0, true);
  view.setUint32(24, crc32(out.subarray(0, 24)), true);
  out.set(payload, VLR_META_BYTES);
  return out;
}

/** Returns the framed Opus payload inside a VLR1 recording container. */
export function parseVlrPayload(bytes: Uint8Array): Uint8Array {
  if (
    bytes.length < 28 ||
    bytes[0] !== 0x56 ||
    bytes[1] !== 0x4c ||
    bytes[2] !== 0x52 ||
    bytes[3] !== 0x31
  ) {
    throw new Error('not a VLR1 recording');
  }
  if (bytes[4] !== 1) {
    throw new Error('unsupported VLR1 version');
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const length = view.getUint32(20, true);
  if (28 + length > bytes.length) {
    throw new Error('the VLR1 payload is truncated');
  }
  return bytes.subarray(28, 28 + length);
}


export interface PreparedDownload {
  bytes: Uint8Array;
  name: string;
  mime: string;
}

/** Keeps the stored bytes and name unchanged for an original-file download. */
export function prepareOriginalDownload(
  name: string,
  bytes: Uint8Array,
): PreparedDownload {
  return { bytes, name, mime: fileMimeType(name) };
}

/** Turns a stored file into the converted bytes and name a browser download should save. */
export function prepareDownload(name: string, bytes: Uint8Array): PreparedDownload {
  if (!isVlrFile(name)) {
    return { bytes, name, mime: fileMimeType(name) };
  }
  const payload = parseVlrPayload(bytes);
  return {
    bytes: recordingOgg(payload),
    name: name.replace(/\.vlr$/i, '.opus'),
    mime: 'audio/ogg',
  };
}
