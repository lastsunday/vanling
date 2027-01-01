import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup } from '@testing-library/react';
import { MediaSession } from '../src/media';
import {
  MEDIA_FIELDS,
  activeMediaTasks,
  consumeDownloadedRecording,
  disposeMediaController,
  disposeMediaControllers,
  mediaControllerFor,
  type MediaSnapshot,
} from '../src/mediaController';
import type { DeviceEntry } from '../src/devices';
import { clearFeedback, getFeedback } from '../src/feedback';
import { parseVlrPayload } from '../src/files';
import type { DeviceSession, DeviceSnapshot } from '../src/session';
import { makeEntry, state } from './fixtures';

const entry: DeviceEntry = makeEntry({ addresses: ['http://192.168.1.20'], addedAt: 1 });

function stubUrlObject() {
  const create = vi.fn((blob: Blob) => `blob:clip-${blob.size}`);
  const revoke = vi.fn();
  const snapshot = (name: 'createObjectURL' | 'revokeObjectURL') =>
    Object.getOwnPropertyDescriptor(URL, name);
  const savedCreate = snapshot('createObjectURL');
  const savedRevoke = snapshot('revokeObjectURL');
  Object.defineProperty(URL, 'createObjectURL', {
    configurable: true,
    writable: true,
    value: create,
  });
  Object.defineProperty(URL, 'revokeObjectURL', {
    configurable: true,
    writable: true,
    value: revoke,
  });
  return {
    create,
    revoke,
    restore: () => {
      if (savedCreate) {
        Object.defineProperty(URL, 'createObjectURL', savedCreate);
      } else {
        delete (URL as unknown as Record<string, unknown>).createObjectURL;
      }
      if (savedRevoke) {
        Object.defineProperty(URL, 'revokeObjectURL', savedRevoke);
      } else {
        delete (URL as unknown as Record<string, unknown>).revokeObjectURL;
      }
    },
  };
}

class FakeSession {
  readonly fields: Array<{ fields: string[] | null; owner: string }> = [];
  readonly cleared: string[] = [];
  readonly media: unknown[] = [];
  readonly actions: unknown[] = [];
  readonly opened: unknown[] = [];
  readonly sent: number[] = [];
  openVideos: unknown[] = [];
  closes = 0;
  private listeners = new Set<() => void>();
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
  setFields = (fields: string[] | null, owner = 'page') => {
    this.fields.push({ fields, owner });
  };
  clearFields = (owner = 'page') => {
    this.cleared.push(owner);
  };
  sendMedia = (options: unknown) => {
    this.media.push(options);
    return true;
  };
  sendAction = (action: unknown) => {
    this.actions.push(action);
    return true;
  };
  openVideo = (ask: unknown) => {
    this.openVideos.push(ask);
  };
  closeVideo = () => {
    this.closes += 1;
  };
  flushSpeaker = () => true;
  sendBinary = () => true;
  sendVideo = () => true;
  private readonly binaryHandlers = new Set<(payload: ArrayBuffer) => void>();
  private readonly videoHandlers = new Set<(payload: ArrayBuffer) => void>();

  onBinary = (handler: (payload: ArrayBuffer) => void) => {
    this.binaryHandlers.add(handler);
    return () => {
      this.binaryHandlers.delete(handler);
    };
  };
  onVideoBinary = (handler: (payload: ArrayBuffer) => void) => {
    this.videoHandlers.add(handler);
    return () => {
      this.videoHandlers.delete(handler);
    };
  };
  emitBinary(payload: ArrayBuffer) {
    for (const handler of this.binaryHandlers) {
      handler(payload);
    }
  }
  emitVideoBinary(payload: ArrayBuffer) {
    for (const handler of this.videoHandlers) {
      handler(payload);
    }
  }

  setStatus(status: DeviceSnapshot['status']) {
    this.snapshot = {
      ...this.snapshot,
      status,
      revision: this.snapshot.revision + 1,
    };
    for (const listener of this.listeners) {
      listener();
    }
  }

  setState(next: DeviceSnapshot['state']) {
    this.snapshot = {
      ...this.snapshot,
      state: next,
      revision: this.snapshot.revision + 1,
    };
    for (const listener of this.listeners) {
      listener();
    }
  }
}

function session(): { fake: FakeSession; device: DeviceSession } {
  const fake = new FakeSession();
  return { fake, device: fake as unknown as DeviceSession };
}

function stubFilePlayback() {
  vi.spyOn(MediaSession.prototype, 'startPlayback').mockImplementation(() => {});
  vi.spyOn(MediaSession.prototype, 'stopFile').mockImplementation(() => {});
  vi.spyOn(MediaSession.prototype, 'fileWaveform').mockResolvedValue([1]);
  return vi.spyOn(MediaSession.prototype, 'playFile').mockResolvedValue();
}

function emitFileEnded(controller: ReturnType<typeof mediaControllerFor>) {
  const media = (
    controller as unknown as {
      media: { handlers: { onFileEnded?: () => void } };
    }
  ).media;
  media.handlers.onFileEnded?.();
}

async function settle() {
  await Promise.resolve();
  await Promise.resolve();
}

beforeEach(async () => {
  await import('../src/i18n');
  localStorage.clear();
});

afterEach(() => {
  cleanup();
  disposeMediaControllers();
  clearFeedback();
  vi.restoreAllMocks();
});

