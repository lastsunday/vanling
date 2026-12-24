import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { DeviceCard } from '../src/components/DeviceCard';
import type { DeviceSnapshot } from '../src/session';
import { shortDeviceId } from '../src/identity';
import { info, makeEntry, manifest, state } from './fixtures';

const host = vi.hoisted(() => ({
  snapshot: null as unknown,
  tasks: [] as string[],
  controller: {
    stopTask: vi.fn(),
    stopFile: vi.fn(),
    stopAllTasks: vi.fn(() => 'stopped'),
  },
  sectionsProps: null as null | {
    canServerControl?: boolean;
    onRequestServerStop?: (mode: 'hold' | 'pause') => void;
  },
  session: {
    history: {},
    setFields: vi.fn(),
    clearFields: vi.fn(),
    sendAction: vi.fn(() => true),
    disconnect: vi.fn(),
    reconnect: vi.fn(),
    authorize: vi.fn(),
  },
}));

vi.mock('../src/hub', () => ({
  sessionFor: () => host.session,
}));

vi.mock('../src/session', () => ({
  useDeviceSnapshot: () => host.snapshot,
}));

vi.mock('../src/mediaController', () => ({
  activeMediaTasks: () => host.tasks,
  useMediaController: () => host.controller,
  useMediaSnapshot: () => ({ revision: 0 }),
}));

vi.mock('../src/components/DeviceCardSections', () => ({
  DeviceCardSections: (props: {
    canServerControl?: boolean;
    onRequestServerStop?: (mode: 'hold' | 'pause') => void;
  }) => {
    host.sectionsProps = props;
    return null;
  },
}));

vi.mock('../src/components/DeviceControls', () => ({
  reportFeedback: vi.fn(),
}));

const entry = makeEntry({ addresses: ['http://192.168.1.20'], addedAt: 1 });

function openSnapshot(overrides: Partial<DeviceSnapshot> = {}): DeviceSnapshot {
  return {
    status: 'open',
    device: info,
    manifest,
    state,
    error: null,
    revision: 1,
    updatedAt: Date.now(),
    localPermission: null,
    serverPauseUntil: null,
    ...overrides,
  };
}

function renderCard() {
  return render(
    <MantineProvider env="test">
      <DeviceCard
        entry={entry}
        index={0}
        total={1}
        dragging={false}
        dropTarget={false}
        onOpen={vi.fn()}
        onEdit={vi.fn()}
        onRemove={vi.fn()}
        onMove={vi.fn()}
        onDragStart={vi.fn()}
        onDragEnd={vi.fn()}
        onDragOver={vi.fn()}
        onDrop={vi.fn()}
      />
    </MantineProvider>,
  );
}

async function openMenu() {
  fireEvent.click(screen.getByRole('button', { name: /More actions/ }));
  return screen.findByRole('menu');
}

beforeEach(async () => {
  await import('../src/i18n');
  host.snapshot = openSnapshot();
  host.tasks = [];
  host.sectionsProps = null;
  for (const spy of Object.values(host.session)) {
    if (typeof spy === 'function' && 'mockClear' in spy) {
      spy.mockClear();
    }
  }
  for (const spy of Object.values(host.controller)) {
    if (typeof spy === 'function' && 'mockClear' in spy) {
      spy.mockClear();
    }
  }
});

afterEach(() => {
  cleanup();
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: undefined });
});

