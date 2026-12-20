import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, waitFor } from '@testing-library/react';
import {
  info as deviceInfo,
  manifest as deviceManifest,
  state as deviceState,
} from './fixtures';

const api = vi.hoisted(() => ({
  hello: vi.fn(),
}));

const connection = vi.hoisted(() => ({
  instances: [] as Array<{ address: string; key: string; closed: boolean }>,
}));

vi.mock('../src/api', () => ({
  hello: api.hello,
  fetchCert: vi.fn(async () => ({ fingerprint: '', names: [] })),
  fetchScan: vi.fn(),
  fetchState: vi.fn(),
  openSession: vi.fn(),
  sendAction: vi.fn(),
  setDeviceKey: vi.fn(),
  Unauthorized: class Unauthorized extends Error {},
  Unavailable: class Unavailable extends Error {},
  ApiError: class ApiError extends Error {},
}));

vi.mock('../src/connection', () => ({
  verifyKey: vi.fn(async () => true),
  DeviceConnection: class DeviceConnection {
    private readonly record: (typeof connection.instances)[number];
    private readonly callbacks: {
      onStatus: (status: string) => void;
      onState: (state: typeof deviceState) => void;
      onDevice: (device: typeof deviceInfo) => void;
      onManifest: (manifest: typeof deviceManifest) => void;
      onError: (message: string) => void;
    };

    constructor(address: string, key: string, callbacks: (typeof this.callbacks)) {
      this.callbacks = callbacks;
      this.record = { address, key, closed: false };
      connection.instances.push(this.record);
    }

    connect() {
      const record = this.record;
      queueMicrotask(() => {
        if (record.closed) {
          return;
        }
        this.callbacks.onStatus('open');
        this.callbacks.onDevice(deviceInfo);
        this.callbacks.onManifest(deviceManifest);
        this.callbacks.onState(deviceState);
      });
    }

    close() {
      this.record.closed = true;
    }

    onBinary() {
      return () => {};
    }

    onVideoBinary() {
      return () => {};
    }

    openVideo() {}
    closeVideo() {}
    flushSpeaker() {
      return true;
    }
    sendBinary() {
      return true;
    }
    sendVideo() {
      return true;
    }
    sendAction() {
      return true;
    }
    sendMedia() {
      return true;
    }
    subscribeFields() {
      return true;
    }
  },
}));

let mounted = false;

beforeEach(() => {
  vi.resetModules();
  vi.stubGlobal('BroadcastChannel', undefined);
  localStorage.clear();
  localStorage.setItem('vanling.lang', 'en');
  localStorage.setItem('vanling.device-key', 'ABCD2345');
  vi.stubEnv('VITE_WEB_SIM', '1');
  document.body.innerHTML = '<div id="root"></div>';
  window.history.replaceState(null, '', '/');
  api.hello.mockReset();
  api.hello.mockResolvedValue(deviceInfo);
  connection.instances = [];
  mounted = false;
});

afterEach(async () => {
  if (mounted) {
    const main = await import('../src/main');
    main.root.unmount();
  }
  const hub = await import('../src/hub');
  hub.closeAllSessions();
  const feedback = await import('../src/feedback');
  feedback.clearFeedback();
  vi.restoreAllMocks();
  vi.unstubAllEnvs();
});

describe('console entry', () => {
  it('boots and renders the device list without console errors', async () => {
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    await act(async () => {
      await import('../src/main');
    });
    mounted = true;

    await waitFor(() => expect(document.querySelector('.device-card-main')).toBeTruthy());
    expect(api.hello).toHaveBeenCalled();
    expect(connection.instances).toHaveLength(1);
    expect(errors).not.toHaveBeenCalled();
  });

  it('skips the same-origin hello probe for real-device debugging in dev', async () => {
    vi.stubEnv('VITE_WEB_SIM', '');
    localStorage.removeItem('vanling.device-key');
    localStorage.setItem(
      'vanling.devices',
      JSON.stringify([{ address: 'http://192.168.1.20', key: 'ABCD2345', addedAt: 1 }]),
    );
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    await act(async () => {
      await import('../src/main');
    });
    mounted = true;

    await waitFor(() => expect(document.querySelector('.device-card-main')).toBeTruthy());
    expect(api.hello).not.toHaveBeenCalled();
    expect(connection.instances).toHaveLength(1);
    expect(errors).not.toHaveBeenCalled();
  });
});
