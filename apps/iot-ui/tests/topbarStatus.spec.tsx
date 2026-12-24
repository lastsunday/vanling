import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { TopbarStatus } from '../src/components/TopbarStatus';
import type { DeviceEntry } from '../src/devices';
import type { DeviceSnapshot } from '../src/session';
import type { DeviceState } from '../src/schemas';
import { info, makeEntry, state } from './fixtures';

const host = vi.hoisted(() => ({
  sessions: new Map<string, unknown>(),
  controllers: new Map<
    string,
    {
      id: string;
      subscribe: () => () => void;
      getSnapshot: () => Record<string, unknown>;
      stopTask: ReturnType<typeof vi.fn>;
    }
  >(),
  tasks: new Map<string, string[]>(),
}));

vi.mock('../src/hub', () => ({
  sessionFor: (entry: DeviceEntry) => host.sessions.get(entry.id),
}));

vi.mock('../src/mediaController', () => ({
  activeMediaTasks: (media: { id: string }) => host.tasks.get(media.id) ?? [],
  mediaControllerFor: (session: { id: string }) => host.controllers.get(session.id),
}));

const entryA = makeEntry({ label: 'Alpha', addedAt: 1 });
const entryB = makeEntry({
  mac: '11:22:33:44:55:66',
  label: 'Beta',
  addedAt: 2,
});

function install(
  entry: DeviceEntry,
  options: {
    status?: DeviceSnapshot['status'];
    tasks?: string[];
    media?: Record<string, unknown>;
    state?: DeviceState;
  } = {},
) {
  const session = {
    id: entry.id,
    getEntry: () => entry,
    getSnapshot: () => ({
      status: options.status ?? 'open',
      device: info,
      manifest: null,
      state: options.state ?? state,
      error: null,
      revision: 1,
      updatedAt: 1,
      localPermission: null,
    }),
    subscribe: () => () => {},
  };
  const stopTask = vi.fn();
  const controller = {
    id: entry.id,
    subscribe: () => () => {},
    getSnapshot: () => ({
      id: entry.id,
      fileName: null,
      filePlaying: false,
      filePreparing: false,
      filePosition: 0,
      fileElapsed: 0,
      fileTotal: 0,
      file: null,
      videoTier: 'medium',
      remoteTier: 'medium',
      ...options.media,
    }),
    stopTask,
  };
  host.sessions.set(entry.id, session);
  host.controllers.set(entry.id, controller);
  host.tasks.set(entry.id, options.tasks ?? []);
  return { session, controller, stopTask };
}

function renderStatus(
  entries: readonly DeviceEntry[],
  handlers: {
    onOpenList?: () => void;
    onOpenDevice?: (entry: DeviceEntry) => void;
  } = {},
) {
  return render(
    <MantineProvider env="test">
      <TopbarStatus
        entries={entries}
        onOpenList={handlers.onOpenList ?? (() => {})}
        onOpenDevice={handlers.onOpenDevice ?? (() => {})}
      />
    </MantineProvider>,
  );
}

beforeEach(async () => {
  await import('../src/i18n');
  localStorage.clear();
  host.sessions.clear();
  host.controllers.clear();
  host.tasks.clear();
});

afterEach(() => {
  cleanup();
});

