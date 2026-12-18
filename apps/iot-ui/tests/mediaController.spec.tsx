import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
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
import { TaskBar } from '../src/components/TaskBar';
import type { DeviceSession, DeviceSnapshot } from '../src/session';
import { state } from './fixtures';

const entry: DeviceEntry = { address: 'http://192.168.1.20', key: 'ABCD2345', addedAt: 1 };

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
    this.snapshot = { ...this.snapshot, status, revision: this.snapshot.revision + 1 };
    for (const listener of this.listeners) {
      listener();
    }
  }

  setState(next: DeviceSnapshot['state']) {
    this.snapshot = { ...this.snapshot, state: next, revision: this.snapshot.revision + 1 };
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
    expect(fake.fields).toEqual([{ fields: [...MEDIA_FIELDS], owner: 'media' }]);
    expect(controller.getSnapshot().connected).toBe(true);

    disposeMediaController(entry.address);
    expect(fake.cleared).toEqual(['media']);
    expect(fake.media).toEqual([]);
    expect(fake.closes).toBe(0);
    expect(mediaControllerFor(device)).not.toBe(controller);
  });

  it('keeps listening and video tasks across page unmount and stops them explicitly', () => {
    const start = vi.spyOn(MediaSession.prototype, 'startPlayback').mockImplementation(() => {});
    const stop = vi.spyOn(MediaSession.prototype, 'stopPlayback').mockImplementation(() => {});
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
    const handle = vi.spyOn(MediaSession.prototype, 'handleBinary').mockImplementation(() => {});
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
    expect(fake.actions[1]).toEqual({ op: 'playback', action: 'mute', muted: true });
  });

  it('tracks active tasks and stops them from the global task bar', async () => {
    const { fake, device } = session();
    const controller = mediaControllerFor(device);
    controller.setDeviceVideo(true);
    fake.setState({ ...state, audio: 1 });
    render(
      <MantineProvider>
        <TaskBar />
      </MantineProvider>,
    );

    expect(await screen.findByText('Device camera')).toBeTruthy();
    expect(screen.getByText('Device capture')).toBeTruthy();
    expect(
      activeMediaTasks(controller.getSnapshot(), fake.getSnapshot().state),
    ).toEqual(['recording', 'deviceVideo']);

    screen.getByRole('button', { name: 'Stop Device camera' }).click();
    await waitFor(() => expect(screen.queryByText('Device camera')).toBeNull());
    expect(fake.closes).toBe(1);

    screen.getByRole('button', { name: 'Stop Device capture' }).click();
    expect(fake.actions).toEqual([{ op: 'audio', action: 'stop' }]);
    fake.setState({ ...state, audio: 0 });
    await waitFor(() => expect(screen.queryByText('Device capture')).toBeNull());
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
      audioConfig: { frameMs: 20, liveBitrate: 24_000, fileBitrate: 64_000, fileBatch: 32 },
      playVolume: 80,
      file: null,
      fileName: null,
      filePlaying: true,
      filePosition: 10,
      fileElapsed: 0,
      fileTotal: 100,
      error: null,
    };
    expect(activeMediaTasks(snapshot, { ...state, audio: 1, playback: 1 })).toEqual([
      'listen',
      'talk',
      'recording',
      'deviceVideo',
      'remote',
      'file',
      'playback',
    ]);
  });
});
