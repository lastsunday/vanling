import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, screen, waitFor } from '@testing-library/react';
import {
  deviceId,
  info as deviceInfo,
  makeEntry,
  manifest as deviceManifest,
  state as deviceState,
} from './fixtures';

const api = vi.hoisted(() => ({
  hello: vi.fn(),
}));

const connection = vi.hoisted(() => ({
  instances: [] as Array<{
    addresses: string[];
    key: string;
    expectedId: string;
    closed: boolean;
  }>,
  probeDevice: vi.fn(),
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
  probeDevice: connection.probeDevice,
  DeviceConnection: class DeviceConnection {
    private readonly record: (typeof connection.instances)[number];
    private readonly callbacks: {
      onStatus: (status: string) => void;
      onState: (state: typeof deviceState) => void;
      onDevice: (device: typeof deviceInfo) => void;
      onManifest: (manifest: typeof deviceManifest) => void;
      onError: (message: string) => void;
    };

    constructor(
      addresses: string | readonly string[],
      key: string,
      expectedId: string,
      callbacks: (typeof this.callbacks),
    ) {
      this.callbacks = callbacks;
      this.record = {
        addresses: typeof addresses === 'string' ? [addresses] : [...addresses],
        key,
        expectedId,
        closed: false,
      };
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
    setServerPauseUntil() {}
  },
}));

let mounted = false;

beforeEach(() => {
  vi.resetModules();
  vi.stubGlobal('BroadcastChannel', undefined);
  localStorage.clear();
  localStorage.setItem('vanling.storage-version', '2');
  localStorage.setItem('vanling.lang', 'en');
  vi.stubEnv('VITE_WEB_SIM', '1');
  document.body.innerHTML = '<div id="root"></div>';
  window.history.replaceState(null, '', '/');
  api.hello.mockReset();
  api.hello.mockResolvedValue(deviceInfo);
  connection.instances = [];
  connection.probeDevice.mockReset();
  connection.probeDevice.mockResolvedValue({
    ok: true,
    probe: { mac: deviceInfo.mac, id: deviceId, info: deviceInfo },
  });
  mounted = false;
  localStorage.setItem('vanling.devices', JSON.stringify([makeEntry()]));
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

// resetModules re-imports the whole app per test; under parallel suite load the first import can pass 5 s.
describe('console entry', { timeout: 15_000 }, () => {
  it('adds devices from storage with the verified id and connects them', async () => {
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
    expect(taskCount?.textContent).toContain('1');
    expect(taskCount?.classList.contains('is-empty')).toBe(false);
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

    fireEvent.click(screen.getByRole('button', { name: /Device status/ }));
    fireEvent.click(
      await screen.findByRole('button', { name: 'Open device list' }),
    );
    await waitFor(() => expect(document.querySelector('.device-list')).toBeTruthy());
    expect(JSON.parse(localStorage.getItem('vanling.device-view') ?? '{}').view).toBe('list');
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

  it('collapses the desktop sidebar from the topbar and persists the choice', async () => {
    vi.stubEnv('VITE_WEB_SIM', '');
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    await act(async () => {
      await import('../src/main');
    });
    mounted = true;

    await waitFor(() => expect(document.querySelector('.device-card-main')).toBeTruthy());
    const collapse = screen.getByRole('button', { name: 'Collapse sidebar' });
    expect(collapse.getAttribute('aria-expanded')).toBe('true');
    fireEvent.click(collapse);
    expect(document.querySelector('.deck-shell')?.className).toContain('sidebar-collapsed');
    expect(localStorage.getItem('vanling.sidebar-collapsed')).toBe('true');
    const expand = screen.getByRole('button', { name: 'Expand sidebar' });
    expect(expand.getAttribute('aria-expanded')).toBe('false');
    expect(errors).not.toHaveBeenCalled();
  });

  it('shows a compact device header and a summary overview without history charts', async () => {
    vi.stubEnv('VITE_WEB_SIM', '');
    const entry = makeEntry({ addresses: ['http://192.168.1.20', 'http://vanling.local'] });
    localStorage.setItem('vanling.devices', JSON.stringify([entry]));
    window.history.replaceState(
      null,
      '',
      `/#/device/${encodeURIComponent(entry.id)}/overview`,
    );
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    await act(async () => {
      await import('../src/main');
    });
    mounted = true;

    await waitFor(() => expect(document.querySelector('.device-header')).toBeTruthy());
    const header = document.querySelector('.device-header')!;
    expect(header.querySelector('h1')?.textContent).toBe('vanling');
    expect(header.textContent).toContain('online');
    expect(header.textContent).toContain('esp32c6');
    expect(header.textContent).toContain('test');
    expect(header.textContent).toContain('192.168.1.20');
    expect(header.textContent).not.toContain(entry.id);
    expect(header.textContent).not.toContain(entry.mac);
    expect(header.querySelector('.device-header-id')).toBeNull();
    expect(header.querySelector('.device-header-mac')).toBeNull();
    expect(connection.instances[0]?.expectedId).toBe(entry.id);

    await waitFor(() => expect(document.querySelector('.device-overview')).toBeTruthy());
    expect(document.querySelector('.overview-summary')).toBeTruthy();
    expect(document.querySelector('.overview-modules')).toBeTruthy();
    expect(document.querySelector('.health-panel')).toBeNull();
    expect(document.querySelector('.chart-panel')).toBeNull();
    expect(screen.queryByText('Identity')).toBeNull();
    expect(errors).not.toHaveBeenCalled();
  });

  it('discards an old address-only route and renders the device list', async () => {
    vi.stubEnv('VITE_WEB_SIM', '');
    window.history.replaceState(null, '', `/#/device/${encodeURIComponent('http://192.168.1.20')}/overview`);
    await act(async () => {
      await import('../src/main');
    });
    mounted = true;

    await waitFor(() => expect(document.querySelector('.device-card-main')).toBeTruthy());
    expect(document.querySelector('.device-header')).toBeNull();
  });

  it('ignores a legacy device key instead of silently adding a device', async () => {
    vi.stubEnv('VITE_WEB_SIM', '');
    localStorage.removeItem('vanling.devices');
    localStorage.setItem('vanling.device-key', 'ABCD2345');
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    await act(async () => {
      await import('../src/main');
    });
    mounted = true;

    await waitFor(() => expect(document.querySelector('.topbar')).toBeTruthy());
    expect(document.querySelector('.device-card-main')).toBeNull();
    expect(JSON.parse(localStorage.getItem('vanling.devices') ?? '[]')).toHaveLength(0);
    expect(connection.instances).toHaveLength(0);
    expect(errors).not.toHaveBeenCalled();
  });

  it('skips the same-origin hello probe for real-device debugging in dev', async () => {
    vi.stubEnv('VITE_WEB_SIM', '');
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

  it('adds the same-origin device only after the key gate probes its MAC', async () => {
    localStorage.removeItem('vanling.devices');
    window.history.replaceState(null, '', '/');
    const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
    connection.probeDevice.mockResolvedValueOnce({
      ok: true,
      probe: { mac: deviceInfo.mac, id: deviceId, info: deviceInfo },
    });
    await act(async () => {
      await import('../src/main');
    });
    mounted = true;

    await waitFor(() => expect(document.querySelector('.landing-card')).toBeTruthy());
    const input = document.querySelector('.landing-card input[placeholder]') as HTMLInputElement;
    fireEvent.change(input, { target: { value: 'ABCD2345' } });
    fireEvent.click(screen.getByRole('button', { name: 'Connect' }));
    await waitFor(() => expect(document.querySelector('.device-header')).toBeTruthy());
    expect(connection.probeDevice).toHaveBeenCalledWith('http://localhost:3000', 'ABCD2345');
    expect(JSON.parse(localStorage.getItem('vanling.devices') ?? '[]')[0]).toMatchObject({
      id: deviceId,
      mac: deviceInfo.mac,
    });
    expect(errors).not.toHaveBeenCalled();
  });
});
