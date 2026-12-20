import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, screen, waitFor } from '@testing-library/react';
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
    expect(document.querySelector('.card-task-trigger')).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Quick controls' })).toBeNull();
  });

  it('exposes search, fleet status and grouped settings in the topbar', async () => {
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    await act(async () => {
      await import('../src/main');
    });
    mounted = true;

    await waitFor(() => expect(document.querySelector('.topbar-status')).toBeTruthy());
    const search = document.querySelector('.topbar-search');
    expect(search?.textContent).toContain('Search devices, pages or actions…');
    expect(document.querySelector('.topbar-status')?.textContent).toContain('Online 1/1');
    const taskCount = document.querySelector('.topbar-task-count');
    expect(taskCount?.textContent).toContain('0');
    expect(taskCount?.classList.contains('is-empty')).toBe(true);
    expect(screen.queryByText('Language')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    await waitFor(() => expect(screen.getByText('Appearance')).toBeTruthy());
    expect(screen.getByText('Palette')).toBeTruthy();
    expect(screen.getByText('Language')).toBeTruthy();
    const nord = screen.getByText('Nord').closest('button');
    expect(nord).toBeTruthy();
    fireEvent.click(nord!);
    expect(document.documentElement.dataset.deckTheme).toBe('nord');
    expect(localStorage.getItem('vanling.palette')).toBe('nord');

    fireEvent.click(screen.getByRole('button', { name: /Open device matrix/ }));
    await waitFor(() => expect(document.querySelector('.matrix-modal')).toBeTruthy());
    expect(errors).not.toHaveBeenCalled();
  });

  it('opens the command palette from the topbar search trigger', async () => {
    await act(async () => {
      await import('../src/main');
    });
    mounted = true;

    await waitFor(() => expect(document.querySelector('.topbar-search')).toBeTruthy());
    fireEvent.click(document.querySelector('.topbar-search')!);
    await waitFor(() =>
      expect(screen.getByPlaceholderText('Search devices, pages or actions…')).toBeTruthy(),
    );
  });

  it('shows a focused device header without duplicated hardware facts', async () => {
    vi.stubEnv('VITE_WEB_SIM', '');
    localStorage.removeItem('vanling.device-key');
    const address = 'http://192.168.1.20';
    localStorage.setItem(
      'vanling.devices',
      JSON.stringify([{ address, key: 'ABCD2345', addedAt: 1 }]),
    );
    window.history.replaceState(
      null,
      '',
      `/#/device/${encodeURIComponent(address)}/overview`,
    );
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    await act(async () => {
      await import('../src/main');
    });
    mounted = true;

    await waitFor(() => expect(document.querySelector('.device-header')).toBeTruthy());
    const header = document.querySelector('.device-header')!;
    expect(header.querySelector('h1')?.textContent).toBe('vanling');
    expect(header.textContent).toContain(address);
    expect(header.textContent).toContain('online');
    expect(header.textContent).not.toContain('esp32c6');
    expect(header.textContent).not.toContain('AA:BB:CC:DD:EE:FF');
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
