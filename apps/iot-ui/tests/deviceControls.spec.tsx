import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { DeviceControls } from '../src/components/DeviceControls';
import type { DeviceEntry } from '../src/devices';
import { disposeMediaControllers, mediaControllerFor } from '../src/mediaController';
import type { DeviceSession, DeviceSnapshot } from '../src/session';
import { state } from './fixtures';

const entry: DeviceEntry = { address: 'http://192.168.1.20', key: 'ABCD2345', addedAt: 1 };

class FakeSession {
  snapshot: DeviceSnapshot = {
    status: 'open',
    device: null,
    manifest: null,
    state,
    error: null,
    revision: 0,
    updatedAt: 1,
    localPermission: null,
  };
  getEntry = () => entry;
  getSnapshot = () => this.snapshot;
  subscribe = () => () => {};
  sendMedia = () => true;
  sendAction = () => true;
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
        <DeviceControls session={session} state={state} />
      </MantineProvider>,
    );

    expect(screen.getByText('Active tasks')).toBeTruthy();
    expect(screen.queryByText('Quick controls')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Lights on' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Lights off' })).toBeNull();
    expect(screen.queryByText(/Screen backlight|Backlight/)).toBeNull();
    expect(screen.queryByText(/Lamp 1/)).toBeNull();
  });

  it('renders compact task rows without waveform or level charts', () => {
    const session = new FakeSession() as unknown as DeviceSession;
    const controller = mediaControllerFor(session);
    controller.startRecording();
    const { container } = render(
      <MantineProvider env="test">
        <DeviceControls session={session} state={state} />
      </MantineProvider>,
    );

    const list = container.querySelector('.task-list');
    expect(screen.getByText('Device recording')).toBeTruthy();
    expect(list?.querySelector('.task-item')).toBeTruthy();
    expect(list?.querySelector('svg')).toBeNull();
    expect(list?.querySelector('.task-level, .task-waveform')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Stop' }));
    expect(controller.getSnapshot().deviceRecording).toBe(false);
  });
});
