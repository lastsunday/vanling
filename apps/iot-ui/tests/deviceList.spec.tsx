import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { DeviceList } from '../src/components/DeviceList';
import { droppedRecently, resetDroppedTracking } from '../src/deviceHealth';
import type { DeviceEntry } from '../src/devices';
import { clearFeedback } from '../src/feedback';
import type { DeviceListColumn } from '../src/layout';
import type { DeviceSnapshot } from '../src/session';
import type { DeviceState } from '../src/schemas';
import { deviceIdFromMac } from '../src/identity';
import { info, makeEntry, manifest, state } from './fixtures';

const host = vi.hoisted(() => ({
  sessions: new Map<string, unknown>(),
  controllers: new Map<
    string,
    {
      id: string;
      subscribe: () => () => void;
      getSnapshot: () => Record<string, unknown>;
      stopAllTasks: ReturnType<typeof vi.fn>;
      setDeviceVideo: ReturnType<typeof vi.fn>;
      setPlayVolume: ReturnType<typeof vi.fn>;
      startRecording: ReturnType<typeof vi.fn>;
      stopRecording: ReturnType<typeof vi.fn>;
    }
  >(),
  tasks: new Map<string, string[]>(),
}));

vi.mock('../src/hub', () => ({
  sessionFor: (entry: DeviceEntry) => host.sessions.get(entry.id),
}));

vi.mock('../src/mediaController', () => ({
  mediaControllerFor: (session: { id: string }) => host.controllers.get(session.id),
  activeMediaTasks: (
    media: { id: string; filePlaying?: boolean; filePreparing?: boolean },
    source: unknown,
  ) => {
    if (!source) {
      return [];
    }
    const tasks = [...(host.tasks.get(media.id) ?? [])];
    if (media.filePlaying || media.filePreparing) {
      tasks.push('file');
    }
    return tasks;
  },
  useMediaController: () => ({ stopTask: vi.fn(), stopFile: vi.fn() }),
  useMediaSnapshot: () => ({
    revision: 0,
    connected: false,
    listening: false,
    talking: false,
    deviceVideo: false,
    remote: false,
    videoTier: 'medium',
      remoteTier: 'medium',
    fileName: null,
    filePlaying: false,
    filePreparing: false,
    filePosition: 0,
    fileTotal: 0,
    fileElapsed: 0,
    file: null,
  }),
  consumeDownloadedRecording: vi.fn(),
}));

vi.mock('../src/components/DeviceWorkspace', () => ({
  DeviceWorkspace: ({ entry }: { entry: DeviceEntry }) => (
    <div data-testid="workspace-mock" data-entry={entry.id} />
  ),
}));

vi.mock('../src/components/workspace/DisplayPanel', () => ({
  default: () => null,
  DisplaySectionContent: ({
    section,
    online,
    send,
  }: {
    section: string;
    online?: boolean;
    send: (action: unknown) => unknown;
  }) => (
    <div
      data-testid="display-panel-mock"
      data-section={section}
      data-online={String(online)}
    >
      <button
        type="button"
        onClick={() => send({ op: 'lighting', control: 7, pct: 50 })}
      >
        Mock display action
      </button>
    </div>
  ),
}));

vi.mock('../src/components/workspace/AttitudePanel', () => ({
  default: () => <div data-testid="attitude-panel-mock" />,
}));

vi.mock('../src/components/workspace/MediaPanel', () => ({
  MediaSectionContent: ({
    section,
    online,
    controller,
    localDisabled,
    send,
  }: {
    section: string;
    online?: boolean;
    controller?: {
      setDeviceVideo: (next: boolean) => void;
      setPlayVolume: (percent: number) => void;
    };
    localDisabled?: boolean;
    send: (action: unknown) => unknown;
  }) => (
    <div
      data-testid="media-panel-mock"
      data-section={section}
      data-online={String(online)}
      data-has-controller={String(Boolean(controller))}
      data-local-disabled={String(Boolean(localDisabled))}
    >
      <button
        type="button"
        onClick={() => send({ op: 'playback', action: 'play', sound: 0 })}
      >
        Mock media action
      </button>
      <button
        type="button"
        onClick={() => controller?.setDeviceVideo(true)}
      >
        Mock media controller action
      </button>
      <button
        type="button"
        onClick={() => controller?.setPlayVolume(55)}
      >
        Mock media parameter
      </button>
    </div>
  ),
}));

vi.mock('../src/components/workspace/SystemPanel', () => ({
  SystemSectionContent: ({ section }: { section: string }) => (
    <div data-testid="system-panel-mock" data-section={section} />
  ),
}));

const entryA = makeEntry({ label: 'Alpha', addedAt: 1 });
const entryB = makeEntry({
  mac: '11:22:33:44:55:66',
  label: 'Beta',
  addedAt: 2,
});

function snapshot(overrides: Partial<DeviceSnapshot> = {}): DeviceSnapshot {
  return {
    status: 'open',
    device: info,
    manifest: null,
    state,
    error: null,
    revision: 1,
    updatedAt: Date.now(),
    localPermission: null,
    serverPauseUntil: null,
    ...overrides,
  };
}

function install(
  entry: DeviceEntry,
  current: DeviceSnapshot,
  options: {
    sendAction?: ReturnType<typeof vi.fn>;
    media?: Record<string, unknown>;
  } = {},
) {
  const sendAction = options.sendAction ?? vi.fn(() => true);
  const session = {
    id: entry.id,
    getEntry: () => entry,
    getSnapshot: () => current,
    subscribe: () => () => {},
    setFields: vi.fn(),
    clearFields: vi.fn(),
    sendAction,
    sendMedia: vi.fn(() => true),
    disconnect: vi.fn(),
    reconnect: vi.fn(),
  };
  host.sessions.set(entry.id, session);
  host.controllers.set(entry.id, {
    id: entry.id,
    subscribe: () => () => {},
    getSnapshot: () => ({ id: entry.id, ...options.media }),
    stopAllTasks: vi.fn(() => 'stopped'),
    setDeviceVideo: vi.fn(),
    setPlayVolume: vi.fn(),
    startRecording: vi.fn(() => true),
    stopRecording: vi.fn(() => true),
  });
  host.tasks.set(entry.id, []);
  return session;
}

function renderList(
  entries: readonly DeviceEntry[],
  listColumns: readonly DeviceListColumn[] = [],
  handlers: Partial<{
    onToggleColumn: (column: DeviceListColumn) => void;
    onResetColumns: () => void;
    onEdit: (entry: DeviceEntry) => void;
    onRemove: (entry: DeviceEntry) => void;
  }> = {},
) {
  const onToggleColumn = handlers.onToggleColumn ? vi.fn(handlers.onToggleColumn) : vi.fn();
  const onResetColumns = handlers.onResetColumns ? vi.fn(handlers.onResetColumns) : vi.fn();
  const onEdit = handlers.onEdit ? vi.fn(handlers.onEdit) : vi.fn();
  const onRemove = handlers.onRemove ? vi.fn(handlers.onRemove) : vi.fn();
  const result = render(
    <MantineProvider env="test">
      <DeviceList
        entries={entries}
        listColumns={listColumns}
        onToggleColumn={onToggleColumn}
        onResetColumns={onResetColumns}
        onEdit={onEdit}
        onRemove={onRemove}
      />
    </MantineProvider>,
  );
  return { ...result, onToggleColumn, onResetColumns, onEdit, onRemove };
}

