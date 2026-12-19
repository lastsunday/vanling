import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import type { DeviceInfo, DeviceState, Manifest } from '../src/schemas';

const api = vi.hoisted(() => ({
  hello: vi.fn(),
}));

const connection = vi.hoisted(() => ({
  instances: [] as Array<{
    address: string;
    key: string;
    fields: unknown;
    closed: boolean;
    sendMedia: unknown[];
    sendAction: unknown[];
  }>,
  state: null as DeviceState | null,
  manifest: null as Manifest | null,
  device: null as DeviceInfo | null,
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
      onState: (state: DeviceState) => void;
      onDevice: (device: DeviceInfo) => void;
      onManifest: (manifest: Manifest) => void;
      onError: (message: string) => void;
    };

    constructor(address: string, key: string, callbacks: (typeof this.callbacks)) {
      this.callbacks = callbacks;
      this.record = {
        address,
        key,
        fields: null,
        closed: false,
        sendMedia: [],
        sendAction: [],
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
        if (connection.device) {
          this.callbacks.onDevice(connection.device);
        }
        if (connection.manifest) {
          this.callbacks.onManifest(connection.manifest);
        }
        if (connection.state) {
          this.callbacks.onState(connection.state);
        }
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
    sendAction(action: unknown) {
      this.record.sendAction.push(action);
      return true;
    }
    sendMedia(options: unknown) {
      this.record.sendMedia.push(options);
      return true;
    }
    subscribeFields(fields: unknown) {
      this.record.fields = fields;
      return true;
    }
  },
}));

const info: DeviceInfo = {
  name: 'vanling',
  mac: 'AA:BB:CC:DD:EE:FF',
  setup: false,
  fw: 'test',
  chip: 'esp32c6',
  heap: 1_024,
  heapTotal: 2_048,
};

const state: DeviceState = {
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
  backed: 1 | 2 | 4 | 8 | 16,
  lights: [
    { mode: 2, brightness: 60, hue: 120, effect: 0, period: 3_000 },
    { mode: 2, brightness: 60, hue: 120, effect: 0, period: 3_000 },
  ],
  backlight: 50,
  glow: { scope: 0, pattern: 0, period: 1_000, hue: 0, peak: 0 },
  audio: 0,
  playback: 0,
  volume: 60,
  muted: false,
  dropped: 0,
  health: { heapFree: 1_024, heapMin: 1_024, clock: 160, uptime: 1, served: 1 },
  input: { down: false, x: 0, y: 0 },
  motion: { accel: [0, 0, 1_000], gyro: [0, 0, 0], tilt: [10, -20, 30], valid: true },
  level: 0,
  recordings: [],
};

const manifest: Manifest = {
  api: '/api/v1/manifest',
  version: 1,
  modules: [
    { type: 'system', instance: 0, version: '1.0', fields: ['health', 'dropped', 'page'], groups: ['system'], actions: ['page', 'settings', 'cert'], assets: [] },
    { type: 'network', instance: 0, version: '1.0', fields: ['link'], groups: ['network'], actions: ['network', 'cert'], assets: [] },
    { type: 'display', instance: 0, version: '1.0', fields: ['page', 'roles'], groups: ['display'], actions: ['page'], assets: [] },
    { type: 'lights', instance: 0, version: '1.0', fields: ['roles', 'lights', 'backlight', 'glow'], groups: ['rgb'], actions: ['light', 'lighting', 'lamp', 'glow'], assets: [] },
    { type: 'motion', instance: 0, version: '1.0', fields: ['motion'], groups: ['state'], actions: [], assets: [] },
    { type: 'audio', instance: 0, version: '1.0', fields: ['audio', 'level'], groups: ['media'], actions: ['audio'], assets: [] },
    { type: 'playback', instance: 0, version: '1.0', fields: ['playback', 'muted', 'volume'], groups: ['media'], actions: ['playback', 'media'], assets: [] },
    { type: 'camera', instance: 0, version: '1.0', fields: ['backed'], groups: ['media'], actions: ['media'], assets: ['/ws/video'] },
  ],
};

const openDeviceConsole = async () => {
  fireEvent.click(screen.getByRole('button', { name: /^More actions/ }));
  fireEvent.click(await screen.findByText('Open full page'));
  await waitFor(() => expect(document.querySelector('.device-page')).toBeTruthy(), {
    timeout: 4_000,
  });
};