describe('topbar fleet status', () => {
  it('lists only online devices from the status popover', async () => {
    install(entryA);
    install(entryB, { status: 'lost' });
    const onOpenDevice = vi.fn();
    renderStatus([entryA, entryB], { onOpenDevice });

    fireEvent.click(
      screen.getByRole('button', {
        name: 'Device status: Online 1/2, 0 active tasks',
      }),
    );
    expect(await screen.findByText('Online devices')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Alpha' })).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Beta' })).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Alpha' }));
    expect(onOpenDevice).toHaveBeenCalledWith(entryA);
    await waitFor(() => expect(screen.queryByText('Device status')).toBeNull());
  });

  it('opens the device list from the popover footer', async () => {
    install(entryA);
    const onOpenList = vi.fn();
    renderStatus([entryA], { onOpenList });

    fireEvent.click(
      screen.getByRole('button', {
        name: 'Device status: Online 1/1, 0 active tasks',
      }),
    );
    fireEvent.click(
      await screen.findByRole('button', { name: 'Open device list' }),
    );
    expect(onOpenList).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(screen.queryByText('Device status')).toBeNull());
  });

  it('lists active tasks across devices and stops them in place', async () => {
    const alpha = install(entryA, {
      tasks: ['file'],
      media: {
        fileName: 'alpha.mp3',
        filePlaying: true,
        filePosition: 25,
        fileTotal: 120,
      },
    });
    install(entryB, { tasks: ['playback'] });
    const onOpenDevice = vi.fn();
    renderStatus([entryA, entryB], { onOpenDevice });

    fireEvent.click(
      screen.getByRole('button', {
        name: 'Device status: Online 2/2, 2 active tasks',
      }),
    );
    expect(await screen.findByText('alpha.mp3')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Alpha' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Beta' })).toBeTruthy();

    const alphaGroup = document.querySelector(
      `[data-device="${entryA.id}"]`,
    ) as HTMLElement;
    fireEvent.click(within(alphaGroup).getByRole('button', { name: 'Stop' }));
    expect(alpha.stopTask).toHaveBeenCalledWith('file');

    fireEvent.click(screen.getByRole('button', { name: 'Alpha' }));
    expect(onOpenDevice).toHaveBeenCalledWith(entryA);
    await waitFor(() => expect(screen.queryByText('alpha.mp3')).toBeNull());
  });

  it('confirms server stops from fleet tasks with hold or timed pause', async () => {
    const alpha = install(entryA, { tasks: ['server'] });
    renderStatus([entryA]);
    fireEvent.click(
      screen.getByRole('button', {
        name: 'Device status: Online 1/1, 1 active tasks',
      }),
    );
    const group = document.querySelector(
      `[data-device="${entryA.id}"]`,
    ) as HTMLElement;
    fireEvent.click(within(group).getByRole('button', { name: 'Stop' }));
    expect(await screen.findByText('Stop the device server?')).toBeTruthy();
    expect(alpha.stopTask).not.toHaveBeenCalled();
    const stopDialog = screen
      .getByText('Stop the device server?')
      .closest('[role="dialog"]') as HTMLElement;
    fireEvent.click(within(stopDialog).getByRole('button', { name: 'Stop server' }));
    expect(alpha.stopTask).toHaveBeenCalledWith('server', 'hold');
    cleanup();

    const headless = install(entryB, {
      tasks: ['server'],
      state: { ...state, roles: [0, 0] as DeviceState['roles'] },
    });
    renderStatus([entryB]);
    fireEvent.click(
      screen.getByRole('button', {
        name: 'Device status: Online 1/1, 1 active tasks',
      }),
    );
    const headlessGroup = document.querySelector(
      `[data-device="${entryB.id}"]`,
    ) as HTMLElement;
    fireEvent.click(within(headlessGroup).getByRole('button', { name: 'Stop' }));
    expect(await screen.findByText('Pause the device server?')).toBeTruthy();
    expect(
      screen.getByText(/pauses for 60 seconds, then resumes automatically/),
    ).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Pause server' }));
    expect(headless.stopTask).toHaveBeenCalledWith('server', 'pause');
  });

  it('shows empty states for both tabs', async () => {
    install(entryA, { status: 'lost' });
    renderStatus([entryA]);

    fireEvent.click(
      screen.getByRole('button', {
        name: 'Device status: Online 0/1, 0 active tasks',
      }),
    );
    expect(await screen.findByText('No online devices')).toBeTruthy();
    fireEvent.click(screen.getByRole('tab', { name: /Active tasks/ }));
    expect(await screen.findByText('No active media tasks')).toBeTruthy();
  });
});
