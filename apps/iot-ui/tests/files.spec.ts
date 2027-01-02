import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  FILE_FLAG_FIN,
  LANE_FILES_IN,
  LANE_FILES_OUT,
  encodeFileFrame,
  parseFileFrame,
  parseFilesEvent,
} from '../src/fileProtocol';
import {
  FileClient,
  encodeVlrRecording,
  formatBytes,
  isMusicName,
  isVideoName,
  joinPath,
  parentPath,
  parseVlrPayload,
  prepareDownload,
  prepareOriginalDownload,
  previewText,
} from '../src/files';
import type { FilesEvent } from '../src/fileProtocol';
import type { DeviceSession } from '../src/session';

class FakeFileSession {
  readonly requests: Array<Record<string, unknown>> = [];
  readonly frames: Uint8Array[] = [];
  handler: (body: Record<string, unknown>) => Promise<Record<string, unknown>> =
    async () => ({});
  private readonly events = new Set<(event: FilesEvent) => void>();
  private readonly binary = new Set<(payload: ArrayBuffer) => void>();

  requestFiles = (body: Record<string, unknown>) => {
    this.requests.push(structuredClone(body));
    return this.handler(body);
  };

  onFilesEvent = (handler: (event: FilesEvent) => void) => {
    this.events.add(handler);
    return () => this.events.delete(handler);
  };

  onBinary = (handler: (payload: ArrayBuffer) => void) => {
    this.binary.add(handler);
    return () => this.binary.delete(handler);
  };

  sendBinary = (frame: Uint8Array) => {
    this.frames.push(frame.slice());
    return true;
  };

  emitEvent(event: FilesEvent) {
    for (const handler of this.events) {
      handler(event);
    }
  }

  emitBinary(bytes: Uint8Array) {
    const copy = bytes.slice();
    for (const handler of this.binary) {
      handler(copy.buffer);
    }
  }

  asSession(): DeviceSession {
    return this as unknown as DeviceSession;
  }
}

afterEach(() => {
  vi.useRealTimers();
});

describe('file transfer wire protocol', () => {
  it('encodes and parses big-endian transfer headers', () => {
    const payload = new Uint8Array([9, 8, 7]);
    const frame = encodeFileFrame(LANE_FILES_IN, FILE_FLAG_FIN, 0x01020304, 10, 7, payload);
    expect([...frame.slice(0, 14)]).toEqual([
      LANE_FILES_IN,
      1,
      1,
      2,
      3,
      4,
      0,
      0,
      0,
      10,
      0,
      0,
      0,
      7,
    ]);
    expect(parseFileFrame(frame)).toEqual({
      lane: LANE_FILES_IN,
      flags: FILE_FLAG_FIN,
      transfer: 0x01020304,
      total: 10,
      offset: 7,
      payload,
    });
    expect(parseFileFrame(new Uint8Array(3))).toBeNull();
  });

  it('parses transfer events and rejects malformed ones', () => {
    expect(
      parseFilesEvent({
        transfer: 4,
        event: 'progress',
        offset: 2048,
        total: 4096,
      }),
    ).toEqual({ event: 'progress', transfer: 4, offset: 2048, total: 4096 });
    expect(
      parseFilesEvent({
        transfer: 4,
        event: 'complete',
        path: 'a.txt',
        size: 10,
      }),
    ).toEqual({ event: 'complete', transfer: 4, path: 'a.txt', size: 10 });
    expect(parseFilesEvent({ transfer: 4, event: 'error', msg: 'no space' })).toEqual({
      event: 'error',
      transfer: 4,
      msg: 'no space',
    });
    expect(parseFilesEvent({ transfer: -1, event: 'complete', path: 'a', size: 1 })).toBeNull();
    expect(parseFilesEvent({ transfer: 1, event: 'other' })).toBeNull();
  });
});