const sideNavItem = (label: string) => {
  const item = [...document.querySelectorAll<HTMLElement>('.side-navlink')].find((element) =>
    element.textContent?.includes(label),
  );
  if (!item) {
    throw new Error(`no sidebar item labelled ${label}`);
  }
  return item;
};

beforeEach(() => {
  vi.resetModules();
  vi.stubGlobal('BroadcastChannel', undefined);
  localStorage.clear();
  document.body.innerHTML = '<div id="root"></div>';
  window.history.replaceState(null, '', '/');
  api.hello.mockReset();
  connection.instances = [];
  connection.state = state;
  connection.manifest = manifest;
  connection.device = info;
});

afterEach(async () => {
  const main = await import('../src/main');
  main.root.unmount();
  const hub = await import('../src/hub');
  hub.closeAllSessions();
  const feedback = await import('../src/feedback');
  feedback.clearFeedback();
  vi.useRealTimers();
});

describe('the console entry', () => {
  it('boots to the key gate without a stored key', async () => {
    api.hello.mockResolvedValue(info);

    await import('../src/main');

    expect(await screen.findByRole('heading', { name: 'Device key' })).toBeTruthy();
  });

  it('boots to the device list and opens the device modules with the stored key', async () => {
    localStorage.setItem('vanling.device-key', 'ABCD2345');
    api.hello.mockResolvedValue(info);

    await import('../src/main');

    await waitFor(() => expect(document.querySelector('.device-card-main')).toBeTruthy());
    expect(screen.getByText('Control Center')).toBeTruthy();
    expect(document.querySelector('.devices-view .view-title')).toBeNull();
    expect(screen.queryByText(/Each card owns/)).toBeNull();
    expect(document.querySelector('.device-add-fab')).toBeTruthy();
    expect(connection.instances).toHaveLength(1);
    expect(connection.instances[0]?.address).toBe(window.location.origin);
    expect(connection.instances[0]?.key).toBe('ABCD2345');

    fireEvent.keyDown(window, { key: 'k', metaKey: true });
    expect(await screen.findByLabelText('Search devices, pages or actions…')).toBeTruthy();
    fireEvent.keyDown(window, { key: 'k', metaKey: true });
    await waitFor(() =>
      expect(screen.queryByLabelText('Search devices, pages or actions…')).toBeNull(),
    );

    await openDeviceConsole();

    for (const name of ['Overview', 'Attitude', 'Display', 'Lighting', 'Network', 'System']) {
      await waitFor(() => expect(sideNavItem(name)).toBeTruthy());
    }
    expect(
      [...document.querySelectorAll<HTMLElement>('.side-navlink')].some((item) =>
        ['Audio', 'Camera'].includes(item.textContent?.trim() ?? ''),
      ),
    ).toBe(false);
    const groups = [...document.querySelectorAll<HTMLElement>('.side-group-label')].map(
      (label) => label.textContent?.trim(),
    );
    expect(groups).toEqual(['Overview', 'Sense', 'Control', 'Link', 'System']);
    await waitFor(() => expect(document.body.textContent).toContain('lab'));
  });

  it('does not send media commands merely by booting or switching modules', async () => {
    localStorage.setItem('vanling.device-key', 'ABCD2345');
    api.hello.mockResolvedValue(info);

    await import('../src/main');

    await waitFor(() => expect(document.querySelector('.device-card-main')).toBeTruthy());
    await openDeviceConsole();

    expect(connection.instances).toHaveLength(1);
    expect(connection.instances[0]?.sendMedia).toHaveLength(0);
    expect(document.querySelector('.media-tabs')).toBeNull();

    fireEvent.click(sideNavItem('Attitude'));
    expect(await screen.findByText('Six axes')).toBeTruthy();
    expect(document.querySelector('.media-tabs')).toBeNull();
    fireEvent.click(sideNavItem('System'));
    expect(await screen.findByText('Firmware')).toBeTruthy();
    expect(document.querySelector('.deck-main .mantine-SegmentedControl-root')).toBeNull();
    expect(document.querySelectorAll('.mantine-AppShell-navbar .mantine-SegmentedControl-root')).toHaveLength(1);

    expect(connection.instances[0]?.sendMedia).toHaveLength(0);
  });

  it('draws the board triad with Y down and the USB connector on the right end', async () => {
    localStorage.setItem('vanling.device-key', 'ABCD2345');
    api.hello.mockResolvedValue(info);
    connection.state = {
      ...state,
      motion: { accel: [26, 52, 1_016], gyro: [0, 0, 0], tilt: [29, 15, 0], valid: true },
    };

    await import('../src/main');

    await waitFor(() => expect(document.querySelector('.device-card-main')).toBeTruthy());
    await openDeviceConsole();
    fireEvent.click(sideNavItem('Attitude'));

    await waitFor(() => expect(document.querySelector('.attitude-scene')).toBeTruthy());
    expect(document.querySelector('.attitude-usb')?.parentElement?.className).toContain(
      'attitude-right',
    );
    expect(document.querySelector('.attitude-top .attitude-usb')).toBeNull();
    expect(document.querySelector('.attitude-stage')?.getAttribute('style')).toContain('matrix3d(');
    const bodyLines = [...document.querySelectorAll<SVGLineElement>('.attitude-axis-body')];
    expect(bodyLines).toHaveLength(3);
    expect(Number(bodyLines[0]?.getAttribute('x2'))).toBeGreaterThan(120);
    expect(Number(bodyLines[1]?.getAttribute('y2'))).toBeGreaterThan(80);
  });

  it('normalizes retired media hashes onto the overview pane', async () => {
    localStorage.setItem('vanling.device-key', 'ABCD2345');
    api.hello.mockResolvedValue(info);
    window.history.replaceState(
      null,
      '',
      `/#/device/${encodeURIComponent(window.location.origin)}/playback`,
    );

    await import('../src/main');

    await waitFor(() => expect(document.querySelector('.device-workspace')).toBeTruthy());
    const overview = screen.getByRole('tab', { name: 'Overview & controls' });
    expect(overview.getAttribute('aria-selected')).toBe('true');
    expect(screen.queryByRole('tab', { name: 'Media' })).toBeNull();
    expect(document.querySelector('.media-tabs')).toBeNull();
    await waitFor(() => expect(document.querySelector('.device-overview')).toBeTruthy());
  });

  it('runs playback prompt and mute from the merged media playback card section', async () => {
    localStorage.setItem('vanling.device-key', 'ABCD2345');
    api.hello.mockResolvedValue(info);
    connection.state = { ...state, muted: false };

    await import('../src/main');

    await waitFor(() => expect(document.querySelector('.device-card-main')).toBeTruthy());
    fireEvent.click(screen.getByRole('button', { name: 'Media playback' }));
    expect(await screen.findByText('Local audio')).toBeTruthy();
    expect(screen.getByText('File playback')).toBeTruthy();
    expect(screen.getByText('Device speaker')).toBeTruthy();
    expect(document.querySelector('.media-tabs')).toBeNull();

    fireEvent.click(await screen.findByRole('button', { name: 'Play a prompt tone' }));
    fireEvent.click(screen.getByRole('button', { name: 'Mute' }));

    await waitFor(() =>
      expect(connection.instances[0]?.sendAction).toEqual([
        { op: 'playback', action: 'next' },
        { op: 'playback', action: 'mute', muted: true },
      ]),
    );
  });

  it('falls back to generic panels for an unknown manifest version without failing', async () => {
    localStorage.setItem('vanling.device-key', 'ABCD2345');
    api.hello.mockResolvedValue(info);
    connection.manifest = { ...manifest, version: 9 };

    await import('../src/main');

    await waitFor(() => expect(document.querySelector('.device-card-main')).toBeTruthy());
    await openDeviceConsole();

    expect((await screen.findAllByText('Unsupported manifest version v9')).length).toBeGreaterThan(0);
    expect(screen.getAllByText('generic fallback').length).toBeGreaterThan(0);
  });

  it('opens card sections, pins them in place and routes to the full console', async () => {
    localStorage.setItem('vanling.device-key', 'ABCD2345');
    api.hello.mockResolvedValue(info);
    connection.state = { ...state, playback: 1, muted: false };

    await import('../src/main');

    await waitFor(() => expect(document.querySelector('.device-card-main')).toBeTruthy());
    const card = document.querySelector<HTMLElement>(`.device-card[data-address="${window.location.origin}"]`)!;
    expect(card.getAttribute('data-size')).toBe('half');
    expect(card.className).toContain('size-half');

    fireEvent.click(screen.getByRole('button', { name: 'Quick controls' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Mute' }));
    await waitFor(() =>
      expect(connection.instances[0]?.sendAction.at(-1)).toEqual({
        op: 'playback',
        action: 'mute',
        muted: true,
      }),
    );
    await waitFor(() =>
      expect(document.querySelector('.device-card-actions .command-feedback-slot')?.textContent).toContain('sent'),
    );

    fireEvent.click(screen.getByRole('button', { name: '1 active tasks' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Stop' }));
    await waitFor(() =>
      expect(document.querySelector('.device-card-actions .command-feedback-slot')?.textContent).toContain('stopped'),
    );
    expect(connection.instances[0]?.sendAction.at(-1)).toEqual({
      op: 'playback',
      action: 'mute',
      muted: true,
    });

    fireEvent.click(screen.getByRole('button', { name: 'Quick controls' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Lights off' }));
    await waitFor(() =>
      expect(document.querySelector('.device-card-actions .command-feedback-slot')?.textContent).toContain('sent'),
    );
    const actions = connection.instances[0]?.sendAction ?? [];
    expect(actions).toContainEqual(expect.objectContaining({ op: 'glow', scope: 0 }));
    expect(actions).toContainEqual(
      expect.objectContaining({ op: 'lamp', instance: 1, mode: 'off', brightness: 60 }),
    );

    fireEvent.click(screen.getByRole('button', { name: 'Capture & mic' }));
    const temp = await waitFor(() => {
      const element = card.querySelector<HTMLElement>('.card-section-temp[data-section-id="media-capture"]');
      expect(element).toBeTruthy();
      return element!;
    });
    await waitFor(() => expect(temp.textContent).toContain('Hear the device microphone'));
    fireEvent.click(screen.getByRole('button', { name: 'Pin Capture & mic' }));
    await waitFor(() =>
      expect(card.querySelector('.card-section-pinned[data-section-id="media-capture"]')).toBeTruthy(),
    );
    expect(card.querySelector('.card-section-temp')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Display & glow' }));
    await waitFor(() =>
      expect(card.querySelector('.card-section-temp[data-section-id="display-screen"]')).toBeTruthy(),
    );
    expect(card.querySelector('.card-section-pinned[data-section-id="media-capture"]')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Capture & mic' }));
    await waitFor(() => expect(card.querySelector('.card-section-temp')).toBeNull());
    expect(card.querySelectorAll('.card-section-pinned[data-section-id="media-capture"]')).toHaveLength(1);
    expect(card.querySelector('.card-section-pinned[data-section-id="media-capture"]')?.className).toContain(
      'is-active',
    );
    const stored = JSON.parse(localStorage.getItem('vanling.card-sections') ?? '{}') as Record<
      string,
      { pinned: string[] }
    >;
    expect(stored[window.location.origin]?.pinned).toEqual(['media-capture']);

    expect(document.querySelector('.workspace-drawer')).toBeNull();
    expect(document.querySelector('.workspace-modal')).toBeNull();
    expect(card.querySelector('.device-workspace')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'More actions vanling' }));
    fireEvent.click(await screen.findByText('Open full page'));
    await waitFor(() => expect(document.querySelector('.device-page')).toBeTruthy());
    expect(window.location.hash).toContain('/overview');
    expect(localStorage.getItem('vanling.device-expanded')).toBeNull();
  });

  it('hides all sections from the card bar, persists it and reveals on icon click', async () => {
    localStorage.setItem('vanling.device-key', 'ABCD2345');
    api.hello.mockResolvedValue(info);

    await import('../src/main');

    await waitFor(() => expect(document.querySelector('.device-card-main')).toBeTruthy());
    const card = document.querySelector<HTMLElement>(`.device-card[data-address="${window.location.origin}"]`)!;
    fireEvent.click(screen.getByRole('button', { name: 'Capture & mic' }));
    await waitFor(() =>
      expect(card.querySelector('.card-section-temp[data-section-id="media-capture"]')).toBeTruthy(),
    );
    fireEvent.click(screen.getByRole('button', { name: 'Pin Capture & mic' }));
    await waitFor(() =>
      expect(card.querySelector('.card-section-pinned[data-section-id="media-capture"]')).toBeTruthy(),
    );
    fireEvent.click(screen.getByRole('button', { name: 'Attitude' }));
    await waitFor(() =>
      expect(card.querySelector('.card-section-temp[data-section-id="attitude"]')).toBeTruthy(),
    );
    await waitFor(() =>
      expect(card.querySelector('.card-section-temp .attitude-section-grid .attitude-scene')).toBeTruthy(),
    );
    expect(card.textContent).toContain('Touch');

    fireEvent.click(screen.getByRole('button', { name: 'Hide all sections' }));
    await waitFor(() => {
      expect(card.querySelector('.card-section-temp')).toBeNull();
      expect(card.querySelector('.card-section-pinned')).toBeNull();
    });
    expect(card.querySelector('.card-section-bar')).toBeTruthy();
    expect(card.querySelectorAll('.card-section-icon[data-section]').length).toBeGreaterThan(0);
    const stored = () =>
      JSON.parse(localStorage.getItem('vanling.card-sections') ?? '{}') as Record<
        string,
        { pinned: string[]; hidden: boolean }
      >;
    expect(stored()[window.location.origin]?.hidden).toBe(true);

    fireEvent.click(screen.getByRole('button', { name: 'Display & glow' }));
    await waitFor(() =>
      expect(card.querySelector('.card-section-temp[data-section-id="display-screen"]')?.textContent)
        .toContain('Screen backlight'),
    );
    expect(stored()[window.location.origin]?.hidden).toBe(false);
    expect(card.querySelector('.card-section-pinned[data-section-id="media-capture"]')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Hide all sections' }));
    await waitFor(() => expect(card.querySelector('.card-section-pinned')).toBeNull());
    const attitudeIcon = within(card.querySelector<HTMLElement>('.card-section-bar')!).getByRole(
      'button',
      { name: 'Attitude' },
    );
    fireEvent.pointerDown(attitudeIcon, { pointerType: 'mouse', button: 0 });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 550));
    });
    fireEvent.pointerUp(attitudeIcon, { pointerType: 'mouse', button: 0 });
    fireEvent.click(attitudeIcon);
    await waitFor(() =>
      expect(card.querySelector('.card-section-pinned[data-section-id="attitude"]')).toBeTruthy(),
    );
    expect(stored()[window.location.origin]?.hidden).toBe(false);
  });

  it('migrates legacy card section prefs and hides pinned content without losing order', async () => {
    localStorage.setItem('vanling.device-key', 'ABCD2345');
    localStorage.setItem(
      'vanling.card-sections',
      JSON.stringify({
        [window.location.origin]: {
          pinned: [
            'media-file',
            'media-speaker',
            'media-local',
            'display-backlight',
            'media-advanced',
            'media-capture',
          ],
          collapsed: ['attitude-motion', 'attitude-input', 'media-file'],
          hidden: true,
        },
      }),
    );
    api.hello.mockResolvedValue(info);

    await import('../src/main');

    await waitFor(() => expect(document.querySelector('.device-card-main')).toBeTruthy());
    const card = document.querySelector<HTMLElement>(`.device-card[data-address="${window.location.origin}"]`)!;
    expect(card.querySelector('.card-section-pinned')).toBeNull();
    const bar = card.querySelector<HTMLElement>('.card-section-bar')!;
    expect(within(bar).getByRole('button', { name: 'Show all sections' }).getAttribute('aria-pressed')).toBe('true');
    fireEvent.click(within(bar).getByRole('button', { name: 'Show all sections' }));
    const pinned = await waitFor(() => {
      const nodes = [...card.querySelectorAll<HTMLElement>('.card-section-pinned')];
      expect(nodes.length).toBe(3);
      return nodes;
    });
    expect(pinned.map((node) => node.dataset.sectionId)).toEqual([
      'media-playback',
      'display-screen',
      'media-capture',
    ]);
    const stored = JSON.parse(localStorage.getItem('vanling.card-sections') ?? '{}') as Record<
      string,
      { pinned: string[]; collapsed: string[]; hidden: boolean }
    >;
    expect(stored[window.location.origin]?.hidden).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: 'More actions vanling' }));
    fireEvent.click(await screen.findByText('Compact'));
    await waitFor(() => expect(card.getAttribute('data-size')).toBe('compact'));
    const storedAgain = JSON.parse(localStorage.getItem('vanling.card-sections') ?? '{}') as Record<
      string,
      { pinned: string[]; collapsed: string[] }
    >;
    expect(storedAgain[window.location.origin]?.pinned).toEqual([
      'media-playback',
      'display-screen',
      'media-capture',
    ]);
    expect(storedAgain[window.location.origin]?.collapsed).toEqual([
      'attitude',
      'media-playback',
    ]);
  });

  it('hides edit and remove behind the card menu without leaving the list', async () => {
    localStorage.setItem('vanling.device-key', 'ABCD2345');
    api.hello.mockResolvedValue(info);

    await import('../src/main');

    await waitFor(() => expect(document.querySelector('.device-card-main')).toBeTruthy());
    const fab = document.querySelector<HTMLButtonElement>('.device-add-fab');
    expect(fab?.getAttribute('aria-label')).toBe('Add device');

    fireEvent.click(screen.getByRole('button', { name: 'More actions vanling' }));
    fireEvent.click(await screen.findByText('Edit device'));
    const label = await screen.findByLabelText('Label (optional)');
    fireEvent.change(label, { target: { value: 'Lab S3' } });
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }));

    await waitFor(() =>
      expect(document.querySelector('.device-card-name')?.textContent).toBe('Lab S3'),
    );
    expect(document.querySelector('.device-page')).toBeNull();
    expect(window.location.hash).toBe('');
    await waitFor(() => expect(screen.queryByLabelText('Label (optional)')).toBeNull());

    fireEvent.click(screen.getByRole('button', { name: 'More actions Lab S3' }));
    fireEvent.click(await screen.findByText('Remove device'));
    await waitFor(() => expect(screen.getByRole('heading', { name: 'Device key' })).toBeTruthy());
    expect(document.querySelector('.device-card')).toBeNull();
    expect(document.querySelector('.device-add-fab')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Browse the console first' }));
    await waitFor(() => expect(screen.getByText('Waiting for the first device')).toBeTruthy());
    expect(document.querySelector('.device-add-fab')).toBeNull();
    expect(document.querySelector('.empty-state button')?.textContent).toBe('Add device');
  });

  it('reorders cards by dragging the handle and from the card menu', async () => {
    const origin = window.location.origin;
    const second = 'http://192.168.1.21';
    localStorage.setItem(
      'vanling.devices',
      JSON.stringify([
        { address: origin, key: 'ABCD2345', addedAt: 1, label: 'Alpha' },
        { address: second, key: 'WXYZ2345', addedAt: 2, label: 'Beta' },
      ]),
    );
    api.hello.mockResolvedValue(info);

    await import('../src/main');

    await waitFor(() => expect(document.querySelectorAll('.device-card')).toHaveLength(2));
    const card = (address: string) =>
      document.querySelector<HTMLElement>(`.device-card[data-address="${address}"]`)!;
    const order = () =>
      [...document.querySelectorAll<HTMLElement>('.device-card')].map(
        (element) => element.dataset.address,
      );
    expect(order()).toEqual([origin, second]);

    const payload = new Map<string, string>();
    const dataTransfer = {
      effectAllowed: 'all',
      dropEffect: 'none',
      setData: (type: string, value: string) => {
        payload.set(type, value);
      },
      getData: (type: string) => payload.get(type) ?? '',
    };
    const handle = card(second).querySelector<HTMLButtonElement>('.device-card-handle')!;
    fireEvent.dragStart(handle, { dataTransfer });
    fireEvent.dragOver(card(origin), { dataTransfer });
    expect(card(origin).className).toContain('drop-target');
    fireEvent.drop(card(origin), { dataTransfer });

    await waitFor(() => expect(order()).toEqual([second, origin]));
    const stored = JSON.parse(localStorage.getItem('vanling.devices') ?? '[]') as Array<{
      address: string;
    }>;
    expect(stored.map((entry) => entry.address)).toEqual([second, origin]);

    fireEvent.click(screen.getByRole('button', { name: 'More actions Alpha' }));
    fireEvent.click(await screen.findByText('Move earlier'));
    await waitFor(() => expect(order()).toEqual([origin, second]));
  });
});
