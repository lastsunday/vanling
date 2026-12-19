import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { CommandFeedback } from '../src/components/CommandFeedback';
import { DeviceFacts } from '../src/components/DeviceFacts';
import { DeviceMiniPlayer } from '../src/components/DeviceMiniPlayer';
import { DeviceMotionSummary } from '../src/components/DeviceMotionSummary';
import { DeviceSummaryActions } from '../src/components/DeviceSummaryActions';
import { DeviceTaskIndicator } from '../src/components/DeviceTaskIndicator';
import { DeviceTaskStatus } from '../src/components/DeviceTaskStatus';
import type { MediaController } from '../src/mediaController';
import { DeviceHistory } from '../src/ring';
import { clearFeedback, flashFeedback } from '../src/feedback';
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
    localFile: null,
    localUrl: null,
    localPlaying: false,
    previewVolume: 80,
    cameraRecording: false,
    cameraClip: null,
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

afterEach(() => {
  cleanup();
  clearFeedback();
});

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

  it('shows the shared 3D attitude model in compact mode without angle readouts', () => {
    const { container, rerender } = render(
      <MantineProvider>
        <DeviceMotionSummary state={state} compact />
      </MantineProvider>,
    );
    const scene = container.querySelector<HTMLElement>('.attitude-scene.is-compact');
    expect(scene).toBeTruthy();
    expect(scene?.getAttribute('role')).toBe('img');
    expect(scene?.getAttribute('aria-label')).toBe('Attitude');
    expect(container.querySelector('.attitude-glyph')).toBeNull();
    expect(container.textContent).not.toContain('1.0°');
    expect(container.textContent).not.toContain('-2.0°');
    expect(container.textContent).not.toContain('3.0°');
    expect(container.querySelector('.motion-model-status')?.getAttribute('data-valid')).toBe('true');

    const absent: DeviceState = { ...state, backed: state.backed & ~BACKED.motion };
    rerender(
      <MantineProvider>
        <DeviceMotionSummary state={absent} compact />
      </MantineProvider>,
    );
    expect(container.querySelector('.motion-summary')).toBeNull();
  });

  it('keeps the detailed six-axis readout for the matrix detail pane', () => {
    const { container } = render(
      <MantineProvider>
        <DeviceMotionSummary state={state} />
      </MantineProvider>,
    );
    const glyph = screen.getByRole('img', { name: 'Attitude' });
    expect(glyph.getAttribute('class')).toContain('attitude-glyph');
    expect(glyph.tagName.toLowerCase()).toBe('svg');
    expect(glyph.getAttribute('data-roll')).toBe('1.0');
    expect(container.querySelector('.attitude-scene')).toBeNull();
    expect(container.textContent).toContain('1.0°');
    expect(container.textContent).toContain('-2.0°');
    expect(container.textContent).toContain('3.0°');
    expect(container.textContent).toContain('Accel');
    expect(container.textContent).toContain('Gyro');
  });

  it('shows summary quick actions only for the board’s capabilities', async () => {
    const onSend = vi.fn();
    const onOpen = vi.fn();
    const onCamera = vi.fn();
    const onVolume = vi.fn();
    const base = {
      online: true,
      canAudio: false,
      canCamera: false,
      canBacklight: false,
      canBrightness: false,
      onSend,
      onOpen,
      onCamera,
      onVolume,
    };
    const bare: DeviceState = { ...state, backed: 0, roles: [] };
    const { rerender } = render(
      <MantineProvider>
        <DeviceSummaryActions state={bare} {...base} />
      </MantineProvider>,
    );
    expect(screen.queryByRole('button', { name: 'Quick controls' })).toBeNull();

    rerender(
      <MantineProvider>
        <DeviceSummaryActions
          state={bare}
          {...base}
          canAudio
          canCamera
        />
      </MantineProvider>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Quick controls' }));
    expect(screen.queryByRole('button', { name: 'Play a prompt tone' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Mute' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Lights on' })).toBeNull();
    fireEvent.click(await screen.findByRole('button', { name: 'Open audio' }));
    fireEvent.click(screen.getByRole('button', { name: 'Open camera' }));
    expect(onOpen).toHaveBeenCalledWith('audio');
    expect(onCamera).toHaveBeenCalledTimes(1);
    expect(onSend).not.toHaveBeenCalled();
    expect(onVolume).not.toHaveBeenCalled();
  });

  it('adjusts device speaker volume from the quick controls popover', async () => {
    const onVolume = vi.fn();
    render(
      <MantineProvider>
        <DeviceSummaryActions
          state={state}
          online
          canAudio={false}
          canCamera={false}
          canBacklight={false}
          canBrightness={false}
          onSend={vi.fn()}
          onOpen={vi.fn()}
          onCamera={vi.fn()}
          onVolume={onVolume}
        />
      </MantineProvider>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Quick controls' }));
    expect(await screen.findByText('Device speaker volume')).toBeTruthy();
    expect(screen.getByText('60%')).toBeTruthy();
    const volume = screen.getByRole('slider', { name: 'Device speaker volume' });
    fireEvent.keyDown(volume, { key: 'ArrowRight' });
    await waitFor(() => expect(onVolume).toHaveBeenCalledWith(61));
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

  it('renders a single-row mini player for idle and selected media', async () => {
    const sendAction = vi.fn(() => true);
    const toggleFile = vi.fn(async () => {});
    const stopFile = vi.fn();
    const seekFile = vi.fn();
    const controller = {
      getSession: () => ({ sendAction }),
      chooseFile: vi.fn(),
      toggleFile,
      stopFile,
      seekFile,
      setDeviceVolume: vi.fn(),
    } as unknown as MediaController;
    const onOpenMedia = vi.fn();
    const props = {
      controller,
      state,
      online: true,
      canAudio: true,
      canCamera: true,
      scope: entry.address,
      onOpenMedia,
    };
    const { rerender } = render(
      <MantineProvider>
        <DeviceMiniPlayer {...props} media={media()} />
      </MantineProvider>,
    );
    expect(screen.getByRole('region', { name: 'Media' })).toBeTruthy();
    expect(screen.getByText('Media · No media file selected')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Choose file' })).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Play on device' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Open media' }));
    expect(onOpenMedia).toHaveBeenCalledWith('audio');

    rerender(
      <MantineProvider>
        <DeviceMiniPlayer
          {...props}
          media={media({
            file: new File(['x'], 'prompt.ogg'),
            fileName: 'prompt.ogg',
            fileEnvelope: [0.2, 1],
            filePlaying: true,
            filePosition: 42,
            fileElapsed: 12_000,
            fileTotal: 60_000,
          })}
        />
      </MantineProvider>,
    );
    expect(screen.getByText('prompt.ogg')).toBeTruthy();
    const slider = screen.getByRole('slider', { name: 'File playback progress: prompt.ogg' });
    expect(slider.getAttribute('aria-valuenow')).toBe('42');
    fireEvent.keyDown(slider, { key: 'ArrowRight' });
    expect(seekFile).toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Pause' }));
    expect(toggleFile).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole('button', { name: 'Stop' }));
    expect(stopFile).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole('button', { name: 'Device speaker volume' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Mute' }));
    expect(sendAction).toHaveBeenCalledWith({
      op: 'playback',
      action: 'mute',
      muted: true,
    });
  });

  it('shows active task counts in the header and stops tasks from the popover', async () => {
    const onStopTask = vi.fn();
    const onStopFile = vi.fn();
    const onStopAll = vi.fn();
    const base = {
      history: new DeviceHistory(),
      online: true,
      onStopTask,
      onStopFile,
      onStopAll,
    };
    const { rerender } = render(
      <MantineProvider>
        <DeviceTaskIndicator {...base} media={media()} state={state} />
      </MantineProvider>,
    );
    const idle = screen.getByRole('button', { name: 'Active tasks' });
    expect(idle).toBeTruthy();
    expect(idle.querySelector('.card-task-count')).toBeNull();
    fireEvent.click(idle);
    expect(await screen.findByText('No active media tasks')).toBeTruthy();
    fireEvent.click(idle);

    rerender(
      <MantineProvider>
        <DeviceTaskIndicator
          {...base}
          media={media({ listening: true, fileName: 'prompt.ogg' })}
          state={{ ...state, playback: 1 }}
        />
      </MantineProvider>,
    );
    fireEvent.click(screen.getByRole('button', { name: '2 active tasks' }));
    expect(await screen.findByRole('button', { name: 'Stop tasks' })).toBeTruthy();
    expect(screen.getByText('Device playback')).toBeTruthy();
    const stops = screen.getAllByRole('button', { name: 'Stop' });
    expect(stops.length).toBeGreaterThan(0);
    fireEvent.click(stops[0]!);
    expect(onStopTask).toHaveBeenCalledWith('listen');
    fireEvent.click(screen.getByRole('button', { name: 'Stop tasks' }));
    expect(onStopAll).toHaveBeenCalledTimes(1);
  });

  it('shows transient command feedback inline for each scope', () => {
    render(
      <MantineProvider>
        <CommandFeedback scope={entry.address} />
      </MantineProvider>,
    );
    expect(screen.queryByText('sent')).toBeNull();
    act(() => {
      flashFeedback(entry.address, 'matrix.feedback.sent', 'ok');
    });
    const feedback = screen.getByText('sent');
    expect(feedback.closest('.command-feedback')?.getAttribute('data-tone')).toBe('ok');
    act(() => {
      clearFeedback();
    });
    expect(screen.queryByText('sent')).toBeNull();
  });
});
