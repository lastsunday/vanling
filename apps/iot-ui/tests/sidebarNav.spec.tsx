import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { SidebarNav } from '../src/components/SidebarNav';
import { droppedRecently, resetDroppedTracking } from '../src/deviceHealth';
import type { DeviceEntry } from '../src/devices';
import type { DeviceSnapshot } from '../src/session';
import { info, makeEntry, state } from './fixtures';

const host = vi.hoisted(() => ({
  sessions: new Map<string, unknown>(),
  tasks: new Map<string, string[]>(),
}));

const controllers = vi.hoisted(() => new Map<string, { id: string }>());

vi.mock('../src/hub', () => ({
  sessionFor: (entry: DeviceEntry) => host.sessions.get(entry.id),
}));

vi.mock('../src/mediaController', () => ({
  activeMediaTasks: (media: { id: string }) => host.tasks.get(media.id) ?? [],
  useMediaController: (session: { id: string }) => {
    const existing = controllers.get(session.id);
    if (existing) {
      return existing;
    }
    const controller = { id: session.id };
    controllers.set(session.id, controller);
    return controller;
  },
  useMediaSnapshot: (controller: { id: string }) => controller,
}));

function install(
  entry: DeviceEntry,
  snapshot: Partial<DeviceSnapshot> & { state?: DeviceSnapshot['state'] } = {},
  tasks: string[] = [],
) {
  const value: DeviceSnapshot = {
    status: 'open',
    device: info,
    manifest: null,
    state,
    error: null,
    revision: 1,
    updatedAt: Date.now(),
    localPermission: null,
    serverPauseUntil: null,
    ...snapshot,
  };
  const session = {
    id: entry.id,
    getEntry: () => entry,
    getSnapshot: () => value,
    subscribe: () => () => {},
  };
  host.sessions.set(entry.id, session);
  host.tasks.set(entry.id, tasks);
}

beforeEach(async () => {
  await import('../src/i18n');
  localStorage.clear();
  resetDroppedTracking();
  host.sessions.clear();
  host.tasks.clear();
  controllers.clear();
});

afterEach(() => {
  cleanup();
  resetDroppedTracking();
});

describe('sidebar device items', () => {
  it('shows title, stable host and status without short IDs or nested buttons', () => {
    const selected = makeEntry({
      mac: '11:22:33:44:55:66',
      label: 'Living room',
      addresses: ['http://192.168.1.20:8080'],
      addedAt: 1,
    });
    const fallback = makeEntry({
      mac: '22:33:44:55:66:77',
      label: 'Office',
      addresses: [],
      addedAt: 2,
    });
    install(selected);
    droppedRecently(fallback.id, 1, Date.now());
    install(fallback, {
      state: {
        ...state,
        link: { ...state.link, address: '192.168.1.30', rssi: -90 },
        dropped: 2,
      },
    }, ['playback']);

    const onSelectDevice = vi.fn();
    const { container } = render(
      <MantineProvider env="test">
        <SidebarNav
          entries={[selected, fallback]}
          selectedId={selected.id}
          onSelectDevice={onSelectDevice}
          onAdd={vi.fn()}
        />
      </MantineProvider>,
    );

    const items = container.querySelectorAll('.side-device');
    expect(items).toHaveLength(2);
    expect(items[0]?.getAttribute('aria-current')).toBe('page');
    expect(items[1]?.getAttribute('aria-current')).toBeNull();
    expect(items[0]?.querySelector('button')).toBeNull();
    expect(items[1]?.querySelector('button')).toBeNull();

    expect(items[0]?.textContent).toContain('Living room');
    expect(items[0]?.textContent).toContain('192.168.1.20:8080');
    expect(items[0]?.textContent).not.toContain(selected.id.slice(0, 8));
    expect(items[0]?.querySelector('.side-device-state')?.textContent).toMatch(
      /^\d+[smh] ago$/,
    );

    expect(items[1]?.textContent).toContain('Office');
    expect(items[1]?.textContent).toContain('192.168.1.30');
    expect(items[1]?.textContent).not.toContain('Weak signal');
    expect(items[1]?.querySelector('.side-device-state')?.textContent).toMatch(
      /^\d+[smh] ago$/,
    );
    expect(items[1]?.getAttribute('title')).toContain('Weak signal');
    expect(items[1]?.getAttribute('title')).toContain('Dropped intents');
    expect(items[1]?.getAttribute('aria-label')).toContain('Weak signal');
    expect(items[1]?.getAttribute('aria-label')).toContain('Dropped intents');
    expect(items[1]?.querySelectorAll('.side-device-marker')).toHaveLength(2);
    expect(items[1]?.querySelector('.side-device-addr')?.getAttribute('title')).toBe(
      '192.168.1.30',
    );

    fireEvent.click(items[1]!);
    expect(onSelectDevice).toHaveBeenCalledWith(fallback);
  });

  it('shows connection text instead of freshness when a device is offline', () => {
    const entry = makeEntry({ addresses: ['http://192.168.1.20'], addedAt: 1 });
    install(entry, { status: 'lost', state: null, error: 'socket closed' });
    const { container } = render(
      <MantineProvider env="test">
        <SidebarNav
          entries={[entry]}
          selectedId={null}
          onSelectDevice={vi.fn()}
          onAdd={vi.fn()}
        />
      </MantineProvider>,
    );
    const item = container.querySelector('.side-device')!;
    expect(item.textContent).toContain('lost');
    expect(item.getAttribute('aria-label')).toContain('lost');
    expect(item.getAttribute('title')).toContain('Connection issue');
  });

  it('keeps only device switching and add in the sidebar', () => {
    const entry = makeEntry({ addresses: ['http://192.168.1.20'], addedAt: 1 });
    install(entry);
    const { container } = render(
      <MantineProvider env="test">
        <SidebarNav
          entries={[entry]}
          selectedId={null}
          onSelectDevice={vi.fn()}
          onAdd={vi.fn()}
        />
      </MantineProvider>,
    );
    expect(screen.queryByText('Modules')).toBeNull();
    expect(container.querySelector('.side-navlink')).toBeNull();
    expect(screen.getByRole('button', { name: 'Add device' })).toBeTruthy();
  });
});
