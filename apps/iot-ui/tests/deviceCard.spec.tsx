import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { DeviceCard } from '../src/components/DeviceCard';
import type { DeviceSnapshot } from '../src/session';
import { info, manifest, state } from './fixtures';

const host = vi.hoisted(() => ({
  snapshot: null as unknown,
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
  activeMediaTasks: () => [],
  useMediaController: () => ({ stopTask: vi.fn(), stopFile: vi.fn() }),
  useMediaSnapshot: () => ({ revision: 0 }),
}));

vi.mock('../src/components/DeviceCardSections', () => ({
  DeviceCardSections: () => null,
}));

vi.mock('../src/components/DeviceControls', () => ({
  reportFeedback: vi.fn(),
}));

const entry = { address: 'http://192.168.1.20', key: 'ABCD2345', addedAt: 1 };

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
  for (const spy of Object.values(host.session)) {
    if (typeof spy === 'function' && 'mockClear' in spy) {
      spy.mockClear();
    }
  }
});

afterEach(() => {
  cleanup();
});

describe('device card actions', () => {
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
