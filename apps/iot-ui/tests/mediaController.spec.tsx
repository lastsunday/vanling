import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup } from '@testing-library/react';
import { MediaSession } from '../src/media';
import {
  MEDIA_FIELDS,
  activeMediaTasks,
  disposeMediaController,
  disposeMediaControllers,
  mediaControllerFor,
  type MediaSnapshot,
} from '../src/mediaController';
import type { DeviceEntry } from '../src/devices';
import type { DeviceSession, DeviceSnapshot } from '../src/session';
import { state } from './fixtures';

const entry: DeviceEntry = {
  address: 'http://192.168.1.20',
  key: 'ABCD2345',
  addedAt: 1,
};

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

beforeEach(async () => {
  await import('../src/i18n');
  localStorage.clear();
});

afterEach(() => {
  cleanup();
  disposeMediaControllers();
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

    disposeMediaController(entry.address);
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

    controller.stopAllTasks();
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
    ]);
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
    expect(fake.openVideos).toEqual([{ video: true, remote: false, fps: 1 }]);

    fake.setStatus('lost');
    expect(fake.closes).toBe(1);
    expect(fake.media).toEqual([{ audio: false }]);
    expect(activeMediaTasks(controller.getSnapshot(), state)).toEqual([]);
    expect(controller.getSnapshot().deviceVideo).toBe(false);

    controller.setDeviceVideo(true);
    window.dispatchEvent(new Event('pagehide'));
    expect(fake.closes).toBe(2);
    expect(controller.getSnapshot().deviceVideo).toBe(false);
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

    disposeMediaController(entry.address);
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
    ).toEqual(['deviceRecording']);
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
    });
    controller.clearDownloadedRecording();
    expect(controller.getSnapshot().downloadedRecording).toBeNull();
    expect(fake.actions).toEqual([
      { op: 'recording', action: 'start' },
      { op: 'recording', action: 'stop' },
      { op: 'recording', action: 'download', id: 2 },
    ]);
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
    disposeMediaController(entry.address);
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

  it('preloads the file waveform when a file is chosen and ignores stale decodes', async () => {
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
      )
      .mockResolvedValueOnce([0.1, 1]);
    const first = new File(['one'], 'one.wav', { type: 'audio/wav' });
    const second = new File(['two'], 'two.wav', { type: 'audio/wav' });

    controller.chooseFile(first);
    expect(waveform).toHaveBeenCalledWith(first);
    expect(controller.getSnapshot().fileName).toBe('one.wav');
    expect(controller.getSnapshot().fileEnvelope).toEqual([]);

    controller.chooseFile(second);
    await Promise.resolve();
    await Promise.resolve();
    expect(controller.getSnapshot().fileName).toBe('two.wav');
    expect(controller.getSnapshot().fileEnvelope).toEqual([0.1, 1]);

    resolvers[0]?.([1, 0.5]);
    await Promise.resolve();
    await Promise.resolve();
    expect(controller.getSnapshot().fileEnvelope).toEqual([0.1, 1]);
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
      expect(fake.openVideos).toEqual([{ video: false, remote: true, fps: 1 }]);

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
      fps: '1',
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
      filePosition: 10,
      fileElapsed: 0,
      fileTotal: 100,
      fileLevel: 0,
      fileEnvelope: [],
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
    ).toEqual(['listen', 'talk', 'deviceVideo', 'remote', 'file', 'playback']);
    expect(
      activeMediaTasks(
        { ...snapshot, listening: false },
        { ...state, audio: 1 },
      ),
    ).toEqual(['talk', 'recording', 'deviceVideo', 'remote', 'file']);
    expect(
      activeMediaTasks(
        { ...snapshot, listening: false, talking: false, deviceVideo: false, remote: false, filePlaying: false },
        {
          ...state,
          lights: [{ ...state.lights[0], mode: 0 }, { ...state.lights[1], mode: 2, brightness: 180 }],
          glow: { ...state.glow, scope: 2, peak: 128 },
        },
      ),
    ).toEqual(['lamp', 'glow']);
    expect(
      activeMediaTasks(snapshot, {
        ...state,
        glow: { ...state.glow, scope: 2, peak: 0 },
      }),
    ).toEqual(['listen', 'talk', 'deviceVideo', 'remote', 'file', 'glow']);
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
    expect(activeMediaTasks(controller.getSnapshot(), base)).toEqual([]);
    expect(
      activeMediaTasks(controller.getSnapshot(), {
        ...base,
        page: { code: 23, name: 'lighting' },
      }),
    ).toEqual(['glow']);
    expect(
      activeMediaTasks(controller.getSnapshot(), {
        ...base,
        glow: { ...base.glow, scope: 2 },
      }),
    ).toEqual(['glow']);
    expect(
      activeMediaTasks(controller.getSnapshot(), { ...base, backlight: 40 }),
    ).toEqual(['backlight']);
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