describe('file client', () => {
  it('lists entries with pagination and space metadata', async () => {
    const session = new FakeFileSession();
    session.handler = async () => ({
      action: 'list',
      path: 'recordings',
      entries: [
        { name: 'recording-0.vlr', path: 'recordings/recording-0.vlr', dir: false, size: 12 },
      ],
      total: 7,
      next: 50,
      space: { total: 1000, free: 400 },
    });
    const client = new FileClient(session.asSession());
    const listing = await client.list('recordings', 0, 50);
    expect(session.requests[0]).toEqual({
      action: 'list',
      path: 'recordings',
      cursor: 0,
      limit: 50,
    });
    expect(listing.entries[0]).toEqual({
      name: 'recording-0.vlr',
      path: 'recordings/recording-0.vlr',
      dir: false,
      size: 12,
    });
    expect(listing.next).toBe(50);
    expect(listing.space).toEqual({ total: 1000, free: 400 });
    client.dispose();
  });

  it('asks the device to open a text file and rejects a mismatched reply', async () => {
    const session = new FakeFileSession();
    session.handler = async (body) => ({
      action: 'openText',
      path: body.path,
    });
    const client = new FileClient(session.asSession());
    await client.openText('notes/a.txt');
    expect(session.requests[0]).toEqual({
      action: 'openText',
      path: 'notes/a.txt',
    });
    session.handler = async () => ({ action: 'list' });
    await expect(client.openText('notes/a.txt')).rejects.toThrow(
      'the device sent an invalid openText reply',
    );
    client.dispose();
  });

  it('asks the device to play and stop local music and rejects mismatched replies', async () => {
    const session = new FakeFileSession();
    session.handler = async (body) => ({
      action: body.action,
      ...(typeof body.path === 'string' ? { path: body.path } : {}),
    });
    const client = new FileClient(session.asSession());
    await client.playMedia('music/track.opus');
    await client.stopMedia();
    expect(session.requests[0]).toEqual({
      action: 'playMedia',
      path: 'music/track.opus',
    });
    expect(session.requests[1]).toEqual({ action: 'stopMedia' });
    session.handler = async () => ({ action: 'list' });
    await expect(client.playMedia('music/track.opus')).rejects.toThrow(
      'the device sent an invalid playMedia reply',
    );
    await expect(client.stopMedia()).rejects.toThrow(
      'the device sent an invalid stopMedia reply',
    );
    client.dispose();
  });

  it('asks the device to pause and resume local video and rejects mismatched replies', async () => {
    const session = new FakeFileSession();
    session.handler = async (body) => ({ action: body.action });
    const client = new FileClient(session.asSession());
    await client.pauseMedia();
    await client.resumeMedia();
    expect(session.requests).toEqual([
      { action: 'pauseMedia' },
      { action: 'resumeMedia' },
    ]);
    session.handler = async () => ({ action: 'list' });
    await expect(client.pauseMedia()).rejects.toThrow(
      'the device sent an invalid pauseMedia reply',
    );
    await expect(client.resumeMedia()).rejects.toThrow(
      'the device sent an invalid resumeMedia reply',
    );
    client.dispose();
  });

  it('classifies only device-supported music and video extensions', () => {
    for (const name of ['a.opus', 'a.OGG', 'a.wav', 'a.Mp3', 'a.flac']) {
      expect(isMusicName(name), name).toBe(true);
    }
    for (const name of ['clips/a.mjpg', 'a.MJPEG']) {
      expect(isVideoName(name), name).toBe(true);
    }
    for (const name of ['a.mp4', 'a.avi', '.mjpg', 'a.jpg']) {
      expect(isVideoName(name), name).toBe(false);
    }
  });

  it('windows uploads to four chunks and completes on the device event', async () => {
    const session = new FakeFileSession();
    const source = new Uint8Array(10 * 1024).map((_, index) => index & 0xff);
    session.handler = async (body) => {
      if (body.action === 'upload') {
        return {
          action: 'upload',
          transfer: 9,
          path: 'dir/big.bin',
          name: 'big.bin',
          size: source.length,
          chunk: 2048,
        };
      }
      return { action: 'ack', transfer: 9, offset: 0 };
    };
    const client = new FileClient(session.asSession());
    const progress: number[] = [];
    const promise = client.upload(new Blob([source]), 'dir', 'big.bin', {
      onProgress: (loaded) => progress.push(loaded),
    });
    await vi.waitFor(() => expect(session.frames).toHaveLength(4));
    expect(session.frames[0]!.length).toBe(14 + 2048);
    expect(parseFileFrame(session.frames[0]!)?.offset).toBe(0);
    expect(parseFileFrame(session.frames[3]!)?.offset).toBe(6144);
    expect(parseFileFrame(session.frames[3]!)?.flags).toBe(0);

    session.emitEvent({ event: 'progress', transfer: 9, offset: 2048, total: source.length });
    await vi.waitFor(() => expect(session.frames).toHaveLength(5));
    expect(parseFileFrame(session.frames[4]!)?.offset).toBe(8192);
    expect(parseFileFrame(session.frames[4]!)?.flags).toBe(FILE_FLAG_FIN);
    expect(parseFileFrame(session.frames[4]!)?.payload.length).toBe(2048);
    session.emitEvent({
      event: 'complete',
      transfer: 9,
      path: 'dir/big.bin',
      size: source.length,
    });
    await expect(promise).resolves.toEqual({ path: 'dir/big.bin', size: source.length });
    expect(progress.at(-1)).toBe(source.length);
    client.dispose();
  });

  it('sends one empty FIN frame for zero-byte uploads and cancels on abort', async () => {
    const session = new FakeFileSession();
    session.handler = async (body) => {
      if (body.action === 'upload') {
        return {
          action: 'upload',
          transfer: 2,
          path: 'empty.txt',
          name: 'empty.txt',
          size: 0,
          chunk: 2048,
        };
      }
      return { action: 'cancel', transfer: 2 };
    };
    const client = new FileClient(session.asSession());
    const done = client.upload(new Blob([]), '', 'empty.txt');
    await vi.waitFor(() => expect(session.frames).toHaveLength(1));
    expect(parseFileFrame(session.frames[0]!)).toMatchObject({
      flags: FILE_FLAG_FIN,
      offset: 0,
      total: 0,
      payload: new Uint8Array(0),
    });
    session.emitEvent({ event: 'complete', transfer: 2, path: 'empty.txt', size: 0 });
    await expect(done).resolves.toEqual({ path: 'empty.txt', size: 0 });

    const controller = new AbortController();
    const pending = client.upload(new Blob([new Uint8Array(2048)]), '', 'stop.bin', {
      signal: controller.signal,
    });
    await vi.waitFor(() =>
      expect(session.requests.some((body) => body.action === 'upload' && body.name === 'stop.bin')).toBe(
        true,
      ),
    );
    controller.abort();
    await expect(pending).rejects.toMatchObject({ name: 'AbortError' });
    client.dispose();
  });

  it('rejects uploads the device refuses and surfaces the reason', async () => {
    const session = new FakeFileSession();
    session.handler = async (body) => {
      if (body.action === 'upload') {
        throw new Error('already exists');
      }
      return {};
    };
    const client = new FileClient(session.asSession());
    await expect(client.upload(new Blob(['x']), '', 'a.txt')).rejects.toThrow('already exists');
    client.dispose();
  });

  it('reassembles a download, acknowledges offsets and cancels on abort', async () => {
    const session = new FakeFileSession();
    session.handler = async (body) => {
      if (body.action === 'download') {
        return {
          action: 'download',
          transfer: 3,
          path: 'a.bin',
          size: 5,
          chunk: 2048,
          window: 8192,
        };
      }
      if (body.action === 'ack') {
        return { action: 'ack', transfer: body.transfer, offset: body.offset };
      }
      if (body.action === 'cancel') {
        return { action: 'cancel', transfer: body.transfer };
      }
      return {};
    };
    const client = new FileClient(session.asSession());
    const progress: number[] = [];
    const pending = client.download('a.bin', (loaded) => progress.push(loaded));
    await vi.waitFor(() =>
      expect(session.requests.some((body) => body.action === 'download')).toBe(true),
    );
    await new Promise((resolve) => window.setTimeout(resolve, 0));
    session.emitBinary(
      encodeFileFrame(LANE_FILES_OUT, 0, 3, 5, 0, new Uint8Array([1, 2, 3, 4, 5])),
    );
    session.emitBinary(encodeFileFrame(LANE_FILES_OUT, FILE_FLAG_FIN, 3, 5, 5, new Uint8Array(0)));
    session.emitEvent({ event: 'complete', transfer: 3, path: 'a.bin', size: 5 });
    await expect(pending).resolves.toEqual({
      path: 'a.bin',
      size: 5,
      bytes: new Uint8Array([1, 2, 3, 4, 5]),
    });
    expect(progress).toEqual([5]);
    await vi.waitFor(() =>
      expect(session.requests.find((body) => body.action === 'ack')).toMatchObject({
        transfer: 3,
        offset: 5,
      }),
    );

    const controller = new AbortController();
    const aborted = client.download('a.bin', undefined, controller.signal);
    await vi.waitFor(() =>
      expect(session.requests.filter((body) => body.action === 'download')).toHaveLength(2),
    );
    controller.abort();
    await expect(aborted).rejects.toMatchObject({ name: 'AbortError' });
    client.dispose();
  });

  it('derives previews for text and VLR1 recordings', () => {
    expect(previewText(new TextEncoder().encode('hello\nworld'))).toEqual({
      text: 'hello\nworld',
      truncated: false,
    });
    expect(previewText(new Uint8Array([0, 1, 2]))).toBeNull();

    const payload = new Uint8Array([0, 2, 0xaa, 0xbb]);
    const vlr = new Uint8Array(28 + payload.length);
    vlr.set([0x56, 0x4c, 0x52, 0x31, 1]);
    new DataView(vlr.buffer).setUint32(20, payload.length, true);
    vlr.set(payload, 28);
    expect(parseVlrPayload(vlr)).toEqual(payload);
    expect(() => parseVlrPayload(vlr.subarray(0, 20))).toThrow('not a VLR1 recording');
  });

  it('exports VLR1 recordings as Ogg Opus files', () => {
    const payload = new Uint8Array([0, 2, 0xaa, 0xbb]);
    const vlr = new Uint8Array(28 + payload.length);
    vlr.set([0x56, 0x4c, 0x52, 0x31, 1]);
    new DataView(vlr.buffer).setUint32(20, payload.length, true);
    vlr.set(payload, 28);
    const exported = prepareDownload('recording-0.vlr', vlr);
    expect(exported.name).toBe('recording-0.opus');
    expect(exported.mime).toBe('audio/ogg');
    expect([...exported.bytes.slice(0, 4)]).toEqual([0x4f, 0x67, 0x67, 0x53]);
    expect(new TextDecoder().decode(exported.bytes)).toContain('OpusHead');

    expect(prepareDownload('notes.txt', new Uint8Array([1]))).toEqual({
      bytes: new Uint8Array([1]),
      name: 'notes.txt',
      mime: 'text/plain',
    });
    expect(() => prepareDownload('bad.vlr', new Uint8Array(4))).toThrow(
      'not a VLR1 recording',
    );
    expect(prepareOriginalDownload('recording-0.vlr', vlr)).toEqual({
      bytes: vlr,
      name: 'recording-0.vlr',
      mime: 'application/octet-stream',
    });
  });

  it('wraps streamed recording payloads in a valid VLR1 header for source downloads', () => {
    const payload = new Uint8Array([0, 2, 0xaa, 0xbb, 0, 2, 0xcc, 0xdd]);
    const wrapped = encodeVlrRecording(6, 1234, payload);
    expect([...wrapped.slice(0, 4)]).toEqual([0x56, 0x4c, 0x52, 0x31]);
    expect(wrapped[4]).toBe(1);
    expect(wrapped[5]).toBe(2);
    expect(wrapped[6]).toBe(6);
    const view = new DataView(wrapped.buffer);
    expect(view.getUint32(12, true)).toBe(2);
    expect(view.getUint32(16, true)).toBe(1234);
    expect(view.getUint32(20, true)).toBe(payload.length);
    expect(parseVlrPayload(wrapped)).toEqual(payload);

    const raw = new Uint8Array([0, 9, 1]);
    const invalid = encodeVlrRecording(2, 0, raw);
    expect(new DataView(invalid.buffer).getUint32(12, true)).toBe(0);
    expect(parseVlrPayload(invalid)).toEqual(raw);
  });

  it('formats sizes and paths for display', () => {
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(2048)).toBe('2.0 KiB');
    expect(joinPath('', 'a')).toBe('a');
    expect(joinPath('dir', 'a')).toBe('dir/a');
    expect(parentPath('dir/sub/a')).toBe('dir/sub');
    expect(parentPath('a')).toBe('');
  });
});
