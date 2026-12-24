import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { DeviceOverview } from '../src/components/DeviceOverview';
import type { DeviceEntry } from '../src/devices';
import { DeviceHistory } from '../src/ring';
import type { DeviceSession } from '../src/session';
import { info, makeEntry, state } from './fixtures';

const host = vi.hoisted(() => ({
  tasks: [] as string[],
  controller: { stopTask: () => {}, stopFile: () => {} },
  media: { id: 'device', videoTier: 'medium', remoteTier: 'medium' },
}));

vi.mock('../src/mediaController', () => ({
  activeMediaTasks: () => host.tasks,
  mediaActiveTasks: () => host.tasks,
  useMediaController: () => host.controller,
  useMediaSnapshot: () => host.media,
}));

const entry: DeviceEntry = makeEntry({ addresses: ['http://192.168.1.20'], addedAt: 1 });

function makeHistory(): DeviceHistory {
  const history = new DeviceHistory();
  const now = Date.now();
  for (const offset of [-2_000, -1_000, 0]) {
    history.push({
      t: now + offset,
      heapFree: 1_024 + offset / 100,
      heapMin: 1_024,
      level: 120,
      rssi: -55,
      accel: [0, 0, 1_000],
      gyro: [0, 0, 0],
      tilt: [10, -20, 30],
      dropped: 0,
      served: 10,
      actions: 3,
      rxBytes: 1_000,
      txBytes: 500,
      wsSessions: 2,
      wsRxBytes: 2_048,
      wsTxBytes: 1_024,
      wsRxMessages: 10,
      wsTxMessages: 5,
      temperatureC10: 427,
      cpuLoad: 37,
    });
  }
  return history;
}

function makeSession() {
  const sendAction = vi.fn(() => true);
  return {
    session: {
      getEntry: () => entry,
      getSnapshot: () => ({ updatedAt: Date.now() }),
      history: makeHistory(),
      sendAction,
    } as unknown as DeviceSession,
    sendAction,
  };
}
const tabs = [
  { id: 'overview', group: 'home', labelKey: 'device.tabs.overview', selection: 'overview', label: 'Overview & controls' },
  { id: 'monitor', group: 'home', labelKey: 'device.tabs.monitor', selection: 'monitor', label: 'Monitor' },
  { id: 'display', group: 'control', labelKey: 'device.tabs.display', selection: 'display', label: 'Display & lighting' },
  { id: 'media', group: 'control', labelKey: 'device.tabs.media', selection: 'media', label: 'Media' },
  { id: 'attitude', group: 'control', labelKey: 'device.tabs.attitude', selection: 'attitude', label: 'Attitude' },
  { id: 'system', group: 'system', labelKey: 'device.tabs.system', selection: 'system', label: 'System & network' },
] as const;

beforeEach(async () => {
  await import('../src/i18n');
  host.tasks = [];
});

afterEach(() => {
  cleanup();
});

describe('device overview', () => {
  it('shows capability-aware status facts, cards, trends and section entry cards', () => {
    const onSelect = vi.fn();
    const { session } = makeSession();
    const { container } = render(
      <MantineProvider env="test">
        <DeviceOverview
          info={info}
          state={state}
          session={session}
          tabs={tabs as never}
          onSelect={onSelect}
        />
      </MantineProvider>,
    );

    expect(screen.getByRole('region', { name: 'Device status' })).toBeTruthy();
    expect(screen.getAllByText('connected').length).toBeGreaterThan(0);
    expect(screen.getAllByText(/lab · 192\.168\.1\.20 · -55 dBm/).length).toBeGreaterThan(0);
    expect(container.querySelector('.overview-module-summary')?.className).not.toContain('mono');
    expect(container.querySelector('.overview-module-arrow')).toBeTruthy();
    expect(screen.getAllByText('Microphone').length).toBeGreaterThan(0);
    expect(screen.getByText('Playback')).toBeTruthy();
    expect(screen.getByText('Monitor')).toBeTruthy();
    expect(screen.getByText('Display & lighting')).toBeTruthy();
    expect(screen.getByText('Media')).toBeTruthy();
    expect(screen.getByText('Attitude')).toBeTruthy();
    expect(screen.getByText('System & network')).toBeTruthy();
    expect(screen.getAllByText('Chip temperature').length).toBeGreaterThan(0);
    expect(screen.getAllByText('42.7 °C').length).toBeGreaterThan(0);
    expect(screen.getByText('37%')).toBeTruthy();
    expect(container.querySelectorAll('.overview-card')).toHaveLength(5);
    expect(container.querySelectorAll('.overview-card .sparkline')).toHaveLength(4);
    expect(container.querySelector('.overview-card .sparkline')?.getAttribute('role')).toBe('img');
    expect(screen.queryByText('Active tasks')).toBeNull();
    expect(container.querySelector('.chart-panel')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: /Monitor/ }));
    expect(onSelect).toHaveBeenCalledWith('monitor');
  });

  it('runs quick actions only while online and reports feedback', () => {
    const { session, sendAction } = makeSession();
    const { rerender } = render(
      <MantineProvider env="test">
        <DeviceOverview
          info={info}
          state={state}
          session={session}
          tabs={tabs as never}
          onSelect={vi.fn()}
        />
      </MantineProvider>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Mute' }));
    expect(sendAction).toHaveBeenCalledWith({
      op: 'playback',
      action: 'mute',
      muted: true,
    });
    expect(screen.getByText('sent')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Lights on' }));
    expect(sendAction).toHaveBeenCalledWith(
      expect.objectContaining({ op: 'lamp', instance: 1, mode: 'solid' }),
    );

    rerender(
      <MantineProvider env="test">
        <DeviceOverview
          info={info}
          state={state}
          session={session}
          tabs={tabs as never}
          onSelect={vi.fn()}
          online={false}
        />
      </MantineProvider>,
    );
    expect(
      (screen.getByRole('button', { name: 'Mute' }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });

  it('hides facts and summaries for missing capabilities', () => {
    const disconnected = { ...state, backed: 0, roles: [] };
    const { session } = makeSession();
    render(
      <MantineProvider env="test">
        <DeviceOverview
          info={info}
          state={disconnected}
          session={session}
          tabs={tabs.slice(0, 5) as never}
          onSelect={vi.fn()}
        />
      </MantineProvider>,
    );
    expect(screen.queryByText('Link')).toBeNull();
    expect(screen.queryByText('Microphone')).toBeNull();
    expect(screen.queryByText('Playback')).toBeNull();
    expect(screen.getByText('No motion sensor on this board.')).toBeTruthy();
  });

  it('lifts the active task block only while media tasks run', () => {
    host.tasks = ['playback'];
    const { session } = makeSession();
    render(
      <MantineProvider env="test">
        <DeviceOverview
          info={info}
          state={state}
          session={session}
          tabs={tabs as never}
          onSelect={vi.fn()}
        />
      </MantineProvider>,
    );
    expect(screen.getByText('Active tasks')).toBeTruthy();
    expect(document.querySelector('.overview-tasks')).toBeTruthy();
  });
});
