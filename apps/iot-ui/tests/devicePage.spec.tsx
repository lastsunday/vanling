import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { DevicePage } from '../src/pages/DevicePage';
import { droppedRecently, resetDroppedTracking } from '../src/deviceHealth';
import type { DeviceEntry } from '../src/devices';
import type { DeviceSnapshot } from '../src/session';
import { info, makeEntry, manifest, state } from './fixtures';

const host = vi.hoisted(() => ({
  session: null as unknown,
}));

vi.mock('../src/hub', () => ({
  sessionFor: () => host.session,
  sessionForId: () => host.session,
}));

vi.mock('../src/components/DeviceWorkspace', () => ({
  DeviceWorkspace: () => null,
}));

class FakeSession {
  readonly disconnect = vi.fn();
  readonly reconnect = vi.fn();
  readonly refresh = vi.fn(() => true);
  readonly authorize = vi.fn();
  readonly sendAction = vi.fn(() => true);
  readonly entry: DeviceEntry;
  snapshot: DeviceSnapshot;

  constructor(entry: DeviceEntry, snapshot: Partial<DeviceSnapshot> = {}) {
    this.entry = entry;
    this.snapshot = {
      status: 'open',
      device: info,
      manifest,
      state,
      error: null,
      revision: 1,
      updatedAt: Date.now(),
      localPermission: null,
      serverPauseUntil: null,
      ...snapshot,
    };
  }

  getEntry = () => this.entry;
  getSnapshot = () => this.snapshot;
  subscribe = () => () => {};
}

const entry = makeEntry({ addresses: ['http://192.168.1.20:8080'], addedAt: 1 });

function renderPage(options: {
  snapshot?: Partial<DeviceSnapshot>;
  onEdit?: () => void;
  onRemove?: () => void;
} = {}) {
  const session = new FakeSession(entry, options.snapshot);
  host.session = session;
  const onEdit = options.onEdit ?? vi.fn();
  const onRemove = options.onRemove ?? vi.fn();
  const result = render(
    <MantineProvider env="test">
      <DevicePage
        entry={entry}
        selection="overview"
        onSelect={vi.fn()}
        onBack={vi.fn()}
        onEdit={onEdit}
        onRemove={onRemove}
      />
    </MantineProvider>,
  );
  return Object.assign(result, { session, onEdit, onRemove });
}

beforeEach(async () => {
  await import('../src/i18n');
  localStorage.clear();
  resetDroppedTracking();
});

afterEach(() => {
  cleanup();
  resetDroppedTracking();
  vi.restoreAllMocks();
});

describe('device page header and alerts', () => {
  it('keeps only name, status, compact metadata and connection actions', () => {
    const { session, container } = renderPage();
    const header = container.querySelector('.device-header')!;
    expect(header.querySelector('h1')?.textContent).toBe('vanling');
    expect(header.textContent).toContain('online');
    expect(header.textContent).toContain('esp32c6');
    expect(header.textContent).toContain('test');
    expect(header.textContent).toContain('192.168.1.20:8080');
    expect(header.textContent).not.toContain(entry.id);
    expect(header.textContent).not.toContain(entry.mac);
    const metaItems = [...header.querySelectorAll('.device-header-meta-item')];
    expect(metaItems).toHaveLength(4);
    expect(metaItems[2]?.querySelector('.is-host')?.getAttribute('title')).toBe(
      'http://192.168.1.20:8080',
    );

    fireEvent.click(screen.getByRole('button', { name: 'Refresh now' }));
    expect(session.refresh).toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: 'Disconnect' }));
    expect(session.disconnect).toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Reboot device' }));
    expect(screen.getByText('Reboot device?')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Reboot' }));
    expect(session.sendAction).toHaveBeenCalledWith({ op: 'system', action: 'reboot' });
  });

  it('shows attention reasons in a persistent banner', () => {
    droppedRecently(entry.id, 1, Date.now());
    renderPage({
      snapshot: {
        state: { ...state, dropped: 2, link: { ...state.link, rssi: -90 } },
      },
    });
    expect(screen.getByText('Needs attention')).toBeTruthy();
    expect(screen.getByText('Weak signal')).toBeTruthy();
    expect(screen.getByText('Dropped intents')).toBeTruthy();
  });

  it('keeps connection and permission alerts separate from runtime warnings', () => {
    const first = renderPage({ snapshot: { error: 'socket closed' } });
    expect(screen.getByText('socket closed')).toBeTruthy();
    expect(screen.queryByText('Needs attention')).toBeNull();
    first.unmount();

    const onEdit = vi.fn();
    renderPage({ snapshot: { status: 'refused' }, onEdit });
    expect(screen.getAllByText('refused').length).toBeGreaterThan(0);
    expect(screen.queryByText('Needs attention')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Change key' }));
    expect(onEdit).toHaveBeenCalled();
  });

  it('shows reconnect for a manually paused session', () => {
    const { session, container } = renderPage({ snapshot: { status: 'disconnected' } });
    expect(container.querySelector('.device-header')?.textContent).toContain('paused');
    fireEvent.click(screen.getByRole('button', { name: 'Reconnect' }));
    expect(session.reconnect).toHaveBeenCalled();
  });
});
