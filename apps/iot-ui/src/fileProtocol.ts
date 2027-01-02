/** Wire shapes shared by the device file manager, the session relay and transfer client. */

export const LANE_FILES_OUT = 0x18;
export const LANE_FILES_IN = 0x19;
export const FILE_HEADER = 14;
export const FILE_FLAG_FIN = 1;
export const FILE_CHUNK_BYTES = 2048;
export const FILE_WINDOW_BYTES = FILE_CHUNK_BYTES * 4;
export const FILE_LIST_LIMIT = 50;

export interface FileEntry {
  name: string;
  path: string;
  dir: boolean;
  size: number;
  modified?: string;
}

export interface FileSpace {
  total: number;
  free: number | null;
}

export interface FileListing {
  action: 'list';
  path: string;
  entries: FileEntry[];
  total: number;
  next?: number;
  space?: FileSpace;
}

export interface FileStat {
  action: 'stat';
  entry: FileEntry;
}

export interface FileActionBody {
  action: string;
  [key: string]: unknown;
}

export type FilesRequest =
  | { action: 'list'; path: string; cursor?: number; limit?: number }
  | { action: 'stat'; path: string }
  | { action: 'mkdir'; path: string }
  | { action: 'rename'; from: string; to: string }
  | { action: 'delete'; path: string }
  | { action: 'openText'; path: string }
  | { action: 'playMedia'; path: string }
  | { action: 'stopMedia' }
  | { action: 'pauseMedia' }
  | { action: 'resumeMedia' }
  | { action: 'download'; path: string }
  | {
      action: 'upload';
      dir: string;
      name: string;
      size: number;
      overwrite?: boolean;
    }
  | { action: 'cancel'; transfer: number }
  | { action: 'ack'; transfer: number; offset: number };

export type FilesEvent =
  | { event: 'progress'; transfer: number; offset: number; total: number }
  | { event: 'complete'; transfer: number; path: string; size: number }
  | { event: 'error'; transfer: number; msg: string };

export interface FileFrame {
  lane: number;
  flags: number;
  transfer: number;
  total: number;
  offset: number;
  payload: Uint8Array;
}

export function parseFilesEvent(value: unknown): FilesEvent | null {
  if (!value || typeof value !== 'object') {
    return null;
  }
  const record = value as Record<string, unknown>;
  const transfer = record.transfer;
  if (typeof transfer !== 'number' || !Number.isInteger(transfer) || transfer < 0) {
    return null;
  }
  switch (record.event) {
    case 'progress':
      if (
        typeof record.offset !== 'number' ||
        typeof record.total !== 'number'
      ) {
        return null;
      }
      return {
        event: 'progress',
        transfer,
        offset: record.offset,
        total: record.total,
      };
    case 'complete':
      if (typeof record.path !== 'string' || typeof record.size !== 'number') {
        return null;
      }
      return {
        event: 'complete',
        transfer,
        path: record.path,
        size: record.size,
      };
    case 'error':
      return {
        event: 'error',
        transfer,
        msg: typeof record.msg === 'string' ? record.msg : 'transfer failed',
      };
    default:
      return null;
  }
}

export function encodeFileFrame(
  lane: number,
  flags: number,
  transfer: number,
  total: number,
  offset: number,
  payload: Uint8Array,
): Uint8Array {
  const frame = new Uint8Array(FILE_HEADER + payload.length);
  const view = new DataView(frame.buffer);
  frame[0] = lane & 0xff;
  frame[1] = flags & 0xff;
  view.setUint32(2, transfer >>> 0, false);
  view.setUint32(6, total >>> 0, false);
  view.setUint32(10, offset >>> 0, false);
  frame.set(payload, FILE_HEADER);
  return frame;
}

export function parseFileFrame(buffer: ArrayBuffer | Uint8Array): FileFrame | null {
  const bytes = buffer instanceof Uint8Array ? buffer : new Uint8Array(buffer);
  if (bytes.byteLength < FILE_HEADER) {
    return null;
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  return {
    lane: bytes[0]!,
    flags: bytes[1]!,
    transfer: view.getUint32(2, false),
    total: view.getUint32(6, false),
    offset: view.getUint32(10, false),
    payload: bytes.slice(FILE_HEADER),
  };
}
