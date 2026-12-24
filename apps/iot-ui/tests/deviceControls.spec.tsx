import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { DeviceControls } from '../src/components/DeviceControls';
import { DeviceTaskStatus } from '../src/components/DeviceTaskStatus';
import type { DeviceEntry } from '../src/devices';
import { disposeMediaControllers, mediaControllerFor } from '../src/mediaController';
import type { DeviceSession, DeviceSnapshot } from '../src/session';
import { makeEntry, state } from './fixtures';

const entry: DeviceEntry = makeEntry({ addresses: ['http://192.168.1.20'], addedAt: 1 });

class FakeSession {
  readonly actions: unknown[] = [];
  snapshot: DeviceSnapshot = {
    status: 'open',
    device: null,
    manifest: null,
    state,
    error: null,
    revision: 0,
    updatedAt: 1,
    localPermission: null,
    serverPauseUntil: null,
  };
  getEntry = () => entry;
  getSnapshot = () => this.snapshot;
  subscribe = () => () => {};
  sendMedia = () => true;
  sendAction = (action: unknown) => {
    this.actions.push(action);
    return true;
  };
  setFields = () => {};
  clearFields = () => {};
  openVideo = () => {};
  closeVideo = () => {};
  flushSpeaker = () => true;
  sendBinary = () => true;
  sendVideo = () => true;
  onBinary = () => () => {};
  onVideoBinary = () => () => {};
}

beforeEach(async () => {
  await import('../src/i18n');
  localStorage.clear();
});

afterEach(() => {
  cleanup();
  disposeMediaControllers();
});

describe('device controls', () => {
  it('keeps active tasks without the quick-control block', () => {
    const session = new FakeSession() as unknown as DeviceSession;
    render(
      <MantineProvider env="test">
        <DeviceControls session={session} state={{ ...state, backlight: 50 }} />
      </MantineProvider>,
    );

    expect(screen.getByText('Active tasks')).toBeTruthy();
    expect(screen.getByText('Screen backlight')).toBeTruthy();
    expect(screen.queryByText('Quick controls')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Lights on' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Lights off' })).toBeNull();
    expect(screen.queryByText(/Lamp 1/)).toBeNull();
  });

  it('renders compact task rows without waveform or level charts', () => {
    const session = new FakeSession() as unknown as DeviceSession;
    const controller = mediaControllerFor(session);
    controller.startRecording();
    const offState = { ...state, backlight: 0 };
    const { container } = render(
      <MantineProvider env="test">
        <DeviceControls session={session} state={offState} />
      </MantineProvider>,
    );

    const list = container.querySelector('.task-list');
    expect(screen.getByText('Device recording')).toBeTruthy();
    expect(screen.getByText('Device server')).toBeTruthy();
    expect(list?.querySelector('.task-item')).toBeTruthy();
    expect(list?.querySelector('svg')).toBeNull();
    expect(list?.querySelector('.task-level, .task-waveform')).toBeNull();

    const recordingRow = container.querySelector('[data-task="deviceRecording"]')!;
    fireEvent.click(recordingRow.querySelector('button')!);
    expect(controller.getSnapshot().deviceRecording).toBe(false);
  });

  it('stops only the backlight from its active task row', () => {
    const active = { ...state, backlight: 50 };
    const fake = new FakeSession();
    fake.snapshot = { ...fake.snapshot, state: active };
    const session = fake as unknown as DeviceSession;
    mediaControllerFor(session);
    const { container } = render(
      <MantineProvider env="test">
        <DeviceControls session={session} state={active} />
      </MantineProvider>,
    );

    const row = container.querySelector('[data-task="backlight"]');
    expect(row).toBeTruthy();
    fireEvent.click(row!.querySelector('button')!);
    expect(fake.actions).toEqual([{ op: 'lighting', control: 7, pct: 0 }]);
  });

  it('confirms stopping the server task with hold on screen boards and pause on headless boards', () => {
    const fake = new FakeSession();
    const session = fake as unknown as DeviceSession;
    mediaControllerFor(session);
    const view = render(
      <MantineProvider env="test">
        <DeviceControls session={session} state={state} />
      </MantineProvider>,
    );
    const row = view.container.querySelector('[data-task="server"]')!;
    expect(row.textContent).toContain('Device server');
    fireEvent.click(row.querySelector('button')!);
    expect(screen.getByText('Stop the device server?')).toBeTruthy();
    expect(fake.actions).toEqual([]);
    fireEvent.click(screen.getByRole('button', { name: 'Stop server' }));
    expect(fake.actions).toEqual([{ op: 'web', action: 'stop' }]);
    cleanup();

    fake.actions.length = 0;
    const headlessState = { ...state, roles: [0, 0] as typeof state.roles };
    const headless = render(
      <MantineProvider env="test">
        <DeviceControls session={session} state={headlessState} />
      </MantineProvider>,
    );
    const headlessRow = headless.container.querySelector('[data-task="server"]')!;
    fireEvent.click(headlessRow.querySelector('button')!);
    expect(screen.getByText('Pause the device server?')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Pause server' }));
    expect(fake.actions).toEqual([{ op: 'web', action: 'pause' }]);
  });

  it('drops a stopped file from the active task list', () => {
    const session = new FakeSession() as unknown as DeviceSession;
    const base = mediaControllerFor(session).getSnapshot();
    const view = render(
      <MantineProvider env="test">
        <DeviceTaskStatus
          media={{
            ...base,
            fileName: 'track.mp3',
            filePlaying: true,
            fileTotal: 120,
            filePosition: 40,
            fileElapsed: 12,
          }}
          state={state}
          onStopTask={() => {}}
          onStopFile={() => {}}
        />
      </MantineProvider>,
    );
    expect(screen.getByText('track.mp3')).toBeTruthy();

    view.rerender(
      <MantineProvider env="test">
        <DeviceTaskStatus
          media={{
            ...base,
            fileName: 'track.mp3',
            filePlaying: false,
            fileTotal: 120,
            filePosition: 0,
            fileElapsed: 0,
          }}
          state={state}
          onStopTask={() => {}}
          onStopFile={() => {}}
        />
      </MantineProvider>,
    );
    expect(screen.queryByText('track.mp3')).toBeNull();
  });
});
