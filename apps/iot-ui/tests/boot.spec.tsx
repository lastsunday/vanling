import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, screen } from '@testing-library/react';

const api = vi.hoisted(() => ({
  hello: vi.fn(),
  fetchState: vi.fn(),
  getDeviceKey: vi.fn(),
  connect: vi.fn(),
  sendMedia: vi.fn(),
}));

vi.mock('../src/api', () => ({
  hello: api.hello,
  fetchState: api.fetchState,
  getDeviceKey: api.getDeviceKey,
  setDeviceKey: vi.fn(),
  fetchScan: vi.fn(),
  openSession: vi.fn(),
  sendAction: vi.fn(),
  fetchCert: vi.fn(async () => ({ fingerprint: '', names: [] })),
  Unauthorized: class Unauthorized extends Error {},
  Unavailable: class Unavailable extends Error {},
  ApiError: class ApiError extends Error {},
  DeviceStream: class DeviceStream {
    private readonly opened: () => void;
    constructor(
      _key: string,
      _onState: unknown,
      onOpen: () => void,
    ) {
      this.opened = onOpen;
    }
    connect() {
      api.connect();
      this.opened();
    }
    close() {}
    onBinary() {
      return () => {};
    }
    onVideoBinary() {
      return () => {};
    }
    openVideo() {}
    closeVideo() {}
    flushSpeaker() {}
    send() {
      return true;
    }
    sendMedia(options: unknown) {
      api.sendMedia(options);
      return true;
    }
    subscribe() {}
  },
}));

const info = {
  name: 'vanling',
  mac: 'AA:BB:CC:DD:EE:FF',
  setup: false,
  key: true,
  heap: 1_024,
  heapTotal: 2_048,
  chip: 'esp32c6',
  fw: 'test',
};

const state = {
  page: { code: 0, name: 'home' },
  link: {
    phase: 3,
    error: 0,
    ssid: 'lab',
    address: '192.168.1.20',
    mac: 'AA:BB:CC:DD:EE:FF',
    saved: true,
    setup: false,
    channel: 6,
    rssi: -55,
    secured: true,
  },
  roles: [1, 2],
  backed: 2 | 4 | 8,
  lights: [],
  backlight: 50,
  glow: { scope: 0, pattern: 0, period: 1_000, hue: 0, peak: 0 },
  audio: 0,
  playback: 0,
  volume: 60,
  muted: false,
  dropped: 0,
  health: { heapFree: 1_024, heapMin: 1_024, clock: 0, uptime: 1, served: 1 },
  input: { down: false, x: 0, y: 0 },
  motion: { accel: [0, 0, 0], gyro: [0, 0, 0], valid: false },
  level: 0,
};

beforeEach(() => {
  vi.resetModules();
  api.hello.mockReset();
  api.fetchState.mockReset();
  api.getDeviceKey.mockReset();
  api.connect.mockReset();
  api.sendMedia.mockReset();
  document.body.innerHTML = '<div id="root"></div>';
  window.history.replaceState(null, '', '/');
});

describe('the console entry', () => {
  it('boots to the key gate without a stored key', async () => {
    api.getDeviceKey.mockReturnValue(null);
    api.hello.mockResolvedValue(info);

    await import('../src/main');

    expect(await screen.findByRole('heading', { name: 'Device key' })).toBeTruthy();
  });

  it('boots to the tabs with a stored key', async () => {
    api.getDeviceKey.mockReturnValue('ABCD2345');
    api.hello.mockResolvedValue(info);
    api.fetchState.mockReturnValue(new Promise(() => {}));

    await import('../src/main');

    for (const name of ['Overview', 'Display', 'RGB', 'Network', 'System']) {
      expect(await screen.findByRole('tab', { name })).toBeTruthy();
    }
  });

  it('does not send media commands merely by booting or switching tabs', async () => {
    api.getDeviceKey.mockReturnValue('ABCD2345');
    api.hello.mockResolvedValue(info);
    api.fetchState.mockResolvedValue(state);

    await import('../src/main');

    const media = await screen.findByRole('tab', { name: 'Media' });
    expect(api.connect).toHaveBeenCalled();
    expect(api.sendMedia).not.toHaveBeenCalled();
    fireEvent.click(media);
    fireEvent.click(screen.getByRole('tab', { name: 'System' }));
    expect(api.sendMedia).not.toHaveBeenCalled();
  });
});
