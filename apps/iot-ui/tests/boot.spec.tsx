import { beforeEach, describe, expect, it, vi } from 'vitest';
import { screen } from '@testing-library/react';

const api = vi.hoisted(() => ({
  hello: vi.fn(),
  fetchState: vi.fn(),
  getDeviceKey: vi.fn(),
}));

vi.mock('../src/api', () => ({
  hello: api.hello,
  fetchState: api.fetchState,
  getDeviceKey: api.getDeviceKey,
  setDeviceKey: vi.fn(),
  fetchScan: vi.fn(),
  openSession: vi.fn(),
  sendAction: vi.fn(),
  Unauthorized: class Unauthorized extends Error {},
  Unavailable: class Unavailable extends Error {},
  ApiError: class ApiError extends Error {},
  DeviceStream: class DeviceStream {
    connect() {}
    close() {}
    onBinary() {}
    send() {
      return true;
    }
    sendMedia() {}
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

beforeEach(() => {
  vi.resetModules();
  api.hello.mockReset();
  api.fetchState.mockReset();
  api.getDeviceKey.mockReset();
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
});