describe('the resident media controller', () => {
  it('subscribes its own owner and releases only that owner on dispose', () => {
    const { fake, device } = session();
    const controller = mediaControllerFor(device);
    expect(fake.fields).toEqual([
      { fields: [...MEDIA_FIELDS], owner: 'media' },
    ]);
    expect(MEDIA_FIELDS).toContain('page');
    expect(controller.getSnapshot().connected).toBe(true);

    disposeMediaController(entry.id);
    expect(fake.cleared).toEqual(['media']);
    expect(fake.media).toEqual([]);
    expect(fake.closes).toBe(0);
    expect(mediaControllerFor(device)).not.toBe(controller);
  });

  it('keeps listening and video tasks across page unmount and stops them explicitly', () => {
    const start = vi
      .spyOn(MediaSession.prototype, 'startPlayback')
      .mockImplementation(() => {});
    const stop = vi
      .spyOn(MediaSession.prototype, 'stopPlayback')
      .mockImplementation(() => {});
    const { fake, device } = session();
    const controller = mediaControllerFor(device);

    controller.setListening(true);
    expect(start).toHaveBeenCalledTimes(1);
    expect(fake.media).toEqual([{ audio: true }]);
    expect(controller.getSnapshot().listening).toBe(true);

    controller.stopTask('listen');
    expect(stop).toHaveBeenCalledTimes(1);
    expect(fake.media).toEqual([{ audio: true }, { audio: false }]);
    expect(controller.getSnapshot().listening).toBe(false);
  });

  it('counts lamps and screen glow as tasks and stops lights only on explicit stop', () => {
    const { fake, device } = session();
    const controller = mediaControllerFor(device);
    const lit = {
      ...state,
      roles: [1, 2],
      lights: [
        state.lights[0],
        {
          ...state.lights[1],
          mode: 2,
          brightness: 80,
          hue: 90,
          saturation: 200,
          effect: 0,
          period: 3000,
        },
      ],
      backlight: 70,
      glow: {
        scope: 2,
        pattern: 0,
        period: 1000,
        hue: 10,
        saturation: 200,
        peak: 128,
      },
    };
    fake.setState(lit);
    expect(activeMediaTasks(controller.getSnapshot(), lit)).toEqual([
      'lamp',
      'glow',
      'backlight',
      'server',
    ]);

    controller.stopTask('lamp');
    expect(fake.actions).toEqual([
      {
        op: 'lamp',
        instance: 1,
        mode: 'off',
        brightness: 80,
        hue: 90,
        saturation: 200,
        period: 3000,
        effect: 0,
      },
    ]);
    fake.actions.length = 0;

    controller.stopTask('glow');
    expect(fake.actions).toEqual([
      {
        op: 'glow',
        scope: 0,
        pattern: 0,
        period: 1000,
        hue: 10,
        saturation: 200,
        peak: 128,
      },
    ]);
    fake.actions.length = 0;

    controller.stopTask('backlight');
    expect(fake.actions).toEqual([{ op: 'lighting', control: 7, pct: 0 }]);
    fake.actions.length = 0;

    window.dispatchEvent(new Event('pagehide'));
    expect(fake.actions).toEqual([]);

    expect(controller.stopAllTasks()).toBe('stopped');
    expect(fake.actions).toEqual([
      {
        op: 'glow',
        scope: 0,
        pattern: 0,
        period: 1000,
        hue: 10,
        saturation: 200,
        peak: 128,
      },
      { op: 'lighting', control: 7, pct: 0 },
      {
        op: 'lamp',
        instance: 1,
        mode: 'off',
        brightness: 80,
        hue: 90,
        saturation: 200,
        period: 3000,
        effect: 0,
      },
      { op: 'web', action: 'stop' },
    ]);
  });

  it('stops the server with hold on screen boards and timed pause on headless boards', () => {
    const { fake, device } = session();
    const controller = mediaControllerFor(device);

    fake.setState({ ...state, roles: [0, 0] });
    controller.stopTask('server');
    expect(fake.actions).toEqual([{ op: 'web', action: 'pause' }]);
    fake.actions.length = 0;

    fake.setState({ ...state, roles: [1, 0] });
    controller.stopTask('server');
    expect(fake.actions).toEqual([{ op: 'web', action: 'stop' }]);
    fake.actions.length = 0;

    controller.stopTask('server', 'pause');
    expect(fake.actions).toEqual([{ op: 'web', action: 'pause' }]);
    fake.actions.length = 0;

    fake.actions.length = 0;
    expect(controller.stopAllTasks('pause')).toBe('stopped');
    expect(fake.actions.filter((action) => (action as { op?: string }).op === 'web')).toEqual([
      { op: 'web', action: 'pause' },
    ]);
  });

  it('reports failed when stopAllTasks cannot send the light commands', () => {
    const { fake, device } = session();
    const controller = mediaControllerFor(device);
    const sendAction = vi.spyOn(fake, 'sendAction').mockReturnValue(false);

    expect(controller.stopAllTasks()).toBe('failed');
    expect(sendAction).toHaveBeenCalledWith(
      expect.objectContaining({ op: 'lamp', mode: 'off' }),
    );
  });

  it('does not count a brightness-zero lamp as an active task', () => {
    const { fake, device } = session();
    const controller = mediaControllerFor(device);
    const black = {
      ...state,
      roles: [2, 0],
      lights: [
        { ...state.lights[0], mode: 2, brightness: 0, hue: 90, saturation: 200 },
        state.lights[1],
      ],
      backlight: 0,
      glow: { ...state.glow, scope: 0, peak: 0 },
      server: undefined,
    };
    fake.setState(black);
    expect(activeMediaTasks(controller.getSnapshot(), black)).toEqual([]);
  });

  it('cancels a pending microphone start when its source is removed', async () => {
    let release!: () => void;
    const start = vi
      .spyOn(MediaSession.prototype, 'startMicrophone')
      .mockImplementation(
        () =>
          new Promise<void>((resolve) => {
            release = resolve;
          }),
      );
    const stop = vi
      .spyOn(MediaSession.prototype, 'stopMicrophone')
      .mockImplementation(() => {});
    const { device } = session();
    const controller = mediaControllerFor(device);

    const pending = controller.setTalking(true);
    expect(start).toHaveBeenCalledTimes(1);
    await controller.setTalking(false);
    release();
    await pending;
    expect(controller.getSnapshot().talking).toBe(false);
    expect(stop).toHaveBeenCalled();
  });

  it('opens the video lane and releases it on disconnect and pagehide', () => {
    const { fake, device } = session();
    const controller = mediaControllerFor(device);
    fake.setState({ ...state, audio: 1 });
    controller.setDeviceVideo(true);
    expect(fake.openVideos).toEqual([
      {
        video: true,
        remote: false,
        videoTier: 'medium',
        remoteTier: 'medium',
        cameraWidth: 320,
        cameraHeight: 240,
        cameraQuality: 80,
        cameraFormat: 'color',
      },
    ]);

    fake.setStatus('lost');
    expect(fake.closes).toBe(1);
    expect(fake.media).toEqual([{ audio: false }]);
    expect(activeMediaTasks(controller.getSnapshot(), state)).toEqual(['server']);
    expect(controller.getSnapshot().deviceVideo).toBe(false);

    controller.setDeviceVideo(true);
    controller.setVideoTier('high');
    expect(fake.openVideos.at(-1)).toMatchObject({
      videoTier: 'high',
      remoteTier: 'medium',
    });
    controller.setRemoteTier('unlimited');
    expect(controller.getSnapshot().videoTier).toBe('high');
    expect(controller.getSnapshot().remoteTier).toBe('unlimited');
    window.dispatchEvent(new Event('pagehide'));
    expect(fake.closes).toBe(2);
    expect(controller.getSnapshot().deviceVideo).toBe(false);
  });

  it('pushes camera settings to the device lane and browser uplink separately', () => {
    const { fake, device } = session();
    const controller = mediaControllerFor(device);
    const remote = vi.spyOn(MediaSession.prototype, 'setCameraSettings');
    controller.setDeviceVideo(true);
    controller.setCameraSettings({
      resolution: '160x120',
      quality: 60,
      format: 'gray',
    });
    expect(fake.openVideos.at(-1)).toEqual({
      video: true,
      remote: false,
      videoTier: 'medium',
      remoteTier: 'medium',
      cameraWidth: 160,
      cameraHeight: 120,
      cameraQuality: 60,
      cameraFormat: 'gray',
    });
    controller.setRemoteSettings({
      resolution: '256x192',
      quality: 40,
      format: 'gray',
    });
    expect(remote).toHaveBeenLastCalledWith({
      resolution: '256x192',
      quality: 40,
      format: 'gray',
    });
    expect(controller.getSnapshot().cameraSettings).toEqual({
      resolution: '160x120',
      quality: 60,
      format: 'gray',
    });
    expect(controller.getSnapshot().remoteSettings).toEqual({
      resolution: '256x192',
      quality: 40,
      format: 'gray',
    });
  });

  it('routes both socket lanes into the session decoder until dispose', () => {
    const handle = vi
      .spyOn(MediaSession.prototype, 'handleBinary')
      .mockImplementation(() => {});
    const { fake, device } = session();
    mediaControllerFor(device);

    const jpeg = new Uint8Array([0x13, 0x01, 0x40, 0x00, 0xf0, 1, 2]).buffer;
    const voice = new Uint8Array([0x11, 9, 8]).buffer;
    fake.emitBinary(voice);
    fake.emitVideoBinary(jpeg);
    expect(handle.mock.calls).toEqual([
      [new Uint8Array([0x11, 9, 8])],
      [new Uint8Array([0x13, 0x01, 0x40, 0x00, 0xf0, 1, 2])],
    ]);

    disposeMediaController(entry.id);
    fake.emitBinary(voice);
    fake.emitVideoBinary(jpeg);
    expect(handle).toHaveBeenCalledTimes(2);
  });

  it('stops capture and playback with their firmware verbs', () => {
    const { fake, device } = session();
    const controller = mediaControllerFor(device);
    fake.setState({ ...state, audio: 1 });
    controller.stopTask('recording');
    expect(fake.actions).toEqual([{ op: 'audio', action: 'stop' }]);
    expect(fake.media).toEqual([{ audio: false }]);

    controller.stopTask('playback');
    expect(fake.actions[1]).toEqual({
      op: 'playback',
      action: 'mute',
      muted: true,
    });
  });

  it('records on the device and reassembles downloaded chunks in offset order', () => {
    const { fake, device } = session();
    const controller = mediaControllerFor(device);

    expect(controller.startRecording()).toBe(true);
    expect(controller.getSnapshot().deviceRecording).toBe(true);
    expect(
      activeMediaTasks(controller.getSnapshot(), fake.getSnapshot().state),
    ).toEqual(['deviceRecording', 'server']);
    expect(controller.stopRecording()).toBe(true);
    expect(controller.getSnapshot().deviceRecording).toBe(false);

    const frame = (id: number, total: number, offset: number, data: number[]) =>
      new Uint8Array([
        0x16,
        1,
        id,
        (total >>> 24) & 0xff,
        (total >>> 16) & 0xff,
        (total >>> 8) & 0xff,
        total & 0xff,
        (offset >>> 24) & 0xff,
        (offset >>> 16) & 0xff,
        (offset >>> 8) & 0xff,
        offset & 0xff,
        ...data,
      ]).buffer;
    expect(controller.downloadRecording(2)).toBe(true);
    fake.emitBinary(frame(2, 5, 3, [4, 5]));
    expect(controller.getSnapshot().recordingDownload).toEqual({
      id: 2,
      received: 2,
      total: 5,
    });
    fake.emitBinary(frame(2, 5, 0, [1, 2, 3]));
    fake.emitBinary(frame(2, 5, 5, []));

    expect(controller.getSnapshot().recordingDownload).toBeNull();
    expect(controller.getSnapshot().downloadedRecording).toEqual({
      id: 2,
      bytes: new Uint8Array([1, 2, 3, 4, 5]),
      total: 5,
      format: 'wav',
    });
    controller.clearDownloadedRecording();
    expect(controller.getSnapshot().downloadedRecording).toBeNull();
    expect(fake.actions).toEqual([
      { op: 'recording', action: 'start' },
      { op: 'recording', action: 'stop' },
      { op: 'recording', action: 'download', id: 2 },
    ]);
  });

  it('exports a downloaded recording as WAV or Ogg Opus with its fallbacks', async () => {
    const deliver = (
      fake: FakeSession,
      id: number,
      bytes: Uint8Array,
    ) => {
      const header = (offset: number, data: number[]) =>
        new Uint8Array([
          0x16,
          1,
          id,
          (bytes.length >>> 24) & 0xff,
          (bytes.length >>> 16) & 0xff,
          (bytes.length >>> 8) & 0xff,
          bytes.length & 0xff,
          (offset >>> 24) & 0xff,
          (offset >>> 16) & 0xff,
          (offset >>> 8) & 0xff,
          offset & 0xff,
          ...data,
        ]).buffer;
      fake.emitBinary(header(0, [...bytes]));
      fake.emitBinary(header(bytes.length, []));
    };
    const payload = new Uint8Array([
      0, 2, 0xf8, 1, 0, 2, 0xf8, 2, 0, 2, 0xf8, 3,
    ]);
    const downloads: Array<{ name: string; href: string }> = [];
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(
      function (this: HTMLAnchorElement) {
        downloads.push({ name: this.download, href: this.href });
      },
    );
    const urls = stubUrlObject();
    const { fake, device } = session();
    const controller = mediaControllerFor(device);
    const scope = controller.deviceId;
    type DecoderOutput = (data: {
      numberOfFrames: number;
      copyTo: (samples: Float32Array, options?: unknown) => void;
      close: () => void;
    }) => void;
    class FakeDecoder {
      private readonly output: DecoderOutput;
      constructor(init: { output: DecoderOutput }) {
        this.output = init.output;
      }
      configure() {}
      decode() {
        const samples = new Float32Array([0.5, 0.5, 0.5]);
        this.output({
          numberOfFrames: samples.length,
          copyTo: (into: Float32Array) => into.set(samples, 0),
          close: () => undefined,
        });
      }
      async flush() {}
      close() {}
    }
    class FakeChunk {
      constructor(_init: unknown) {}
    }
    const stubCodecs = () => {
      vi.stubGlobal('AudioEncoder', class {});
      vi.stubGlobal('AudioDecoder', FakeDecoder);
      vi.stubGlobal('AudioData', class {});
      vi.stubGlobal('EncodedAudioChunk', FakeChunk);
    };
    try {
      stubCodecs();
      expect(controller.downloadRecording(3, 'wav')).toBe(true);
      deliver(fake, 3, payload);
      const wav = consumeDownloadedRecording(controller, scope);
      expect(controller.getSnapshot().downloadedRecording).toBeNull();
      await wav;
      expect(getFeedback(scope)).toMatchObject({
        message: 'media.recordingDownloaded',
        tone: 'ok',
      });
      expect(downloads.at(-1)).toEqual({
        name: 'vanling-recording-3.wav',
        href: 'blob:clip-50',
      });
      expect(urls.create.mock.calls.at(-1)?.[0].type).toBe('audio/wav');

      expect(controller.downloadRecording(4, 'opus')).toBe(true);
      deliver(fake, 4, payload);
      await consumeDownloadedRecording(controller, scope);
      expect(downloads.at(-1)).toEqual({
        name: 'vanling-recording-4.opus',
        href: expect.stringMatching(/^blob:clip-/),
      });
      expect(urls.create.mock.calls.at(-1)?.[0].type).toBe('audio/ogg');
      expect(await urls.create.mock.calls.at(-1)?.[0].text()).toContain('OggS');

      vi.unstubAllGlobals();
      expect(controller.downloadRecording(5, 'wav')).toBe(true);
      deliver(fake, 5, payload);
      await consumeDownloadedRecording(controller, scope);
      expect(downloads.at(-1)?.name).toBe('vanling-recording-5.opus');
      expect(getFeedback(scope)).toMatchObject({
        message: 'media.recordingWavUnavailable',
        tone: 'info',
      });

      expect(controller.downloadRecording(6, 'wav')).toBe(true);
      deliver(fake, 6, new Uint8Array([0, 9, 1]));
      await consumeDownloadedRecording(controller, scope);
      expect(downloads.at(-1)?.name).toBe('vanling-recording-6.vlr');
      const fallback = urls.create.mock.calls.at(-1)?.[0] as Blob;
      expect(fallback.type).toBe('application/octet-stream');
      expect(parseVlrPayload(new Uint8Array(await fallback.arrayBuffer()))).toEqual(
        new Uint8Array([0, 9, 1]),
      );
      expect(getFeedback(scope)).toMatchObject({
        message: 'media.recordingDownloadRaw',
        tone: 'info',
      });
    } finally {
      vi.unstubAllGlobals();
      urls.restore();
    }
  });

  it('downloads a source VLR1 recording with its metadata and untouched payload', async () => {
    const deliver = (fake: FakeSession, id: number, bytes: Uint8Array) => {
      const header = (offset: number, data: number[]) =>
        new Uint8Array([
          0x16,
          1,
          id,
          (bytes.length >>> 24) & 0xff,
          (bytes.length >>> 16) & 0xff,
          (bytes.length >>> 8) & 0xff,
          bytes.length & 0xff,
          (offset >>> 24) & 0xff,
          (offset >>> 16) & 0xff,
          (offset >>> 8) & 0xff,
          offset & 0xff,
          ...data,
        ]).buffer;
      fake.emitBinary(header(0, [...bytes]));
      fake.emitBinary(header(bytes.length, []));
    };
    const payload = new Uint8Array([
      0, 2, 0xf8, 1, 0, 2, 0xf8, 2, 0, 2, 0xf8, 3,
    ]);
    const downloads: Array<{ name: string; href: string }> = [];
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(
      function (this: HTMLAnchorElement) {
        downloads.push({ name: this.download, href: this.href });
      },
    );
    const urls = stubUrlObject();
    const { fake, device } = session();
    fake.snapshot = {
      ...fake.snapshot,
      state: {
        ...state,
        recordings: [{ id: 7, ms: 640, bytes: payload.length }],
      },
    };
    const controller = mediaControllerFor(device);
    const scope = controller.deviceId;
    try {
      expect(controller.downloadRecording(7, 'vlr')).toBe(true);
      deliver(fake, 7, payload);
      await consumeDownloadedRecording(controller, scope);
      expect(downloads.at(-1)?.name).toBe('vanling-recording-7.vlr');
      const blob = urls.create.mock.calls.at(-1)?.[0] as Blob;
      expect(blob.type).toBe('application/octet-stream');
      const bytes = new Uint8Array(await blob.arrayBuffer());
      expect(parseVlrPayload(bytes)).toEqual(payload);
      const view = new DataView(bytes.buffer);
      expect(view.getUint32(12, true)).toBe(3);
      expect(view.getUint32(16, true)).toBe(640);
      expect(view.getUint32(20, true)).toBe(payload.length);
      expect(getFeedback(scope)).toMatchObject({
        message: 'media.recordingDownloaded',
        tone: 'ok',
      });
    } finally {
      vi.unstubAllGlobals();
      urls.restore();
    }
  });

  it('plays, stops and releases device recordings with their verbs', () => {
    const { fake, device } = session();
    const controller = mediaControllerFor(device);

    expect(controller.playRecording(4)).toBe(true);
    expect(controller.getSnapshot().recordingPlayback).toBe(4);
    expect(controller.deleteRecording(1)).toBe(true);
    expect(controller.stopRecordingPlayback()).toBe(true);
    expect(controller.getSnapshot().recordingPlayback).toBeNull();

    controller.playRecording(5);
    expect(controller.startRecording()).toBe(true);
    disposeMediaController(entry.id);
    expect(fake.actions).toEqual([
      { op: 'recording', action: 'play', id: 4 },
      { op: 'recording', action: 'delete', id: 1 },
      { op: 'recording', action: 'stopPlay' },
      { op: 'recording', action: 'play', id: 5 },
      { op: 'recording', action: 'stopPlay' },
      { op: 'recording', action: 'start' },
      { op: 'recording', action: 'stop' },
    ]);
  });

  it('asks the device to refresh saved recordings', () => {
    const { fake, device } = session();
    const controller = mediaControllerFor(device);

    expect(controller.refreshRecordings()).toBe(true);
    expect(fake.actions).toEqual([
      { op: 'recording', action: 'refresh' },
    ]);
  });

  it('keeps listening and recording together while device playback stays exclusive', () => {
    vi.spyOn(MediaSession.prototype, 'startPlayback').mockImplementation(
      () => {},
    );
    vi.spyOn(MediaSession.prototype, 'stopPlayback').mockImplementation(
      () => {},
    );
    const { fake, device } = session();
    const controller = mediaControllerFor(device);

    controller.setListening(true);
    expect(controller.startRecording()).toBe(true);
    expect(controller.getSnapshot().listening).toBe(true);
    expect(controller.getSnapshot().deviceRecording).toBe(true);
    expect(fake.actions).toEqual([{ op: 'recording', action: 'start' }]);
    expect(controller.playRecording(2)).toBe(false);

    controller.stopRecording();
    expect(controller.getSnapshot().listening).toBe(true);
    expect(controller.playRecording(2)).toBe(true);
    expect(controller.getSnapshot().listening).toBe(false);
    expect(controller.getSnapshot().recordingPlayback).toBe(2);
    expect(controller.startRecording()).toBe(true);
    expect(controller.getSnapshot().recordingPlayback).toBeNull();
    expect(fake.actions).toEqual([
      { op: 'recording', action: 'start' },
      { op: 'recording', action: 'stop' },
      { op: 'recording', action: 'play', id: 2 },
      { op: 'recording', action: 'stopPlay' },
      { op: 'recording', action: 'start' },
    ]);
  });

  it('stops device playback when listening starts', () => {
    vi.spyOn(MediaSession.prototype, 'startPlayback').mockImplementation(
      () => {},
    );
    const { fake, device } = session();
    const controller = mediaControllerFor(device);

    controller.playRecording(2);
    controller.setListening(true);
    expect(controller.getSnapshot().listening).toBe(true);
    expect(controller.getSnapshot().recordingPlayback).toBeNull();
    expect(fake.actions).toEqual([
      { op: 'recording', action: 'play', id: 2 },
      { op: 'recording', action: 'stopPlay' },
    ]);
    expect(fake.media).toEqual([{ audio: true }]);
  });

  it('plays a recording locally after downloading it, without touching listening', async () => {
    vi.spyOn(MediaSession.prototype, 'startPlayback').mockImplementation(
      () => {},
    );
    const playLocal = vi
      .spyOn(MediaSession.prototype, 'playLocalRecording')
      .mockResolvedValue();
    const stopLocal = vi
      .spyOn(MediaSession.prototype, 'stopLocalRecording')
      .mockImplementation(() => {});
    const { fake, device } = session();
    const controller = mediaControllerFor(device);
    fake.setState({ ...state, audio: 1 });
    const frame = (id: number, total: number, offset: number, data: number[]) =>
      new Uint8Array([
        0x16,
        1,
        id,
        (total >>> 24) & 0xff,
        (total >>> 16) & 0xff,
        (total >>> 8) & 0xff,
        total & 0xff,
        (offset >>> 24) & 0xff,
        (offset >>> 16) & 0xff,
        (offset >>> 8) & 0xff,
        offset & 0xff,
        ...data,
      ]).buffer;

    controller.setListening(true);
    controller.startRecording();
    expect(controller.playRecordingLocal(3)).toBe(true);
    expect(controller.getSnapshot().localRecordingPlayback).toBe(3);
    expect(
      activeMediaTasks(controller.getSnapshot(), fake.getSnapshot().state),
    ).toContain('localRecordingPlayback');
    fake.emitBinary(frame(3, 4, 0, [0, 0, 0, 1]));
    fake.emitBinary(frame(3, 4, 4, []));
    await Promise.resolve();
    expect(playLocal).toHaveBeenCalledWith(new Uint8Array([0, 0, 0, 1]));
    expect(fake.actions).toEqual([
      { op: 'recording', action: 'start' },
      { op: 'recording', action: 'download', id: 3 },
    ]);
    expect(controller.getSnapshot().listening).toBe(true);

    controller.stopTask('localRecordingPlayback');
    expect(stopLocal).toHaveBeenCalled();
    expect(controller.getSnapshot().localRecordingPlayback).toBeNull();

    controller.stopRecording();
    expect(controller.playRecording(4)).toBe(true);
    expect(controller.playRecordingLocal(3)).toBe(true);
    expect(controller.getSnapshot().recordingPlayback).toBeNull();
    expect(controller.getSnapshot().localRecordingPlayback).toBe(3);
  });

  it('appends files without replacing the current track or restarting its decode', async () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    const resolvers: Array<(values: number[]) => void> = [];
    const waveform = vi
      .spyOn(MediaSession.prototype, 'fileWaveform')
      .mockImplementationOnce(
        () =>
          new Promise<number[]>((resolve) => {
            resolvers.push(resolve);
          }),
      );
    const stopFile = vi
      .spyOn(MediaSession.prototype, 'stopFile')
      .mockImplementation(() => {});
    const first = new File(['one'], 'one.wav', { type: 'audio/wav' });
    const second = new File(['two'], 'two.wav', { type: 'audio/wav' });

    controller.chooseFile(first);
    const firstId = controller.getSnapshot().playlist[0]?.id;
    expect(waveform).toHaveBeenCalledWith(first);
    expect(controller.getSnapshot()).toMatchObject({
      fileName: 'one.wav',
      currentTrackId: firstId,
      selectedTrackId: firstId,
      fileEnvelope: [],
    });

    controller.chooseFile(second);
    expect(waveform).toHaveBeenCalledTimes(1);
    expect(stopFile).not.toHaveBeenCalled();
    expect(controller.getSnapshot()).toMatchObject({
      fileName: 'one.wav',
      currentTrackId: firstId,
      selectedTrackId: firstId,
    });
    expect(controller.getSnapshot().playlist.map((track) => track.name)).toEqual(
      ['one.wav', 'two.wav'],
    );
    expect(getFeedback(controller.deviceId)).toMatchObject({
      message: 'media.addedTracks',
      params: { added: 1, ignored: 0 },
    });

    resolvers[0]?.([0.1, 1]);
    await settle();
    expect(controller.getSnapshot().fileEnvelope).toEqual([0.1, 1]);
  });

  it('ignores a stale waveform decode after the current track changes', async () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    stubFilePlayback();
    const resolvers: Array<(values: number[]) => void> = [];
    vi.spyOn(MediaSession.prototype, 'fileWaveform').mockImplementationOnce(
      () =>
        new Promise<number[]>((resolve) => {
          resolvers.push(resolve);
        }),
    );
    const first = new File(['one'], 'one.wav', { type: 'audio/wav' });
    const second = new File(['two'], 'two.wav', { type: 'audio/wav' });
    controller.chooseFiles([first, second]);

    controller.playTrack(controller.getSnapshot().playlist[1]!.id);
    await settle();
    resolvers[0]?.([1, 0.5]);
    await settle();
    expect(controller.getSnapshot().fileEnvelope).toEqual([]);
  });

  it('queues folder audio in natural path order and drops non-audio files', () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    const waveform = vi
      .spyOn(MediaSession.prototype, 'fileWaveform')
      .mockResolvedValue([0.5, 1]);
    const relative = (file: File, path: string) => {
      Object.defineProperty(file, 'webkitRelativePath', { value: path });
      return file;
    };
    const ten = relative(
      new File(['ten'], '10.mp3', { type: '' }),
      'Mix/10.mp3',
    );
    const two = relative(new File(['two'], '2.mp3', { type: '' }), 'Mix/2.mp3');
    const notes = new File(['x'], 'notes.txt', { type: 'text/plain' });

    expect(controller.chooseFiles([ten, notes, two])).toBe(2);
    const snapshot = controller.getSnapshot();
    expect(snapshot.playlist.map((track) => track.name)).toEqual([
      '2.mp3',
      '10.mp3',
    ]);
    expect(snapshot.playlist[0]?.path).toBe('Mix/2.mp3');
    expect(snapshot.fileName).toBe('2.mp3');
    expect(snapshot.currentTrackId).toBe(snapshot.playlist[0]?.id);
    expect(snapshot.selectedTrackId).toBe(snapshot.playlist[0]?.id);
    expect(waveform).toHaveBeenCalledWith(two);
    expect(getFeedback(controller.deviceId)).toMatchObject({
      message: 'media.addedTracks',
      params: { added: 2, ignored: 1 },
    });
  });

  it('appends duplicates and leaves the queue untouched for empty or non-audio folders', () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    vi.spyOn(MediaSession.prototype, 'fileWaveform').mockResolvedValue([1]);
    const one = new File(['one'], 'one.wav', { type: 'audio/wav' });
    const two = new File(['two'], 'two.mp3', { type: 'audio/mpeg' });

    expect(controller.addFiles([one, new File(['x'], 'readme.txt')])).toEqual({
      added: 1,
      ignored: 1,
    });
    const firstId = controller.getSnapshot().currentTrackId;
    expect(
      controller.addFiles([one, two, new File(['y'], 'cover.png')]),
    ).toEqual({ added: 2, ignored: 1 });
    const snapshot = controller.getSnapshot();
    expect(snapshot.playlist.map((track) => track.name)).toEqual([
      'one.wav',
      'one.wav',
      'two.mp3',
    ]);
    expect(new Set(snapshot.playlist.map((track) => track.id)).size).toBe(3);
    expect(snapshot.currentTrackId).toBe(firstId);
    expect(snapshot.selectedTrackId).toBe(firstId);
    expect(getFeedback(controller.deviceId)).toMatchObject({
      message: 'media.addedTracks',
      params: { added: 2, ignored: 1 },
    });

    expect(
      controller.addFiles([new File(['z'], 'notes.txt', { type: 'text/plain' })]),
    ).toEqual({ added: 0, ignored: 1 });
    expect(controller.getSnapshot().playlist).toEqual(snapshot.playlist);
    expect(getFeedback(controller.deviceId)).toMatchObject({
      message: 'media.noAudioFiles',
      params: { ignored: 1 },
    });

    expect(controller.addFiles([])).toEqual({ added: 0, ignored: 0 });
    expect(controller.getSnapshot().playlist).toEqual(snapshot.playlist);
    expect(getFeedback(controller.deviceId)?.message).toBe('media.emptyFolder');
  });

  it('appends while a track is preparing without invalidating it', async () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    vi.spyOn(MediaSession.prototype, 'startPlayback').mockImplementation(
      () => {},
    );
    const stopFile = vi
      .spyOn(MediaSession.prototype, 'stopFile')
      .mockImplementation(() => {});
    vi.spyOn(MediaSession.prototype, 'fileWaveform').mockResolvedValue([1]);
    let finish: (() => void) | undefined;
    const playFile = vi
      .spyOn(MediaSession.prototype, 'playFile')
      .mockImplementation(
        () =>
          new Promise<void>((resolve) => {
            finish = resolve;
          }),
      );
    const first = new File(['one'], '01.wav', { type: 'audio/wav' });
    controller.chooseFile(first);
    const playing = controller.playFile();
    expect(controller.getSnapshot().filePreparing).toBe(true);

    controller.addFiles([
      new File(['two'], '02.wav', { type: 'audio/wav' }),
      new File(['notes'], 'notes.txt', { type: 'text/plain' }),
    ]);
    expect(stopFile).not.toHaveBeenCalled();
    expect(controller.getSnapshot()).toMatchObject({
      fileName: '01.wav',
      filePreparing: true,
      filePlaying: false,
      selectedTrackId: controller.getSnapshot().currentTrackId,
    });
    expect(controller.getSnapshot().playlist.map((track) => track.name)).toEqual(
      ['01.wav', '02.wav'],
    );

    finish?.();
    await playing;
    expect(controller.getSnapshot()).toMatchObject({
      fileName: '01.wav',
      filePreparing: false,
      filePlaying: true,
    });
    expect(playFile).toHaveBeenCalledTimes(1);
  });

  it('appends to a playing queue without restarting or changing selection', async () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    const playFile = stubFilePlayback();
    const stopFile = vi.mocked(MediaSession.prototype.stopFile);
    controller.chooseFile(new File(['one'], '01.wav', { type: 'audio/wav' }));
    await controller.playFile();
    const before = controller.getSnapshot();
    stopFile.mockClear();
    playFile.mockClear();

    const result = controller.addFiles([
      new File(['two'], '02.wav', { type: 'audio/wav' }),
      new File(['one'], '01.wav', { type: 'audio/wav' }),
    ]);
    expect(result).toEqual({ added: 2, ignored: 0 });
    expect(stopFile).not.toHaveBeenCalled();
    expect(playFile).not.toHaveBeenCalled();
    expect(controller.getSnapshot()).toMatchObject({
      fileName: '01.wav',
      currentTrackId: before.currentTrackId,
      selectedTrackId: before.selectedTrackId,
      filePlaying: true,
    });
    expect(controller.getSnapshot().playlist.map((track) => track.name)).toEqual(
      ['01.wav', '01.wav', '02.wav'],
    );
    expect(new Set(controller.getSnapshot().playlist.map((track) => track.id)).size).toBe(3);
  });

  it('repeats a single track in repeat-one mode', async () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    const playFile = stubFilePlayback();
    controller.chooseFile(new File(['one'], 'one.wav', { type: 'audio/wav' }));
    controller.setPlayMode('repeat-one');
    await controller.playFile();
    expect(controller.canStepTrack(-1)).toBe(false);
    expect(controller.canStepTrack(1)).toBe(false);

    emitFileEnded(controller);
    await settle();
    expect(controller.getSnapshot()).toMatchObject({
      fileName: 'one.wav',
      filePlaying: true,
    });
    expect(playFile).toHaveBeenCalledTimes(2);
  });

  it('auto-advances on file end and stops at the last track', async () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    vi.spyOn(MediaSession.prototype, 'startPlayback').mockImplementation(
      () => {},
    );
    vi.spyOn(MediaSession.prototype, 'stopFile').mockImplementation(() => {});
    vi.spyOn(MediaSession.prototype, 'fileWaveform').mockResolvedValue([1]);
    const playFile = vi
      .spyOn(MediaSession.prototype, 'playFile')
      .mockResolvedValue();
    controller.chooseFiles([
      new File(['one'], 'one.wav', { type: 'audio/wav' }),
      new File(['two'], 'two.wav', { type: 'audio/wav' }),
    ]);

    await controller.playFile();
    expect(controller.getSnapshot().filePlaying).toBe(true);
    const media = (
      controller as unknown as { media: MediaSession }
    ).media;
    media.handlers.onFileEnded?.();
    await Promise.resolve();
    await Promise.resolve();
    expect(controller.getSnapshot().fileName).toBe('two.wav');
    expect(controller.getSnapshot().filePlaying).toBe(true);

    media.handlers.onFileEnded?.();
    await Promise.resolve();
    expect(controller.getSnapshot().fileName).toBe('two.wav');
    expect(controller.getSnapshot().filePlaying).toBe(false);
    expect(playFile).toHaveBeenCalledTimes(2);
  });

  it('ignores a decode that finishes after the track was switched', async () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    vi.spyOn(MediaSession.prototype, 'startPlayback').mockImplementation(
      () => {},
    );
    vi.spyOn(MediaSession.prototype, 'stopFile').mockImplementation(() => {});
    vi.spyOn(MediaSession.prototype, 'fileWaveform').mockResolvedValue([1]);
    let finish: (() => void) | undefined;
    vi.spyOn(MediaSession.prototype, 'playFile').mockImplementation(
      () =>
        new Promise<void>((resolve) => {
          finish = resolve;
        }),
    );
    controller.chooseFiles([
      new File(['one'], 'one.wav', { type: 'audio/wav' }),
      new File(['two'], 'two.wav', { type: 'audio/wav' }),
    ]);

    const playing = controller.playFile();
    expect(controller.getSnapshot().filePreparing).toBe(true);
    controller.stepTrack(1);
    finish?.();
    await playing;
    expect(controller.getSnapshot().fileName).toBe('two.wav');
    expect(controller.getSnapshot().filePlaying).toBe(false);
    expect(controller.getSnapshot().filePreparing).toBe(false);
  });

  it('halts file state when a background encoder failure clears the session', async () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    stubFilePlayback();
    controller.chooseFile(new File(['one'], 'one.wav', { type: 'audio/wav' }));
    await controller.playFile();
    expect(controller.getSnapshot()).toMatchObject({
      filePlaying: true,
      filePreparing: false,
    });

    const media = (
      controller as unknown as {
        media: {
          handlers: {
            onFileProgress?: (status: null) => void;
            onError?: (message: string) => void;
          };
        };
      }
    ).media;
    media.handlers.onFileProgress?.(null);
    media.handlers.onError?.('encoder failed');
    expect(controller.getSnapshot()).toMatchObject({
      filePlaying: false,
      filePreparing: false,
      error: 'encoder failed',
    });
  });

  it('steps and removes queued tracks without leaving a stale selection', async () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    vi.spyOn(MediaSession.prototype, 'startPlayback').mockImplementation(
      () => {},
    );
    vi.spyOn(MediaSession.prototype, 'stopFile').mockImplementation(() => {});
    vi.spyOn(MediaSession.prototype, 'fileWaveform').mockResolvedValue([1]);
    const playFile = vi
      .spyOn(MediaSession.prototype, 'playFile')
      .mockResolvedValue();
    controller.chooseFiles([
      new File(['01'], '01.wav', { type: 'audio/wav' }),
      new File(['02'], '02.wav', { type: 'audio/wav' }),
      new File(['03'], '03.wav', { type: 'audio/wav' }),
    ]);
    await controller.playFile();
    controller.stepTrack(1);
    await Promise.resolve();
    await Promise.resolve();
    expect(controller.getSnapshot().fileName).toBe('02.wav');
    expect(controller.getSnapshot().filePlaying).toBe(true);

    controller.stepTrack(-1);
    await Promise.resolve();
    await Promise.resolve();
    expect(controller.getSnapshot().fileName).toBe('01.wav');
    expect(controller.getSnapshot().filePlaying).toBe(true);

    const [first, second] = controller.getSnapshot().playlist;
    controller.removeTrack(first!.id);
    expect(controller.getSnapshot().fileName).toBe('02.wav');
    expect(controller.getSnapshot().filePlaying).toBe(false);
    controller.removeTrack(second!.id);
    expect(controller.getSnapshot().fileName).toBe('03.wav');
    controller.removeTrack(controller.getSnapshot().playlist[0]!.id);
    expect(controller.getSnapshot()).toMatchObject({
      playlist: [],
      currentTrackId: null,
      file: null,
      fileName: null,
    });
    expect(playFile).toHaveBeenCalledTimes(3);
  });

  it('keeps row selection separate from playback until a row is played', async () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    const playFile = stubFilePlayback();
    controller.chooseFiles([
      new File(['01'], '01.wav', { type: 'audio/wav' }),
      new File(['02'], '02.wav', { type: 'audio/wav' }),
      new File(['03'], '03.wav', { type: 'audio/wav' }),
    ]);
    const [first, second, third] = controller.getSnapshot().playlist;
    await controller.playFile();
    expect(controller.getSnapshot()).toMatchObject({
      fileName: '01.wav',
      currentTrackId: first!.id,
      selectedTrackId: first!.id,
      filePlaying: true,
    });

    controller.selectTrack(second!.id);
    expect(controller.getSnapshot()).toMatchObject({
      fileName: '01.wav',
      currentTrackId: first!.id,
      selectedTrackId: second!.id,
      filePlaying: true,
    });
    expect(playFile).toHaveBeenCalledTimes(1);

    controller.playTrack(third!.id);
    await settle();
    expect(controller.getSnapshot()).toMatchObject({
      fileName: '03.wav',
      currentTrackId: third!.id,
      selectedTrackId: third!.id,
      filePlaying: true,
    });
    expect(playFile).toHaveBeenCalledTimes(2);

    controller.stopFile();
    controller.playTrack(third!.id);
    await settle();
    expect(controller.getSnapshot().filePlaying).toBe(true);
    expect(playFile).toHaveBeenCalledTimes(3);
  });

  it('handles order, repeat-all and repeat-one playback modes', async () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    const playFile = stubFilePlayback();
    controller.chooseFiles([
      new File(['one'], 'one.wav', { type: 'audio/wav' }),
      new File(['two'], 'two.wav', { type: 'audio/wav' }),
    ]);
    await controller.playFile();
    expect(controller.getSnapshot().filePlaying).toBe(true);

    emitFileEnded(controller);
    await settle();
    expect(controller.getSnapshot()).toMatchObject({
      fileName: 'two.wav',
      filePlaying: true,
    });
    expect(controller.canStepTrack(-1)).toBe(true);
    expect(controller.canStepTrack(1)).toBe(false);
    emitFileEnded(controller);
    await settle();
    expect(controller.getSnapshot()).toMatchObject({
      fileName: 'two.wav',
      filePlaying: false,
    });

    controller.setPlayMode('repeat-all');
    controller.stepTrack(1);
    await settle();
    expect(controller.getSnapshot().fileName).toBe('one.wav');
    await controller.playFile();
    controller.stepTrack(-1);
    await settle();
    expect(controller.getSnapshot()).toMatchObject({
      fileName: 'two.wav',
      filePlaying: true,
    });
    emitFileEnded(controller);
    await settle();
    expect(controller.getSnapshot()).toMatchObject({
      fileName: 'one.wav',
      filePlaying: true,
    });

    controller.setPlayMode('repeat-one');
    controller.clearFile();
    controller.addFiles([
      new File(['one'], 'one.wav', { type: 'audio/wav' }),
      new File(['two'], 'two.wav', { type: 'audio/wav' }),
    ]);
    await controller.playFile();
    const calls = playFile.mock.calls.length;
    emitFileEnded(controller);
    await settle();
    expect(controller.getSnapshot()).toMatchObject({
      fileName: 'one.wav',
      filePlaying: true,
    });
    expect(playFile).toHaveBeenCalledTimes(calls + 1);
    controller.stepTrack(1);
    await settle();
    expect(controller.getSnapshot()).toMatchObject({
      fileName: 'two.wav',
      filePlaying: true,
    });
  });

  it('shuffles in rounds, preserves pending order on append and steps back through history', async () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    stubFilePlayback();
    vi.spyOn(Math, 'random').mockReturnValue(0);
    controller.chooseFiles([
      new File(['a'], 'a.wav', { type: 'audio/wav' }),
      new File(['b'], 'b.wav', { type: 'audio/wav' }),
      new File(['c'], 'c.wav', { type: 'audio/wav' }),
    ]);
    const [a] = controller.getSnapshot().playlist;
    controller.setPlayMode('shuffle');
    controller.addFiles([new File(['d'], 'd.wav', { type: 'audio/wav' })]);
    expect(controller.getSnapshot()).toMatchObject({
      fileName: 'a.wav',
      currentTrackId: a!.id,
      selectedTrackId: a!.id,
      playMode: 'shuffle',
    });

    await controller.playFile();
    const order = [controller.getSnapshot().fileName];
    for (let index = 0; index < 3; index += 1) {
      emitFileEnded(controller);
      await settle();
      order.push(controller.getSnapshot().fileName);
    }
    expect(order).toEqual(['a.wav', 'c.wav', 'b.wav', 'd.wav']);
    expect(controller.canStepTrack(-1)).toBe(true);

    controller.stepTrack(-1);
    await settle();
    expect(controller.getSnapshot().fileName).toBe('b.wav');
    controller.stepTrack(1);
    await settle();
    expect(controller.getSnapshot().fileName).toBe('d.wav');

    const nextRound = [];
    for (let index = 0; index < 4; index += 1) {
      emitFileEnded(controller);
      await settle();
      nextRound.push(controller.getSnapshot().fileName);
    }
    expect(nextRound).toEqual(['b.wav', 'c.wav', 'd.wav', 'a.wav']);
  });

  it('records browser camera clips without unmounting the recorder', async () => {
    const { fake, device } = session();
    const controller = mediaControllerFor(device);
    const urls = stubUrlObject();
    vi.spyOn(MediaSession.prototype, 'startCamera').mockResolvedValue({
      getTracks: () => [],
    } as unknown as MediaStream);
    vi.spyOn(MediaSession.prototype, 'startCameraFrames').mockImplementation(
      () => {},
    );
    class FakeRecorder {
      state = 'inactive';
      mimeType = 'video/webm';
      ondataavailable: ((event: { data: Blob }) => void) | null = null;
      onstop: (() => void) | null = null;
      start() {
        this.state = 'recording';
      }
      stop() {
        this.state = 'inactive';
        this.ondataavailable?.({ data: new Blob(['clip']) });
        this.onstop?.();
      }
    }
    vi.stubGlobal('MediaRecorder', FakeRecorder);
    const click = vi
      .spyOn(HTMLAnchorElement.prototype, 'click')
      .mockImplementation(() => {});
    try {
      await controller.setRemote(true);
      expect(controller.getSnapshot().remote).toBe(true);
      expect(fake.openVideos).toEqual([
        {
          video: false,
          remote: true,
          videoTier: 'medium',
          remoteTier: 'medium',
          cameraWidth: 320,
          cameraHeight: 240,
          cameraQuality: 80,
          cameraFormat: 'color',
        },
      ]);

      expect(controller.startCameraRecording()).toBe(true);
      expect(controller.getSnapshot().cameraRecording).toBe(true);
      controller.stopCameraRecording();
      const clip = controller.getSnapshot().cameraClip;
      expect(controller.getSnapshot().cameraRecording).toBe(false);
      expect(clip).toEqual({
        url: 'blob:clip-4',
        name: expect.stringMatching(/^vanling-camera-\d+\.webm$/),
      });
      controller.downloadCameraClip();
      expect(click).toHaveBeenCalledTimes(1);

      expect(controller.startCameraRecording()).toBe(true);
      await controller.setRemote(false);
      expect(controller.getSnapshot().remote).toBe(false);
      expect(controller.getSnapshot().cameraRecording).toBe(false);
      expect(controller.getSnapshot().cameraClip?.name).toMatch(
        /^vanling-camera-\d+\.webm$/,
      );
      expect(urls.revoke).toHaveBeenCalledWith('blob:clip-4');
    } finally {
      vi.unstubAllGlobals();
      urls.restore();
    }
  });
});