function rowIds(container: HTMLElement): string[] {
  return Array.from(container.querySelectorAll<HTMLElement>('.device-list-row')).map(
    (row) => row.dataset.id ?? '',
  );
}

function dialogTarget(dialog: HTMLElement, id: string): HTMLElement {
  return dialog.querySelector<HTMLElement>(`.device-feature-target[data-id="${id}"]`)!;
}

function setWide(matches: boolean) {
  window.matchMedia = vi.fn().mockImplementation((query: string) => ({
    matches: matches && query.includes('min-width'),
    media: query,
    onchange: null,
    addListener: vi.fn(),
    removeListener: vi.fn(),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    dispatchEvent: vi.fn(),
  }));
}

beforeEach(async () => {
  await import('../src/i18n');
  localStorage.clear();
  resetDroppedTracking();
  host.sessions.clear();
  host.controllers.clear();
  host.tasks.clear();
  setWide(false);
  install(entryA, snapshot());
  install(entryB, snapshot({ status: 'connecting', device: null, state: null }));
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  resetDroppedTracking();
  clearFeedback();
  vi.clearAllMocks();
  setWide(false);
});

describe('device list', () => {
  it('shows compact columns by default and diagnostics on request', () => {
    const first = renderList([entryA]);
    const firstHead = first.container.querySelector('.device-list-head')?.textContent ?? '';
    expect(firstHead).toContain('Device');
    expect(firstHead).toContain('Status');
    expect(firstHead).not.toContain('Features');
    expect(firstHead).toContain('Actions');
    expect(firstHead).not.toContain('Quick actions');
    expect(firstHead).not.toContain('Health');
    expect(firstHead).not.toContain('Network');
    expect(firstHead).not.toContain('Server');
    expect(firstHead).not.toContain('Page / activity');
    expect(firstHead).not.toContain('Capabilities');
    expect(firstHead).not.toContain('Six axes');

    cleanup();
    const second = renderList(
      [entryA],
      ['health', 'network', 'server', 'resources', 'tasks', 'activity', 'capabilities', 'motion'],
    );
    const head = second.container.querySelector('.device-list-head')?.textContent ?? '';
    expect(head.indexOf('Health')).toBeLessThan(head.indexOf('Network'));
    expect(head.indexOf('Network')).toBeLessThan(head.indexOf('Server'));
    expect(head.indexOf('Server')).toBeLessThan(head.indexOf('Resources'));
    expect(head.indexOf('Resources')).toBeLessThan(head.indexOf('Tasks'));
    expect(head.indexOf('Tasks')).toBeLessThan(head.indexOf('Page / activity'));
    expect(head.indexOf('Page / activity')).toBeLessThan(head.indexOf('Capabilities'));
    expect(head.indexOf('Capabilities')).toBeLessThan(head.indexOf('Six axes'));
    expect(within(second.container).getByText('Serving')).toBeTruthy();
    expect(within(second.container).getByText('80/443')).toBeTruthy();
    expect(within(second.container).getByText('TLS')).toBeTruthy();
    expect(within(second.container).getByText('Redirect to HTTPS')).toBeTruthy();
    expect(within(second.container).getByText('Healthy')).toBeTruthy();
    expect(within(second.container).getByText('home')).toBeTruthy();
    expect(second.container.querySelectorAll('.device-list-cap-badge')).toHaveLength(8);
    expect(within(second.container).getByText('lab')).toBeTruthy();
    expect(within(second.container).getByText('192.168.1.20')).toBeTruthy();
    expect(within(second.container).getByText(/-55 dBm · ch 6/)).toBeTruthy();
    expect(within(second.container).getByText('1 KiB / 2 KiB')).toBeTruthy();
    expect(within(second.container).getByText('live')).toBeTruthy();

    cleanup();
    const provided = renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'Columns' }));
    const pickerLabels = Array.from(
      document.querySelectorAll<HTMLElement>(
        '.device-list-columns-popover .mantine-Checkbox-label',
      ),
    ).map((label) => label.textContent);
    expect(pickerLabels).toEqual([
      'Health',
      'Network',
      'Server',
      'Resources',
      'Tasks',
      'Page / activity',
      'Capabilities',
      'Six axes',
    ]);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Network' }));
    expect(provided.onToggleColumn).toHaveBeenCalledWith('network');
    fireEvent.click(screen.getByRole('checkbox', { name: 'Server' }));
    expect(provided.onToggleColumn).toHaveBeenCalledWith('server');
    fireEvent.click(screen.getByRole('checkbox', { name: 'Health' }));
    expect(provided.onToggleColumn).toHaveBeenCalledWith('health');
    fireEvent.click(screen.getByRole('checkbox', { name: 'Page / activity' }));
    expect(provided.onToggleColumn).toHaveBeenCalledWith('activity');
    fireEvent.click(screen.getByRole('checkbox', { name: 'Capabilities' }));
    expect(provided.onToggleColumn).toHaveBeenCalledWith('capabilities');
  });

  it('shows the built-in server status in the optional diagnostic column', () => {
    install(
      entryA,
      snapshot({
        state: {
          ...state,
          server: {
            ...state.server!,
            serving: false,
            resumeIn: 15,
            http: true,
            https: false,
            redirect: false,
          },
        },
      }),
    );
    const { container } = renderList([entryA], ['server']);
    expect(container.querySelector('.device-list-server')).toBeTruthy();
    expect(within(container).getByText('Paused · resumes in 15s')).toBeTruthy();
    expect(within(container).getByText('80')).toBeTruthy();
    expect(within(container).getByText('HTTP')).toBeTruthy();
    cleanup();

    install(entryA, snapshot({ state: { ...state, server: undefined } }));
    const missing = renderList([entryA], ['server']);
    expect(missing.container.querySelector('.device-list-server')).toBeNull();
  });

  it('counts a paused server down in the diagnostic column from the local deadline', () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-01-01T00:00:00.000Z'));
    install(
      entryA,
      snapshot({
        serverPauseUntil: Date.now() + 15_000,
        state: {
          ...state,
          server: { ...state.server!, serving: false, resumeIn: 15 },
        },
      }),
    );
    const { container } = renderList([entryA], ['server']);
    expect(within(container).getByText('Paused · resumes in 15s')).toBeTruthy();
    act(() => {
      vi.advanceTimersByTime(1_000);
    });
    expect(within(container).getByText('Paused · resumes in 14s')).toBeTruthy();
    act(() => {
      vi.advanceTimersByTime(14_000);
    });
    expect(within(container).getByText('Stopped')).toBeTruthy();
  });

  it('overlays a custom chevron on each filter select and filters the rows', () => {
    const { container } = renderList([entryA, entryB]);
    expect(rowIds(container)).toEqual([entryA.id, entryB.id]);
    expect(container.querySelectorAll('.device-list-select .device-list-select-arrow')).toHaveLength(
      2,
    );

    const search = screen.getByLabelText('Search devices');
    fireEvent.change(search, { target: { value: 'beta' } });
    expect(rowIds(container)).toEqual([entryB.id]);

    fireEvent.click(screen.getByRole('button', { name: 'Clear filters' }));
    const selects = container.querySelectorAll('select');
    expect(Array.from(selects[1].options).map((option) => option.textContent)).toContain(
      'Recording',
    );
    fireEvent.change(selects[0], { target: { value: 'online' } });
    expect(rowIds(container)).toEqual([entryA.id]);

    fireEvent.change(selects[0], { target: { value: 'offline' } });
    expect(rowIds(container)).toEqual([entryB.id]);

    fireEvent.change(selects[0], { target: { value: 'all' } });
    fireEvent.change(selects[1], { target: { value: 'camera' } });
    expect(rowIds(container)).toEqual([entryA.id]);

    fireEvent.change(selects[0], { target: { value: 'offline' } });
    expect(screen.getByText('No matching devices')).toBeTruthy();
  });

  it('sorts rows, cycles direction, restores the default and exposes aria-sort', () => {
    const { container } = renderList([entryB, entryA]);
    const sortDevice = screen.getByRole('button', { name: 'Sort by Device' });
    const deviceTh = sortDevice.closest('th')!;
    expect(deviceTh.getAttribute('aria-sort')).toBe('none');
    fireEvent.click(sortDevice);
    expect(rowIds(container)).toEqual([entryA.id, entryB.id]);
    expect(deviceTh.getAttribute('aria-sort')).toBe('ascending');
    fireEvent.click(sortDevice);
    expect(rowIds(container)).toEqual([entryB.id, entryA.id]);
    expect(deviceTh.getAttribute('aria-sort')).toBe('descending');
    fireEvent.click(sortDevice);
    expect(deviceTh.getAttribute('aria-sort')).toBe('none');
    expect(screen.queryByRole('button', { name: 'Reset sort' })).toBeNull();

    fireEvent.click(sortDevice);
    fireEvent.click(screen.getByRole('button', { name: 'Reset sort' }));
    expect(deviceTh.getAttribute('aria-sort')).toBe('none');
  });

  it('keeps rows, device names and selection inert until an explicit action is clicked', async () => {
    const { container } = renderList([entryA]);
    const row = container.querySelector('.device-list-row') as HTMLElement;
    fireEvent.click(row);
    fireEvent.click(screen.getByText('Alpha'));
    expect(screen.queryByRole('link', { name: 'Alpha' })).toBeNull();
    expect(screen.queryByRole('dialog')).toBeNull();

    fireEvent.click(screen.getByRole('checkbox', { name: 'Select Alpha' }));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('opens the detail workspace without list console navigation', async () => {
    renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'View details for Alpha' }));
    const dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByTestId('workspace-mock')).toBeTruthy();
    expect(within(dialog).queryByRole('button', { name: 'Open full console' })).toBeNull();
    expect(within(dialog).queryByRole('button', { name: 'Open full page' })).toBeNull();
  });

  it('opens wide capability overlays as anchored popovers near the clicked icon', async () => {
    setWide(true);
    renderList([entryA]);
    const trigger = screen.getByRole('button', { name: 'Alpha · Screen' });
    vi.spyOn(trigger, 'getBoundingClientRect').mockReturnValue({
      left: 120,
      top: 80,
      width: 26,
      height: 24,
      right: 146,
      bottom: 104,
      x: 120,
      y: 80,
      toJSON: () => ({}),
    });
    fireEvent.click(trigger);
    const dialog = await screen.findByRole('dialog');
    expect(dialog.className).toContain('device-feature-popover');
    expect(screen.queryByRole('button', { name: 'Open full console' })).toBeNull();
    const anchor = document.querySelector<HTMLElement>('.device-feature-anchor')!;
    expect(anchor.style.position).toBe('fixed');
    expect(anchor.style.left).toBe('146px');
    expect(anchor.style.top).toBe('104px');

    const panel = await within(dialog).findByTestId('display-panel-mock');
    expect(panel.getAttribute('data-section')).toBe('display-screen');
    expect(panel.getAttribute('data-online')).toBe('true');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Mock display action' }));
    const sessionA = host.sessions.get(entryA.id) as { sendAction: ReturnType<typeof vi.fn> };
    expect(sessionA.sendAction).toHaveBeenCalledWith({ op: 'lighting', control: 7, pct: 50 });
    expect(await within(dialog).findByText('sent')).toBeTruthy();

    fireEvent.mouseDown(document.body);
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });

  it('falls back to a narrow modal and maps single capabilities without console links', async () => {
    renderList([entryA]);

    fireEvent.click(screen.getByRole('button', { name: 'Alpha · Screen' }));
    let dialog = await screen.findByRole('dialog');
    expect(dialog.className).toContain('device-feature-modal');
    expect(screen.queryByRole('dialog')?.className).not.toContain('device-feature-popover');
    let panel = await within(dialog).findByTestId('display-panel-mock');
    expect(panel.getAttribute('data-section')).toBe('display-screen');
    expect(within(dialog).queryByRole('button', { name: 'Open full console' })).toBeNull();

    fireEvent.click(within(dialog).getByRole('button', { name: 'Mock display action' }));
    const sessionA = host.sessions.get(entryA.id) as { sendAction: ReturnType<typeof vi.fn> };
    expect(sessionA.sendAction).toHaveBeenCalledWith({ op: 'lighting', control: 7, pct: 50 });

    cleanup();
    renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'Alpha · Lamp' }));
    dialog = await screen.findByRole('dialog');
    panel = await within(dialog).findByTestId('display-panel-mock');
    expect(panel.getAttribute('data-section')).toBe('display-lamps');

    cleanup();
    renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'Alpha · Six axes' }));
    dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByTestId('attitude-panel-mock')).toBeTruthy();

    cleanup();
    renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'Alpha · Playback' }));
    dialog = await screen.findByRole('dialog');
    panel = await within(dialog).findByTestId('media-panel-mock');
    expect(panel.getAttribute('data-section')).toBe('media-playback');
    expect(panel.getAttribute('data-has-controller')).toBe('false');
    expect(panel.getAttribute('data-local-disabled')).toBe('false');

    cleanup();
    renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'Alpha · Camera' }));
    dialog = await screen.findByRole('dialog');
    panel = await within(dialog).findByTestId('media-panel-mock');
    expect(panel.getAttribute('data-section')).toBe('media-video');

    cleanup();
    renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'Alpha · Network' }));
    dialog = await screen.findByRole('dialog');
    panel = await within(dialog).findByTestId('system-panel-mock');
    expect(panel.getAttribute('data-section')).toBe('system-network');
  });

  it('opens the server feature from list rows, confirms stops and gates controls by manifest', async () => {
    const sessionA = install(entryA, snapshot({ manifest }));
    install(entryB, snapshot());
    const view = renderList([entryA, entryB], ['capabilities']);
    const rowA = view.container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryA.id}"]`,
    )!;
    const feature = within(rowA).getByRole('button', { name: 'Alpha · Server' });
    expect(feature.className).toContain('is-active');
    fireEvent.click(feature);

    let dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByText('Built-in device web server')).toBeTruthy();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Pause' }));
    let confirm = await screen.findByText('Pause the device server?');
    expect(confirm).toBeTruthy();
    expect(sessionA.sendAction).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Pause server' }));
    expect(sessionA.sendAction).toHaveBeenCalledWith({ op: 'web', action: 'pause' });

    fireEvent.click(within(dialog).getByRole('button', { name: 'Stop server' }));
    const stopTitle = await screen.findByText('Stop the device server?');
    const stopDialog = stopTitle.closest('[role="dialog"]') as HTMLElement;
    fireEvent.click(within(stopDialog).getByRole('button', { name: 'Stop server' }));
    expect(sessionA.sendAction).toHaveBeenCalledWith({ op: 'web', action: 'stop' });
    cleanup();

    const oldManifest = {
      ...manifest,
      modules: manifest.modules.map((module) =>
        module.type === 'system'
          ? { ...module, actions: module.actions.filter((action) => action !== 'web') }
          : module,
      ),
    };
    install(entryA, snapshot({ manifest: oldManifest }));
    renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'Alpha · Server' }));
    dialog = await screen.findByRole('dialog');
    expect(
      (within(dialog).getByRole('button', { name: 'Pause' }) as HTMLButtonElement).disabled,
    ).toBe(true);
    expect(
      (within(dialog).getByRole('button', { name: 'Stop server' }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });

  it('confirms mixed batch server stops and converts headless targets to timed pause', async () => {
    const screenSession = install(entryA, snapshot());
    const headless = {
      ...state,
      roles: [0, 0] as DeviceState['roles'],
      server: { ...state.server!, serving: true, resumeIn: 0 },
    };
    const headlessSession = install(entryB, snapshot({ state: headless }));
    renderList([entryA, entryB]);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Select visible devices' }));
    const toolbar = screen.getByRole('toolbar', { name: 'Batch actions' });
    fireEvent.click(within(toolbar).getByRole('button', { name: 'Batch feature: Server' }));
    const dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByText('Built-in device web server')).toBeTruthy();
    fireEvent.click(within(dialog).getByRole('button', { name: 'Stop server' }));
    expect(await screen.findByText('Stop the selected device servers?')).toBeTruthy();
    expect(
      screen.getByText(
        'Devices with a screen stay stopped until turned back on locally or in the panel; headless devices pause for 60 seconds and resume automatically. Active connections and tasks stop.',
      ),
    ).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Stop servers' }));
    expect(screenSession.sendAction).toHaveBeenCalledWith({ op: 'web', action: 'stop' });
    expect(headlessSession.sendAction).toHaveBeenCalledWith({ op: 'web', action: 'pause' });
  });

  it('still opens offline device modals with controls disabled', async () => {
    install(entryA, snapshot({ status: 'connecting' }));
    renderList([entryA]);

    fireEvent.click(screen.getByRole('button', { name: 'View details for Alpha' }));
    let dialog = await screen.findByRole('dialog');
    expect(await within(dialog).findByTestId('workspace-mock')).toBeTruthy();

    cleanup();
    renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'Alpha · Screen' }));
    dialog = await screen.findByRole('dialog');
    const panel = await within(dialog).findByTestId('display-panel-mock');
    expect(panel.getAttribute('data-online')).toBe('false');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Mock display action' }));
    const sessionA = host.sessions.get(entryA.id) as { sendAction: ReturnType<typeof vi.fn> };
    expect(sessionA.sendAction).not.toHaveBeenCalled();
    expect(await within(dialog).findByText('offline')).toBeTruthy();
  });

  it('shows capability icons for selected devices and prunes selection with filters', () => {
    install(entryB, snapshot());
    const { container } = renderList([entryA, entryB]);
    let toolbar = screen.getByRole('toolbar', { name: 'Batch actions' });
    expect(screen.getByText('0 selected')).toBeTruthy();
    const initialCapability = within(toolbar).getByRole('button', {
      name: 'Batch feature: Screen',
    }) as HTMLButtonElement;
    expect(initialCapability.disabled).toBe(true);
    expect(
      (within(toolbar).getByRole('button', { name: 'Stop tasks' }) as HTMLButtonElement).disabled,
    ).toBe(true);
    expect(
      (within(toolbar).getByRole('button', { name: 'Clear selection' }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);

    fireEvent.click(screen.getByRole('checkbox', { name: 'Select visible devices' }));
    expect(screen.getByText('2 selected')).toBeTruthy();
    toolbar = screen.getByRole('toolbar', { name: 'Batch actions' });
    expect(within(toolbar).getByRole('button', { name: 'Batch feature: Screen' })).toBeTruthy();
    expect(within(toolbar).getByRole('button', { name: 'Batch feature: Camera' })).toBeTruthy();
    expect(within(toolbar).queryByRole('button', { name: 'Batch feature: Recording' })).toBeNull();

    const search = screen.getByLabelText('Search devices');
    fireEvent.change(search, { target: { value: 'alpha' } });
    expect(screen.getByText('1 selected')).toBeTruthy();
    expect(rowIds(container)).toEqual([entryA.id]);
  });

  it('reuses normal controls in batch panels and broadcasts with per-device feedback', async () => {
    install(entryB, snapshot());
    renderList([entryA, entryB]);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Select visible devices' }));
    let toolbar = screen.getByRole('toolbar', { name: 'Batch actions' });

    fireEvent.click(within(toolbar).getByRole('button', { name: 'Batch feature: Screen' }));
    let dialog = await screen.findByRole('dialog');
    const display = await within(dialog).findByTestId('display-panel-mock');
    expect(display.getAttribute('data-section')).toBe('display-screen');
    expect(display.getAttribute('data-online')).toBe('true');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Mock display action' }));
    const sessionA = host.sessions.get(entryA.id) as { sendAction: ReturnType<typeof vi.fn> };
    const sessionB = host.sessions.get(entryB.id) as { sendAction: ReturnType<typeof vi.fn> };
    expect(sessionA.sendAction).toHaveBeenCalledWith({ op: 'lighting', control: 7, pct: 50 });
    expect(sessionB.sendAction).toHaveBeenCalledWith({ op: 'lighting', control: 7, pct: 50 });
    expect(within(dialogTarget(dialog, entryA.id)).getByText('sent')).toBeTruthy();
    expect(within(dialogTarget(dialog, entryB.id)).getByText('sent')).toBeTruthy();

    cleanup();
    host.tasks.clear();
    renderList([entryA, entryB]);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Select visible devices' }));
    toolbar = screen.getByRole('toolbar', { name: 'Batch actions' });
    fireEvent.click(within(toolbar).getByRole('button', { name: 'Batch feature: Playback' }));
    dialog = await screen.findByRole('dialog');
    const media = await within(dialog).findByTestId('media-panel-mock');
    expect(media.getAttribute('data-section')).toBe('media-playback');
    expect(media.getAttribute('data-has-controller')).toBe('true');
    expect(media.getAttribute('data-local-disabled')).toBe('true');
    expect(
      within(dialog).getByText(
        'Batch mode disables browser-local files, microphone/camera and local playback or downloads; only device-side controls are broadcast.',
      ),
    ).toBeTruthy();

    fireEvent.click(within(dialog).getByRole('button', { name: 'Mock media action' }));
    expect(sessionA.sendAction).toHaveBeenCalledWith({
      op: 'playback',
      action: 'play',
      sound: 0,
    });
    expect(sessionB.sendAction).toHaveBeenCalledWith({
      op: 'playback',
      action: 'play',
      sound: 0,
    });

    fireEvent.click(within(dialog).getByRole('button', { name: 'Mock media parameter' }));
    expect(host.controllers.get(entryA.id)?.setPlayVolume).toHaveBeenCalledWith(55);
    expect(host.controllers.get(entryB.id)?.setPlayVolume).toHaveBeenCalledWith(55);
    expect(within(dialogTarget(dialog, entryA.id)).getByText('sent')).toBeTruthy();
    expect(within(dialogTarget(dialog, entryB.id)).getByText('sent')).toBeTruthy();
  });

  it('reports unsupported, offline and failed targets inside mixed batch panels', async () => {
    const failing = vi.fn(() => false);
    install(entryB, snapshot(), { sendAction: failing });
    renderList([entryA, entryB]);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Select visible devices' }));
    let toolbar = screen.getByRole('toolbar', { name: 'Batch actions' });
    fireEvent.click(within(toolbar).getByRole('button', { name: 'Batch feature: Screen' }));
    let dialog = await screen.findByRole('dialog');
    await within(dialog).findByTestId('display-panel-mock');
    fireEvent.click(within(dialog).getByRole('button', { name: 'Mock display action' }));
    expect(within(dialogTarget(dialog, entryA.id)).getByText('sent')).toBeTruthy();
    expect(within(dialogTarget(dialog, entryB.id)).getByText('send failed')).toBeTruthy();

    cleanup();
    install(entryB, snapshot({ state: { ...state, roles: [0, 0], backed: 1 } }));
    host.tasks.set(entryA.id, ['listen']);
    renderList([entryA, entryB]);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Select visible devices' }));
    toolbar = screen.getByRole('toolbar', { name: 'Batch actions' });
    fireEvent.click(within(toolbar).getByRole('button', { name: 'Batch feature: Camera' }));
    dialog = await screen.findByRole('dialog');
    await within(dialog).findByTestId('media-panel-mock');

    const targetB = dialogTarget(dialog, entryB.id);
    expect(within(targetB).getAllByText('unsupported').length).toBeGreaterThan(0);
    const batchStop = within(dialog).getByRole('button', { name: 'Stop tasks' });
    fireEvent.click(batchStop);
    fireEvent.click(await screen.findByRole('button', { name: 'Stop servers' }));
    const controllerA = host.controllers.get(entryA.id) as { stopAllTasks: ReturnType<typeof vi.fn> };
    expect(controllerA.stopAllTasks).toHaveBeenCalled();
    expect(batchStop.getAttribute('data-tone')).toBe('warn');
    expect(within(dialogTarget(dialog, entryA.id)).queryByText('stopped')).toBeNull();
    expect(within(targetB).getAllByText('unsupported').length).toBeGreaterThan(0);

    cleanup();
    host.tasks.clear();
    install(entryA, snapshot());
    install(entryB, snapshot({ status: 'connecting', device: null, state: null }));
    renderList([entryA, entryB]);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Select visible devices' }));
    fireEvent.click(
      within(screen.getByRole('toolbar', { name: 'Batch actions' })).getByRole('button', {
        name: 'Batch feature: Playback',
      }),
    );
    const secondDialog = await screen.findByRole('dialog');
    await within(secondDialog).findByTestId('media-panel-mock');
    fireEvent.click(within(secondDialog).getByRole('button', { name: 'Mock media action' }));
    const offlineRow = dialogTarget(secondDialog, entryB.id);
    await waitFor(() => expect(within(offlineRow).getByText('offline')).toBeTruthy());
    expect(within(offlineRow).getByText('connecting')).toBeTruthy();
  });

  it('shows read-only capability summaries in batch panels', async () => {
    renderList([entryA]);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Select visible devices' }));
    const toolbar = screen.getByRole('toolbar', { name: 'Batch actions' });

    fireEvent.click(within(toolbar).getByRole('button', { name: 'Batch feature: Six axes' }));
    const dialog = await screen.findByRole('dialog');
    expect(
      within(dialog).getByText('This feature is read-only; there is no batch action to run.'),
    ).toBeTruthy();
    expect(within(dialog).getByText(/1\.0° · Pitch -2\.0° · Yaw \(relative\) 3\.0°/)).toBeTruthy();
    expect(within(dialog).queryByTestId('attitude-panel-mock')).toBeNull();

    cleanup();
    renderList([entryA]);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Select visible devices' }));
    fireEvent.click(
      within(screen.getByRole('toolbar', { name: 'Batch actions' })).getByRole('button', {
        name: 'Batch feature: Network',
      }),
    );
    const networkDialog = await screen.findByRole('dialog');
    expect(
      within(networkDialog).getByText(
        'This feature is read-only; there is no batch action to run.',
      ),
    ).toBeTruthy();
    expect(within(networkDialog).getByText('lab · -55 dBm')).toBeTruthy();
    expect(within(networkDialog).queryByTestId('system-panel-mock')).toBeNull();
  });

  it('flashes stop-task button borders instead of checkmarks in rows and the batch bar', async () => {
    host.tasks.set(entryA.id, ['listen']);
    const { container } = renderList([entryA, entryB], ['tasks']);
    expect(screen.getByText('Listen to device microphone')).toBeTruthy();
    const row = container.querySelector<HTMLElement>(`.device-list-row[data-id="${entryA.id}"]`)!;
    const stop = within(row).getByRole('button', { name: 'Stop tasks for Alpha' });
    fireEvent.click(stop);
    fireEvent.click(await screen.findByRole('button', { name: 'Stop server' }));
    const controllerA = host.controllers.get(entryA.id) as { stopAllTasks: ReturnType<typeof vi.fn> };
    expect(controllerA.stopAllTasks).toHaveBeenCalled();
    expect(stop.getAttribute('data-tone')).toBe('ok');
    expect(row.querySelector('.command-feedback')).toBeNull();
    expect(within(row).getByText('stopped')).toBeTruthy();
    const offlineRow = container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryB.id}"]`,
    )!;
    expect(
      (within(offlineRow).getByRole('button', { name: 'Stop tasks for Beta' }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);

    cleanup();
    clearFeedback();
    install(entryA, snapshot({ status: 'connecting' }));
    host.tasks.set(entryA.id, ['listen']);
    renderList([entryA]);
    const disabledRow = screen.getByRole('button', { name: 'Stop tasks for Alpha' });
    expect((disabledRow as HTMLButtonElement).disabled).toBe(true);

    cleanup();
    clearFeedback();
    host.tasks.clear();
    install(entryA, snapshot());
    host.tasks.set(entryA.id, ['listen']);
    renderList([entryA, entryB]);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Select visible devices' }));
    const toolbar = screen.getByRole('toolbar', { name: 'Batch actions' });
    const batchStop = within(toolbar).getByRole('button', { name: 'Stop tasks' });
    fireEvent.click(batchStop);
    fireEvent.click(await screen.findByRole('button', { name: 'Stop server' }));
    expect(host.controllers.get(entryA.id)?.stopAllTasks).toHaveBeenCalled();
    expect(batchStop.getAttribute('data-tone')).toBe('error');
    const onlineRow = container.ownerDocument.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryA.id}"]`,
    )!;
    const connectingRow = container.ownerDocument.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryB.id}"]`,
    )!;
    expect(
      within(onlineRow)
        .getByRole('button', { name: 'Stop tasks for Alpha' })
        .getAttribute('data-tone'),
    ).toBe('ok');
    expect(
      within(connectingRow)
        .getByRole('button', { name: 'Stop tasks for Beta' })
        .getAttribute('data-tone'),
    ).toBe('error');
    expect(within(onlineRow).getByText('stopped')).toBeTruthy();
    expect(within(connectingRow).getByText('offline')).toBeTruthy();
    expect(onlineRow.querySelector('.command-feedback')).toBeNull();
  });

  it('removes stopped file playback from task progress and active-task state', () => {
    install(entryA, snapshot(), {
      media: {
        fileName: 'demo.wav',
        filePlaying: false,
        filePreparing: false,
        filePosition: 0,
        fileElapsed: 0,
        fileTotal: 120_000,
        file: new Blob(['x']),
      },
    });
    const stopped = renderList([entryA], ['tasks']);
    const stoppedRow = stopped.container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryA.id}"]`,
    )!;
    expect(within(stoppedRow).queryByRole('progressbar')).toBeNull();
    expect(stoppedRow.querySelector('.device-list-file-progress')).toBeNull();
    expect(
      (within(stoppedRow).getByRole('button', { name: 'Stop tasks for Alpha' }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Active tasks' }));
    expect(rowIds(stopped.container)).toEqual([]);

    cleanup();
    install(entryA, snapshot(), {
      media: {
        fileName: 'demo.wav',
        filePlaying: true,
        filePreparing: false,
        filePosition: 40,
        fileElapsed: 65_000,
        fileTotal: 120_000,
        file: new Blob(['x']),
      },
    });
    const active = renderList([entryA], ['tasks']);
    const activeRow = active.container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryA.id}"]`,
    )!;
    expect(within(activeRow).getByRole('progressbar').getAttribute('aria-valuenow')).toBe('40');
    expect(
      (within(activeRow).getByRole('button', { name: 'Stop tasks for Alpha' }) as HTMLButtonElement)
        .disabled,
    ).toBe(false);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Active tasks' }));
    expect(rowIds(active.container)).toEqual([entryA.id]);
  });

  it('keeps the batch stop shortcut visible but disabled without active tasks', () => {
    renderList([entryA]);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Select visible devices' }));
    const toolbar = screen.getByRole('toolbar', { name: 'Batch actions' });
    const stop = within(toolbar).getByRole('button', { name: 'Stop tasks' }) as HTMLButtonElement;
    expect(stop.disabled).toBe(true);
  });

  it('right-aligns the result count and keeps inactive row stop buttons disabled', () => {
    const { container } = renderList([entryA]);
    const meta = container.querySelector('.device-list-meta')!;
    expect(meta.lastElementChild?.className).toContain('device-list-results');
    expect(meta.textContent).toContain('Showing 1 of 1');
    const row = container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryA.id}"]`,
    )!;
    const stop = within(row).getByRole('button', { name: 'Stop tasks for Alpha' }) as HTMLButtonElement;
    expect(stop.disabled).toBe(true);
  });

  it('copies the full device id from the list row', async () => {
    const original = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });
    try {
      renderList([entryA]);
      fireEvent.click(screen.getByRole('button', { name: 'Copy full device ID' }));
      await waitFor(() => expect(writeText).toHaveBeenCalledWith(entryA.id));
      expect(await screen.findByRole('button', { name: 'Device ID copied' })).toBeTruthy();
    } finally {
      if (original) {
        Object.defineProperty(navigator, 'clipboard', original);
      } else {
        Object.defineProperty(navigator, 'clipboard', { configurable: true, value: undefined });
      }
    }
  });

  it('enriches status and health diagnostics and filters devices needing attention', () => {
    install(entryA, snapshot({ error: 'boom', updatedAt: Date.now() - 60_000 }));
    const { container } = renderList([entryA, entryB], ['health']);
    const rowA = container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryA.id}"]`,
    )!;
    expect(within(rowA).getByText('online')).toBeTruthy();
    expect(within(rowA).getByText('connected')).toBeTruthy();
    expect(within(rowA).getByText(/Updated \d+(?:s| min|h) ago/)).toBeTruthy();
    expect(within(rowA).getByLabelText(/Connection error/)).toBeTruthy();
    expect(within(rowA).getByText('Connection error')).toBeTruthy();
    expect(rowA.querySelector('.device-list-health')?.getAttribute('title')).toContain('boom');

    const statusSelect = container.querySelector('select')!;
    expect(Array.from(statusSelect.options).map((option) => option.textContent)).toContain(
      'Needs attention',
    );
    fireEvent.change(statusSelect, { target: { value: 'attention' } });
    expect(rowIds(container)).toEqual([entryA.id]);
  });

  it('treats manual pause as neutral in health and attention filters', () => {
    install(entryA, snapshot({ status: 'disconnected', updatedAt: Date.now() - 60_000 }));
    const { container } = renderList([entryA], ['health']);
    const row = container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryA.id}"]`,
    )!;
    expect(within(row).getByText('paused')).toBeTruthy();
    expect(within(row).getByText('Paused')).toBeTruthy();
    expect(row.querySelector('.device-list-status-alert')).toBeNull();

    fireEvent.change(container.querySelector('select')!, { target: { value: 'attention' } });
    expect(rowIds(container)).toEqual([]);
    expect(screen.getByText('No matching devices')).toBeTruthy();
  });

  it('flags heap pressure and dropped intents in the health cell', () => {
    droppedRecently(entryA.id, 1, Date.now());
    const pressed = {
      ...state,
      health: { ...state.health, heapFree: 0, heapMin: 0 },
      dropped: 2,
    };
    install(entryA, snapshot({ state: pressed }));
    const { container } = renderList([entryA], ['health']);
    const row = container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryA.id}"]`,
    )!;
    expect(within(row).getByText('Heap critical')).toBeTruthy();
    const title = row.querySelector('.device-list-health')?.getAttribute('title') ?? '';
    expect(title).toContain('Heap critical');
    expect(title).toContain('Dropped intents');
  });

  it('filters active tasks, searches page/ip/error/capability and clears filters', () => {
    const activeState = {
      ...state,
      page: { code: 1, name: 'lighting' },
      link: { ...state.link, address: '10.1.2.3' },
    };
    install(entryA, snapshot({ state: activeState, error: 'thermal failure' }));
    host.tasks.set(entryA.id, ['listen']);
    const { container } = renderList([entryA, entryB]);

    fireEvent.click(screen.getByRole('checkbox', { name: 'Active tasks' }));
    expect(rowIds(container)).toEqual([entryA.id]);
    fireEvent.click(screen.getByRole('button', { name: 'Clear filters' }));
    expect(rowIds(container)).toEqual([entryA.id, entryB.id]);
    expect(
      (screen.getByRole('checkbox', { name: 'Active tasks' }) as HTMLInputElement).checked,
    ).toBe(false);

    const search = screen.getByLabelText('Search devices');
    fireEvent.change(search, { target: { value: '10.1.2.3' } });
    expect(rowIds(container)).toEqual([entryA.id]);
    fireEvent.change(search, { target: { value: 'lighting' } });
    expect(rowIds(container)).toEqual([entryA.id]);
    fireEvent.change(search, { target: { value: 'Camera' } });
    expect(rowIds(container)).toEqual([entryA.id]);
    fireEvent.change(search, { target: { value: 'thermal failure' } });
    expect(rowIds(container)).toEqual([entryA.id]);
  });

  it('sorts resources by pressure and tasks by active count', () => {
    const loaded = {
      ...state,
      health: { ...state.health, heapFree: 205, heapMin: 205 },
    };
    install(entryA, snapshot());
    install(entryB, snapshot({ state: loaded }));
    host.tasks.set(entryA.id, ['listen', 'talk']);
    host.tasks.set(entryB.id, ['listen']);
    const { container } = renderList([entryA, entryB], ['resources', 'tasks']);

    fireEvent.click(screen.getByRole('button', { name: 'Sort by Resources' }));
    expect(rowIds(container)).toEqual([entryB.id, entryA.id]);
    fireEvent.click(screen.getByRole('button', { name: 'Sort by Resources' }));
    expect(rowIds(container)).toEqual([entryA.id, entryB.id]);

    fireEvent.click(screen.getByRole('button', { name: 'Sort by Tasks' }));
    expect(rowIds(container)).toEqual([entryA.id, entryB.id]);
    fireEvent.click(screen.getByRole('button', { name: 'Sort by Tasks' }));
    expect(rowIds(container)).toEqual([entryB.id, entryA.id]);
  });

  it('marks a hot chip in the resources diagnostic and dashes absent readings', () => {
    install(
      entryA,
      snapshot({
        state: {
          ...state,
          health: {
            ...state.health,
            temperatureC10: 710,
            cpuLoad: null,
            chipRevisionMajor: null,
            chipRevisionMinor: null,
            stackUsed: null,
            stackTotal: null,
          },
        },
      }),
    );
    const { container } = renderList([entryA], ['resources']);
    const row = container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryA.id}"]`,
    )!;
    const temp = row.querySelector('.device-list-resource-diag .tone-warn');
    expect(temp?.textContent).toBe('Temp 71.0 °C');
    expect(within(row).getByText('CPU —')).toBeTruthy();
    expect(within(row).getByText('Stack —')).toBeTruthy();
    expect(row.querySelector('.device-list-identity')?.textContent).toContain(
      'esp32c6 rev — · test',
    );
  });

  it('enriches network, resource, task and motion diagnostics', () => {
    const busy = {
      ...state,
      health: { ...state.health, heapFree: 205, heapMin: 1_024, clock: 160 },
      dropped: 3,
    };
    install(entryA, snapshot({ state: busy }), {
      media: {
        videoTier: 'medium',
        remoteTier: 'medium',
        fileName: 'demo.wav',
        filePlaying: true,
        filePreparing: false,
        filePosition: 40,
        fileElapsed: 65_000,
        fileTotal: 120_000,
        file: null,
      },
    });
    host.tasks.set(entryA.id, ['listen', 'talk', 'playback']);
    const { container } = renderList(
      [entryA],
      ['network', 'resources', 'tasks', 'motion'],
    );
    const row = container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryA.id}"]`,
    )!;

    expect(within(row).getByText('Good')).toBeTruthy();
    expect(row.querySelectorAll('.device-list-signal-bar.is-filled')).toHaveLength(4);
    expect(within(row).getByText('secured')).toBeTruthy();
    expect(within(row).getByText('saved')).toBeTruthy();

    expect(within(row).getByText('high')).toBeTruthy();
    expect(row.querySelector('.device-list-meter')?.className).toContain('tone-tight');
    expect(within(row).getByText(/160 MHz/)).toBeTruthy();
    expect(within(row).getByText('3 dropped')).toBeTruthy();
    expect(row.querySelector('.device-list-resource')?.getAttribute('title')).toContain(
      'min 1 KiB',
    );
    expect(within(row).getByText('Temp 42.7 °C')).toBeTruthy();
    expect(within(row).getByText('CPU 37%')).toBeTruthy();
    expect(within(row).getByText('Stack 4780 / 8192 B')).toBeTruthy();
    const resourceTitle = row.querySelector('.device-list-resource')?.getAttribute('title');
    expect(resourceTitle).toContain('Chip revision 0.2');
    expect(resourceTitle).toContain('Reset reason Power-on');
    expect(resourceTitle).toContain('Crashed boots in a row 0');
    expect(row.querySelector('.device-list-identity')?.textContent).toContain(
      'esp32c6 rev 0.2 · test',
    );

    expect(within(row).getAllByText('Listen to device microphone')).toHaveLength(1);
    expect(within(row).queryByText('Device playback')).toBeNull();
    expect(within(row).getByText('1 more')).toBeTruthy();
    const progress = within(row).getByRole('progressbar');
    expect(progress.getAttribute('aria-valuenow')).toBe('40');
    expect(within(row).getByText('40% · 2:00')).toBeTruthy();
    expect(within(row).getByText('1:05')).toBeTruthy();
    expect(within(row).getByText('playing')).toBeTruthy();
    expect(row.querySelector('.device-list-task-cell')?.getAttribute('title')).toContain(
      'Device playback',
    );

    const motion = row.querySelector('.device-list-motion');
    expect(motion?.getAttribute('title')).toContain('0, 0, 1000');
    expect(motion?.getAttribute('title')).toMatch(/Updated \d+(?:s| min|h) ago/);
  });

  it('explains missing network data for capped or disconnected devices', () => {
    install(
      entryB,
      snapshot({
        state: { ...state, backed: state.backed & ~16 },
      }),
    );
    const { container } = renderList([entryB], ['network']);
    const row = container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryB.id}"]`,
    )!;
    expect(within(row).getByTitle('No network capability')).toBeTruthy();

    cleanup();
    install(entryB, snapshot({ status: 'connecting', device: null, state: null }));
    const second = renderList([entryA, entryB], ['network']);
    const missingRow = second.container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryB.id}"]`,
    )!;
    expect(within(missingRow).getByTitle('No state yet')).toBeTruthy();

    cleanup();
    install(entryA, snapshot({ status: 'connecting' }));
    const third = renderList([entryA], ['network']);
    const offlineRow = third.container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryA.id}"]`,
    )!;
    expect(within(offlineRow).getByTitle('Not connected')).toBeTruthy();
  });

  it('keeps sensor capability icons visible with absent and invalid warning states', () => {
    const absent = { ...state, env_availability: 1, clock_availability: 1 };
    install(entryA, snapshot({ state: absent }));
    const first = renderList([entryA], ['capabilities']);
    const row = first.container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryA.id}"]`,
    )!;
    expect(row.querySelectorAll('.device-list-cap-badge')).toHaveLength(10);
    const environment = row.querySelector<HTMLElement>(
      '.device-list-cap-badge[title="Environment · No hardware"]',
    )!;
    const clock = row.querySelector<HTMLElement>(
      '.device-list-cap-badge[title="Clock · No hardware"]',
    )!;
    expect(environment).toBeTruthy();
    expect(clock).toBeTruthy();
    expect(environment.classList.contains('is-unavailable')).toBe(true);
    expect(clock.classList.contains('is-unavailable')).toBe(true);
    expect(within(row).queryByRole('button', { name: /Environment/ })).toBeNull();
    expect(within(row).queryByRole('button', { name: /Clock/ })).toBeNull();

    cleanup();
    const invalid = { ...state, env_availability: 2, clock_availability: 2 };
    install(entryA, snapshot({ state: invalid }));
    const second = renderList([entryA], ['capabilities']);
    const invalidRow = second.container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryA.id}"]`,
    )!;
    const environmentInvalid = invalidRow.querySelector<HTMLElement>(
      '.device-list-cap-badge[title="Environment · Invalid data"]',
    )!;
    const clockInvalid = invalidRow.querySelector<HTMLElement>(
      '.device-list-cap-badge[title="Clock · Invalid data"]',
    )!;
    expect(environmentInvalid.classList.contains('is-warn')).toBe(true);
    expect(environmentInvalid.classList.contains('is-unavailable')).toBe(false);
    expect(clockInvalid.classList.contains('is-warn')).toBe(true);
  });

  it('shows page activity badges and cached read-only capability badges', () => {
    const active = {
      ...state,
      page: { code: 2, name: 'lighting' },
      backlight: 40,
      lights: [
        { ...state.lights[0] },
        { ...state.lights[1], mode: 1, brightness: 200 },
      ],
      audio: 1,
      playback: 1,
      muted: true,
    };
    install(entryA, snapshot({ state: active }));
    install(entryB, snapshot({ status: 'disconnected', device: null, state }));
    const { container } = renderList([entryA, entryB], ['activity', 'capabilities']);
    const rowA = container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryA.id}"]`,
    )!;
    expect(within(rowA).getByText('lighting')).toBeTruthy();
    expect(within(rowA).getByText('Screen lit')).toBeTruthy();
    expect(within(rowA).getByText('Lamp lit')).toBeTruthy();
    expect(within(rowA).getByText('recording')).toBeTruthy();
    expect(within(rowA).getByText('playing')).toBeTruthy();
    expect(within(rowA).getByText('muted')).toBeTruthy();
    expect(rowA.querySelector('.device-list-activity')?.getAttribute('title')).toBe(
      'Backlight 40% · Volume 60%',
    );
    expect(rowA.querySelectorAll('.device-list-cap-badge')).toHaveLength(8);
    expect(rowA.querySelectorAll('.device-list-cap-badge button')).toHaveLength(0);

    const offlineRow = container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryB.id}"]`,
    )!;
    expect(within(offlineRow).getByText('home')).toBeTruthy();
    expect(offlineRow.querySelectorAll('.device-list-cap-badge')).toHaveLength(8);

    cleanup();
    install(entryB, snapshot({ status: 'connecting', state: null }));
    const third = renderList([entryB], ['activity', 'capabilities']);
    const missingRow = third.container.querySelector<HTMLElement>(
      `.device-list-row[data-id="${entryB.id}"]`,
    )!;
    expect(within(missingRow).getAllByTitle('No state yet')).toHaveLength(2);
  });

  it('shows reboot only for capable manifests and confirms before sending', async () => {
    const session = install(entryA, snapshot({ manifest }));
    renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'More actions for Alpha' }));
    await screen.findByRole('menu');
    fireEvent.click(screen.getByRole('menuitem', { name: 'Reboot device' }));
    expect(screen.getByText('Reboot device?')).toBeTruthy();
    expect(session.sendAction).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Reboot' }));
    expect(session.sendAction).toHaveBeenCalledWith({ op: 'system', action: 'reboot' });
  });

  it('hides reboot when the firmware manifest does not advertise it', async () => {
    const legacy = {
      ...manifest,
      modules: manifest.modules.map((module) =>
        module.type === 'system'
          ? { ...module, actions: module.actions.filter((action) => action !== 'reboot') }
          : module,
      ),
    };
    install(entryA, snapshot({ manifest: legacy }));
    renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'More actions for Alpha' }));
    await screen.findByRole('menu');
    expect(screen.queryByRole('menuitem', { name: 'Reboot device' })).toBeNull();
  });

  it('disables reboot while the device is offline', async () => {
    install(entryA, snapshot({ manifest, status: 'connecting' }));
    renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'More actions for Alpha' }));
    await screen.findByRole('menu');
    const item = screen.getByRole('menuitem', { name: 'Reboot device' });
    expect(
      item.hasAttribute('disabled') ||
        item.getAttribute('data-disabled') !== null ||
        item.getAttribute('aria-disabled') === 'true',
    ).toBe(true);
  });

  it('reports a failed stop when the controller could not send', async () => {
    install(entryA, snapshot());
    host.tasks.set(entryA.id, ['listen']);
    host.controllers.get(entryA.id)!.stopAllTasks.mockReturnValue('failed');
    renderList([entryA], ['tasks']);
    const stop = screen.getByRole('button', { name: 'Stop tasks for Alpha' });
    fireEvent.click(stop);
    fireEvent.click(await screen.findByRole('button', { name: 'Stop server' }));
    expect(stop.getAttribute('data-tone')).toBe('error');
    expect(screen.getByText('send failed')).toBeTruthy();
  });

  it('exposes edit, disconnect/reconnect and remove in each row menu', async () => {
    const first = renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'More actions for Alpha' }));
    await screen.findByRole('menu');
    fireEvent.click(screen.getByRole('menuitem', { name: 'Edit device' }));
    expect(first.onEdit).toHaveBeenCalledWith(entryA);

    cleanup();
    renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'More actions for Alpha' }));
    await screen.findByRole('menu');
    fireEvent.click(screen.getByRole('menuitem', { name: 'Disconnect' }));
    const sessionA = host.sessions.get(entryA.id) as { disconnect: ReturnType<typeof vi.fn> };
    expect(sessionA.disconnect).toHaveBeenCalled();

    cleanup();
    install(entryA, snapshot({ status: 'disconnected', state }));
    renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'More actions for Alpha' }));
    await screen.findByRole('menu');
    fireEvent.click(screen.getByRole('menuitem', { name: 'Reconnect' }));
    const pausedSession = host.sessions.get(entryA.id) as {
      reconnect: ReturnType<typeof vi.fn>;
    };
    expect(pausedSession.reconnect).toHaveBeenCalled();

    cleanup();
    const removable = renderList([entryA]);
    fireEvent.click(screen.getByRole('button', { name: 'More actions for Alpha' }));
    await screen.findByRole('menu');
    fireEvent.click(screen.getByRole('menuitem', { name: 'Remove device' }));
    expect(removable.onRemove).toHaveBeenCalledWith(entryA);
  });

  it('keeps stable ids for device rows', () => {
    expect(entryA.id).toBe(deviceIdFromMac(entryA.mac));
    expect(entryB.id).not.toBe(entryA.id);
  });
});
