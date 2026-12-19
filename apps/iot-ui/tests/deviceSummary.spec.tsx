import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { DeviceFacts } from '../src/components/DeviceFacts';
import { DeviceMotionSummary } from '../src/components/DeviceMotionSummary';
import { DeviceSummaryActions } from '../src/components/DeviceSummaryActions';
import { DeviceTaskStatus } from '../src/components/DeviceTaskStatus';
import { DeviceHistory } from '../src/ring';
import { BACKED, type DeviceState } from '../src/schemas';
import { info, state } from './fixtures';

const entry = { address: 'http://192.168.1.20', key: 'ABCD2345', addedAt: 1 };

function media(
  extra: Partial<Parameters<typeof DeviceTaskStatus>[0]['media']> = {},
): Parameters<typeof DeviceTaskStatus>[0]['media'] {
  return {
    revision: 1,
    connected: true,
    listening: false,
    talking: false,
    deviceVideo: false,
    remote: false,
    fps: '2',
    audioConfig: { frameMs: 20, liveBitrate: 24_000, fileBitrate: 64_000, fileBatch: 32 },
    playVolume: 80,
    file: null,
    fileName: null,
    fileEnvelope: [],
    filePlaying: false,
    filePosition: 0,
    fileElapsed: 0,
    fileTotal: 0,
    recordings: [],
    deviceRecording: false,
    recordingPlayback: null,
    recordingDownload: null,
    downloadedRecording: null,
    error: null,
    ...extra,
  };
}

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => cleanup());

describe('compact device summaries', () => {
  it('shows real task progress, waveform, level history and stop controls', () => {
    const history = new DeviceHistory();
    history.ring.push({
      t: 1,
      heapFree: 1_024,
      heapMin: 1_024,
      level: 12,
      rssi: -55,
      accel: [0, 0, 1_000],
      gyro: [0, 0, 0],
      tilt: [10, -20, 30],
      dropped: 0,
      served: 1,
    });
    history.ring.push({
      t: 2,
      heapFree: 1_024,
      heapMin: 1_024,
      level: 120,
      rssi: -55,
      accel: [0, 0, 1_000],
      gyro: [0, 0, 0],
      tilt: [10, -20, 30],
      dropped: 0,
      served: 1,
    });
    const stopTask = vi.fn();
    const stopFile = vi.fn();
    const { container } = render(
      <MantineProvider>
        <DeviceTaskStatus
          media={media({
            fileName: 'prompt.ogg',
            fileEnvelope: [0.2, 1],
            filePlaying: true,
            filePosition: 42,
            fileElapsed: 12_000,
            fileTotal: 60_000,
            listening: true,
          })}
          state={state}
          history={history}
          onStopTask={stopTask}
          onStopFile={stopFile}
        />
      </MantineProvider>,
    );

    expect(screen.getByText('prompt.ogg')).toBeTruthy();
    expect(screen.getByText(/42% · 1:00/)).toBeTruthy();
    const progress = screen.getByRole('progressbar', { name: 'File playback progress: prompt.ogg' });
    expect(progress.getAttribute('aria-valuenow')).toBe('42');
    const waveform = screen.getByRole('img', { name: 'File playback waveform' });
    expect(waveform.querySelectorAll('rect')).toHaveLength(2);
    expect(container.querySelector('.task-level .sparkline, .task-level svg')).toBeTruthy();

    const stops = screen.getAllByRole('button', { name: 'Stop' });
    expect(stops).toHaveLength(2);
    fireEvent.click(container.querySelector<HTMLButtonElement>('[data-task="file"] button')!);
    fireEvent.click(container.querySelector<HTMLButtonElement>('[data-task="listen"] button')!);
    expect(stopFile).toHaveBeenCalledTimes(1);
    expect(stopTask).not.toHaveBeenCalledWith('file');
    expect(stopTask).toHaveBeenCalledWith('listen');
  });

  it('shows six-axis motion only when the board has a motion sensor', () => {
    const { container, rerender } = render(
      <MantineProvider>
        <DeviceMotionSummary state={state} />
      </MantineProvider>,
    );
    const glyph = screen.getByRole('img', { name: 'Attitude' });
    expect(glyph.getAttribute('class')).toContain('attitude-glyph');
    expect(glyph.tagName.toLowerCase()).toBe('svg');
    expect(glyph.getAttribute('data-roll')).toBe('1.0');
    expect(glyph.getAttribute('data-pitch')).toBe('-2.0');
    expect(glyph.getAttribute('data-yaw')).toBe('3.0');
    expect(container.querySelector('.attitude-scene')).toBeNull();
    expect(container.textContent).toContain('1.0°');
    expect(container.textContent).toContain('-2.0°');
    expect(container.textContent).toContain('3.0°');
    expect(container.textContent).toContain('Accel');
    expect(container.textContent).toContain('Gyro');

    const absent: DeviceState = { ...state, backed: state.backed & ~BACKED.motion };
    rerender(
      <MantineProvider>
        <DeviceMotionSummary state={absent} />
      </MantineProvider>,
    );
    expect(container.querySelector('.motion-summary')).toBeNull();
  });

  it('shows summary quick actions only for the board’s capabilities', () => {
    const onSend = vi.fn();
    const onOpen = vi.fn();
    const onCamera = vi.fn();
    const onStopTasks = vi.fn();
    const base = {
      online: true,
      canAudio: false,
      canCamera: false,
      canBacklight: false,
      canBrightness: false,
      hasTasks: false,
      onSend,
      onOpen,
      onCamera,
      onStopTasks,
    };
    const bare: DeviceState = { ...state, backed: 0, roles: [] };
    const { container, rerender } = render(
      <MantineProvider>
        <DeviceSummaryActions state={bare} {...base} />
      </MantineProvider>,
    );
    expect(container.querySelector('.summary-quick')).toBeNull();

    rerender(
      <MantineProvider>
        <DeviceSummaryActions
          state={bare}
          {...base}
          canAudio
          canCamera
          hasTasks
        />
      </MantineProvider>,
    );
    expect(screen.queryByRole('button', { name: 'Play a prompt tone' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Mute' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Lights on' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Open audio' }));
    fireEvent.click(screen.getByRole('button', { name: 'Open camera' }));
    fireEvent.click(screen.getByRole('button', { name: 'Stop tasks' }));
    expect(onOpen).toHaveBeenCalledWith('audio');
    expect(onCamera).toHaveBeenCalledTimes(1);
    expect(onStopTasks).toHaveBeenCalledTimes(1);
    expect(onSend).not.toHaveBeenCalled();
  });

  it('groups identity, network, runtime and capability facts', () => {
    const { rerender } = render(
      <MantineProvider>
        <DeviceFacts entry={entry} info={info} state={state} manifestVersion={1} />
      </MantineProvider>,
    );
    expect(screen.getByText('Identity')).toBeTruthy();
    expect(screen.getAllByText('Network').length).toBeGreaterThan(1);
    expect(screen.getByText('Runtime')).toBeTruthy();
    expect(screen.getByText('Capabilities')).toBeTruthy();
    expect(screen.getByText('http://192.168.1.20')).toBeTruthy();
    expect(screen.getByText('-55 dBm')).toBeTruthy();
    expect(screen.getByText('1 KiB / 2 KiB')).toBeTruthy();
    expect(screen.getByText('v1')).toBeTruthy();
    expect(screen.getAllByText('v1').length).toBeGreaterThan(0);

    rerender(
      <MantineProvider>
        <DeviceFacts entry={entry} info={info} state={null} />
      </MantineProvider>,
    );
    expect(screen.getAllByText('Waiting for device state.').length).toBe(2);
  });
});