describe('the media snapshot helpers', () => {
  it('projects every resident task from controller snapshot and device state', () => {
    const snapshot: MediaSnapshot = {
      revision: 1,
      connected: true,
      listening: true,
      talking: true,
      deviceVideo: true,
      remote: true,
      videoTier: 'medium',
      remoteTier: 'medium',
      cameraSettings: { resolution: '320x240', quality: 80, format: 'color' },
      remoteSettings: { resolution: '320x240', quality: 60, format: 'color' },
      audioConfig: {
        frameMs: 20,
        liveBitrate: 24_000,
        fileBitrate: 64_000,
        fileBatch: 32,
      },
      playVolume: 80,
      cameraRecording: false,
      cameraClip: null,
      file: null,
      fileName: null,
      filePlaying: true,
      filePreparing: false,
      filePosition: 10,
      fileElapsed: 0,
      fileTotal: 100,
      fileLevel: 0,
      fileEnvelope: [],
      playlist: [],
      playlistReady: true,
      playlistAvailability: {},
      playlistError: null,
      currentTrackId: null,
      selectedTrackId: null,
      playMode: 'order',
      recordings: [],
      deviceRecording: false,
      recordingPlayback: null,
      localRecordingPlayback: null,
      recordingDownload: null,
      downloadedRecording: null,
      error: null,
    };
    expect(
      activeMediaTasks(snapshot, { ...state, audio: 1, playback: 1 }),
    ).toEqual([
      'listen',
      'talk',
      'deviceVideo',
      'remote',
      'file',
      'playback',
      'server',
    ]);
    expect(
      activeMediaTasks(
        { ...snapshot, listening: false },
        { ...state, audio: 1 },
      ),
    ).toEqual(['talk', 'recording', 'deviceVideo', 'remote', 'file', 'server']);
    expect(
      activeMediaTasks(
        { ...snapshot, listening: false, talking: false, deviceVideo: false, remote: false, filePlaying: false },
        {
          ...state,
          lights: [{ ...state.lights[0], mode: 0 }, { ...state.lights[1], mode: 2, brightness: 180 }],
          glow: { ...state.glow, scope: 2, peak: 128 },
        },
      ),
    ).toEqual(['lamp', 'glow', 'server']);
    expect(
      activeMediaTasks(snapshot, {
        ...state,
        glow: { ...state.glow, scope: 2, peak: 0 },
      }),
    ).toEqual(['listen', 'talk', 'deviceVideo', 'remote', 'file', 'glow', 'server']);
  });

  it('projects page-scoped glow only while the lighting page is current', () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    const base = {
      ...state,
      roles: [1, 0],
      page: { code: 0, name: 'home' },
      backlight: 0,
      glow: { ...state.glow, scope: 1, peak: 0 },
    };
    expect(activeMediaTasks(controller.getSnapshot(), base)).toEqual(['server']);
    expect(
      activeMediaTasks(controller.getSnapshot(), {
        ...base,
        page: { code: 23, name: 'lighting' },
      }),
    ).toEqual(['glow', 'server']);
    expect(
      activeMediaTasks(controller.getSnapshot(), {
        ...base,
        glow: { ...base.glow, scope: 2 },
      }),
    ).toEqual(['glow', 'server']);
    expect(
      activeMediaTasks(controller.getSnapshot(), { ...base, backlight: 40 }),
    ).toEqual(['backlight', 'server']);
  });

  it('clears the chosen file when its audio source card is removed', () => {
    const { device } = session();
    const controller = mediaControllerFor(device);
    vi.spyOn(MediaSession.prototype, 'fileWaveform').mockResolvedValue([
      0.5, 1,
    ]);
    vi.spyOn(MediaSession.prototype, 'stopFile').mockImplementation(() => {});
    controller.chooseFile(new File(['one'], 'one.wav', { type: 'audio/wav' }));
    expect(controller.getSnapshot().fileName).toBe('one.wav');

    controller.clearFile();
    expect(controller.getSnapshot()).toMatchObject({
      file: null,
      fileName: null,
      fileEnvelope: [],
      filePlaying: false,
      filePosition: 0,
      fileElapsed: 0,
      fileTotal: 0,
      fileLevel: 0,
    });
  });
});