describe('device card actions', () => {

  it('shows the short id with the full id in title and aria instead of an endpoint', () => {
    renderCard();
    const id = screen.getByText(shortDeviceId(entry.id));
    expect(id.getAttribute('title')).toBe(entry.id);
    expect(id.getAttribute('aria-label')).toBe(`Device ID ${entry.id}`);
    expect(document.querySelector('.device-card')?.getAttribute('data-id')).toBe(entry.id);
    expect(screen.queryByText(/192\.168\.1\.20/)).toBeNull();
  });

  it('keeps server controls in the card sections and removes the old header server block', () => {
    const view = renderCard();
    expect(view.container.querySelector('.device-card-server')).toBeNull();
    expect(host.sectionsProps?.canServerControl).toBe(true);
    expect(host.sectionsProps?.onRequestServerStop).toBeTypeOf('function');
  });

  it('confirms server stops requested from the card section panel', () => {
    renderCard();
    act(() => {
      host.sectionsProps?.onRequestServerStop?.('hold');
    });
    expect(screen.getByText('Stop the device server?')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Stop server' }));
    expect(host.controller.stopTask).toHaveBeenCalledWith('server', 'hold');
  });

  it('disables server controls when the firmware manifest lacks the web action', () => {
    const legacy = {
      ...manifest,
      modules: manifest.modules.map((module) =>
        module.type === 'system'
          ? { ...module, actions: module.actions.filter((action) => action !== 'web') }
          : module,
      ),
    };
    host.snapshot = openSnapshot({ manifest: legacy });
    renderCard();
    expect(host.sectionsProps?.canServerControl).toBe(false);
  });

  it('confirms server task stops with hold on screen boards and pause on headless boards', async () => {
    host.tasks = ['server'];
    const view = renderCard();
    fireEvent.click(view.container.querySelector('.card-task-trigger')!);
    let row = document.querySelector('.task-item[data-task="server"]') as HTMLElement;
    expect(row.textContent).toContain('Device server');
    fireEvent.click(within(row).getByRole('button', { name: 'Stop' }));
    expect(screen.getByText('Stop the device server?')).toBeTruthy();
    expect(host.controller.stopTask).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(host.controller.stopTask).not.toHaveBeenCalled();
    fireEvent.click(within(row).getByRole('button', { name: 'Stop' }));
    fireEvent.click(screen.getByRole('button', { name: 'Stop server' }));
    expect(host.controller.stopTask).toHaveBeenCalledWith('server', 'hold');
    cleanup();

    host.controller.stopTask.mockClear();
    host.snapshot = openSnapshot({ state: { ...state, roles: [0, 0] } });
    const headless = renderCard();
    fireEvent.click(headless.container.querySelector('.card-task-trigger')!);
    row = document.querySelector('.task-item[data-task="server"]') as HTMLElement;
    fireEvent.click(within(row).getByRole('button', { name: 'Stop' }));
    expect(screen.getByText('Pause the device server?')).toBeTruthy();
    expect(screen.getByText(/pauses for 60 seconds/)).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Pause server' }));
    expect(host.controller.stopTask).toHaveBeenCalledWith('server', 'pause');
  });

  it('confirms stopping all card tasks when the server is serving', async () => {
    host.tasks = ['server', 'listen'];
    const view = renderCard();
    fireEvent.click(view.container.querySelector('.card-task-trigger')!);
    fireEvent.click(screen.getByRole('button', { name: 'Stop tasks' }));
    expect(screen.getByText('Stop the device server?')).toBeTruthy();
    expect(screen.getByText('Other active tasks on the device will be stopped too.')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Stop server' }));
    expect(host.controller.stopAllTasks).toHaveBeenCalledWith('hold');
  });

  it('shows the chip revision in the card header meta and dashes it when missing', () => {
    const view = renderCard();
    expect(view.container.querySelector('.device-card-meta')?.textContent).toContain('rev 0.2');
    view.unmount();

    const { chipRevisionMajor: _major, chipRevisionMinor: _minor, ...oldHealth } = state.health;
    host.snapshot = openSnapshot({ state: { ...state, health: oldHealth } });
    renderCard();
    expect(document.querySelector('.device-card-meta')?.textContent).toContain('rev —');
  });

  it('copies the full device id from the card header', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });
    const view = renderCard();
    const button = view.container.querySelector('.device-card-id-row .copy-value-button');
    expect(button?.getAttribute('aria-label')).toBe('Copy full device ID');

    await act(async () => {
      fireEvent.click(button!);
    });

    expect(writeText).toHaveBeenCalledWith(entry.id);
    expect(writeText).not.toHaveBeenCalledWith(shortDeviceId(entry.id));
  });

  it('falls back to the short id as the title when there is no label or live name', () => {
    host.snapshot = openSnapshot({ device: null });
    renderCard();
    expect(
      screen.getByText(shortDeviceId(entry.id), { selector: '.device-card-name' }),
    ).toBeTruthy();
  });
  it('confirms a reboot before sending the system action', async () => {
    renderCard();
    await openMenu();
    fireEvent.click(screen.getByRole('menuitem', { name: 'Reboot device' }));
    expect(screen.getByText('Reboot device?')).toBeTruthy();
    expect(host.session.sendAction).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Reboot' }));
    expect(host.session.sendAction).toHaveBeenCalledWith({ op: 'system', action: 'reboot' });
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
    host.snapshot = openSnapshot({ manifest: legacy });
    renderCard();
    await openMenu();
    expect(screen.queryByRole('menuitem', { name: 'Reboot device' })).toBeNull();
  });

  it('disables reboot while the console connection is offline', async () => {
    host.snapshot = openSnapshot({ status: 'connecting' });
    renderCard();
    await openMenu();
    const item = screen.getByRole('menuitem', { name: 'Reboot device' });
    expect(
      item.hasAttribute('disabled') ||
        item.getAttribute('data-disabled') !== null ||
        item.getAttribute('aria-disabled') === 'true',
    ).toBe(true);
  });

  it('pauses and resumes the console connection from the card menu', async () => {
    renderCard();
    await openMenu();
    fireEvent.click(screen.getByRole('menuitem', { name: 'Disconnect' }));
    expect(host.session.disconnect).toHaveBeenCalled();

    cleanup();
    host.snapshot = openSnapshot({ status: 'disconnected', state: null });
    renderCard();
    expect(screen.getByText('The console connection is paused.')).toBeTruthy();
    await openMenu();
    fireEvent.click(screen.getByRole('menuitem', { name: 'Reconnect' }));
    expect(host.session.reconnect).toHaveBeenCalled();
  });
});
