import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import type { ReactElement } from 'react';
import { BacklightSection } from '../src/components/workspace/DisplayPanel';
import {
  MediaPlaybackSection,
  MediaVideoSection,
  MicSection,
} from '../src/components/workspace/MediaPanel';
import type { DeviceEntry } from '../src/devices';
import { loadAudioSourceCollapsed, loadAudioSourcePrefs } from '../src/layout';
import {
  disposeMediaControllers,
  mediaControllerFor,
} from '../src/mediaController';
import { BACKED } from '../src/schemas';
import type { DeviceSession, DeviceSnapshot } from '../src/session';
import { state } from './fixtures';

const entry: DeviceEntry = {
  address: 'http://192.168.1.20',
  key: 'ABCD2345',
  addedAt: 1,
};

class FakeSession {
  readonly fields: Array<{ fields: string[] | null; owner: string }> = [];
  readonly media: unknown[] = [];
  readonly actions: unknown[] = [];
  private listeners = new Set<() => void>();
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
  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };
  setFields = (fields: string[] | null, owner = 'page') => {
    this.fields.push({ fields, owner });
  };
  clearFields = () => {};
  sendMedia = (options: unknown) => {
    this.media.push(options);
    return true;
  };
  sendAction = (action: unknown) => {
    this.actions.push(action);
    return true;
  };
  openVideo = () => {};
  closeVideo = () => {};
  flushSpeaker = () => true;
  sendBinary = () => true;
  sendVideo = () => true;
  onBinary = () => () => {};
  onVideoBinary = () => () => {};
}

function session(overrides?: Partial<DeviceSnapshot>): DeviceSession {
  const fake = new FakeSession();
  if (overrides) {
    fake.snapshot = { ...fake.snapshot, ...overrides };
  }
  return fake as unknown as DeviceSession;
}

function renderWithMantine(ui: ReactElement) {
  return render(<MantineProvider env="test">{ui}</MantineProvider>);
}

beforeEach(async () => {
  await import('../src/i18n');
  localStorage.clear();
});

afterEach(() => {
  cleanup();
  disposeMediaControllers();
  vi.restoreAllMocks();
});

describe('device card media sections', () => {
  it('drops the current-page readout from the display backlight section', () => {
    renderWithMantine(
      <BacklightSection state={state} send={() => {}} online />,
    );
    expect(screen.getByText('Screen backlight')).toBeTruthy();
    expect(screen.queryByText('Current page')).toBeNull();
    expect(screen.queryByText('home')).toBeNull();
  });

  it('adds the microphone source on demand and stops it when its card is removed', async () => {
    const device = session();
    const controller = mediaControllerFor(device);
    const talk = vi.spyOn(controller, 'setTalking').mockResolvedValue();
    const clear = vi
      .spyOn(controller, 'clearFile')
      .mockImplementation(() => {});
    renderWithMantine(
      <MediaPlaybackSection
        session={device}
        state={state}
        send={() => {}}
        online
      />,
    );

    expect(screen.getByText('File playback')).toBeTruthy();
    expect(document.querySelector('[data-source="mic"]')).toBeNull();
    expect(talk).not.toHaveBeenCalled();

    fireEvent.click(screen.getByLabelText('Add source'));
    fireEvent.click(await screen.findByText('This microphone'));
    await waitFor(() =>
      expect(document.querySelector('[data-source="mic"]')).toBeTruthy(),
    );
    expect(loadAudioSourcePrefs(entry.address)).toEqual(['file', 'mic']);
    expect(talk).not.toHaveBeenCalled();

    fireEvent.click(
      screen.getByRole('switch', { name: /Stream to device speaker/ }),
    );
    await waitFor(() => expect(talk).toHaveBeenCalledWith(true));

    fireEvent.click(screen.getByLabelText('Remove This microphone'));
    await waitFor(() =>
      expect(document.querySelector('[data-source="mic"]')).toBeNull(),
    );
    expect(talk).toHaveBeenCalledWith(false);

    fireEvent.click(screen.getByLabelText('Remove File playback'));
    await waitFor(() =>
      expect(
        screen.getByText('No sources yet; use + above to add one.'),
      ).toBeTruthy(),
    );
    expect(clear).toHaveBeenCalledTimes(1);
    expect(loadAudioSourcePrefs(entry.address)).toEqual([]);
  });

  it('adds the prompt-tone source card with five trigger buttons and no + submenu', async () => {
    const device = session();
    const send = vi.fn();
    renderWithMantine(
      <MediaPlaybackSection
        session={device}
        state={state}
        send={send}
        online
      />,
    );

    expect(screen.queryByText('Prompt tones')).toBeNull();
    expect(screen.getByText('Sources')).toBeTruthy();
    fireEvent.click(screen.getByLabelText('Add source'));
    fireEvent.click(await screen.findByText('Prompt tones'));
    await waitFor(() =>
      expect(document.querySelector('[data-source="tone"]')).toBeTruthy(),
    );
    expect(loadAudioSourcePrefs(entry.address)).toEqual(['file', 'tone']);

    for (const [label, tone] of [
      ['Tap', 'tap'],
      ['Notice', 'notice'],
      ['Warn', 'warn'],
      ['Error', 'error'],
      ['Rise', 'rise'],
    ] as const) {
      fireEvent.click(screen.getByRole('button', { name: label }));
      expect(send).toHaveBeenLastCalledWith({
        op: 'playback',
        action: 'play',
        sound: tone,
      });
    }
    expect(screen.queryByRole('menuitem', { name: 'Tap' })).toBeNull();

    fireEvent.click(screen.getByLabelText('Remove Prompt tones'));
    await waitFor(() =>
      expect(document.querySelector('[data-source="tone"]')).toBeNull(),
    );
    expect(loadAudioSourcePrefs(entry.address)).toEqual(['file']);
  });

  it('renders the microphone section and stored recordings like the file player', async () => {
    const micState = {
      ...state,
      backed: state.backed | BACKED.recording,
      level: 321,
      recordings: [{ id: 2, ms: 1_500, bytes: 4_096 }],
    };
    const device = session({ state: micState });
    const controller = mediaControllerFor(device);
    const setListening = vi
      .spyOn(controller, 'setListening')
      .mockImplementation(() => {});
    renderWithMantine(
      <MicSection session={device} state={micState} send={() => {}} online />,
    );

    expect(screen.getByText('Device microphone')).toBeTruthy();
    expect(
      screen.getByText(/idle · Frame 20 ms · Live 24 kbit\/s · Level 321 LSB/),
    ).toBeTruthy();
    expect(
      screen.getByRole('button', { name: 'Hear the device microphone' }),
    ).toBeTruthy();
    expect(screen.queryByRole('switch')).toBeNull();
    expect(screen.queryByText('Audio level')).toBeNull();
    expect(screen.queryByText('A-weighted microphone RMS, in LSB.')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'About audio level' }));
    expect(
      await screen.findByText('A-weighted microphone RMS, in LSB.'),
    ).toBeTruthy();
    expect(screen.queryByText('Device recordings')).toBeNull();
    expect(screen.queryByText('Recording 2')).toBeNull();
    const listToggle = screen.getByRole('button', { name: 'View recordings' });
    expect(listToggle.getAttribute('aria-expanded')).toBe('false');
    fireEvent.click(listToggle);
    expect(await screen.findByText('Recording 2')).toBeTruthy();
    expect(
      screen
        .getByRole('button', { name: 'Hide recordings' })
        .getAttribute('aria-expanded'),
    ).toBe('true');
    expect(screen.getByText('0:01 · 4 KiB')).toBeTruthy();
    expect(
      screen.getByRole('button', { name: 'Start recording' }),
    ).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Play locally' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Play on device' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Download' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Delete' })).toBeTruthy();
    expect(document.querySelector('.mic-meter')).toBeNull();
    expect(
      document.querySelector('.mic-spectrum[data-live="false"]'),
    ).toBeTruthy();
    expect(
      document.querySelector(
        '.media-source-card[data-source="device-mic"] .audio-player-row',
      ),
    ).toBeTruthy();
    expect(
      document.querySelector('.recording-item .audio-player-row'),
    ).toBeTruthy();
    expect(
      document.querySelector('.recording-item .audio-player-icon'),
    ).toBeTruthy();
    expect(screen.queryByText(/Device-side capture switch/)).toBeNull();

    fireEvent.click(
      screen.getByRole('button', { name: 'Hear the device microphone' }),
    );
    expect(setListening).toHaveBeenCalledWith(true);

    fireEvent.click(screen.getByRole('button', { name: 'Start recording' }));
    await waitFor(() =>
      expect(
        screen.getByRole('button', { name: 'Stop recording' }),
      ).toBeTruthy(),
    );
  });

  it('marks the active recording target and locks device playback while recording', async () => {
    const micState = {
      ...state,
      backed: state.backed | BACKED.recording,
      level: 321,
      recordings: [{ id: 2, ms: 1_500, bytes: 4_096 }],
    };
    const device = session({ state: micState });
    renderWithMantine(
      <MicSection session={device} state={micState} send={() => {}} online />,
    );
    const openList = async () => {
      if (!screen.queryByText('Recording 2')) {
        fireEvent.click(
          screen.getByRole('button', { name: 'View recordings' }),
        );
      }
      await screen.findByText('Recording 2');
      return document.querySelector('.recording-item[data-recording="2"]');
    };
    let row = await openList();

    fireEvent.click(screen.getByRole('button', { name: 'Play locally' }));
    expect(row?.getAttribute('data-playing')).toBe('local');
    expect(
      screen.getByRole('button', { name: 'Stop local playback' }),
    ).toBeTruthy();
    fireEvent.click(
      screen.getByRole('button', { name: 'Stop local playback' }),
    );
    expect(row?.getAttribute('data-playing')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Play on device' }));
    expect(row?.getAttribute('data-playing')).toBe('device');
    expect(screen.getByRole('button', { name: 'Stop playback' })).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Hide recordings' }));
    await waitFor(() => expect(screen.queryByText('Recording 2')).toBeNull());
    row = await openList();
    expect(row?.getAttribute('data-playing')).toBe('device');
    expect(screen.getByRole('button', { name: 'Stop playback' })).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Start recording' }));
    row = await openList();
    expect(row?.getAttribute('data-playing')).toBeNull();
    expect(
      screen.getByText('Stop recording before playing recordings.'),
    ).toBeTruthy();
    const devicePlay = screen.getByRole('button', {
      name: 'Play on device',
    }) as HTMLButtonElement;
    expect(devicePlay.disabled).toBe(true);

    fireEvent.click(screen.getByRole('button', { name: 'Play locally' }));
    expect(row?.getAttribute('data-playing')).toBe('local');
    expect(
      (
        screen.getByRole('button', {
          name: 'Play on device',
        }) as HTMLButtonElement
      ).disabled,
    ).toBe(true);
  });

  it('collapses volume and level help into the more menu on a narrow mic row', async () => {
    const descriptor = Object.getOwnPropertyDescriptor(
      HTMLElement.prototype,
      'clientWidth',
    );
    Object.defineProperty(HTMLElement.prototype, 'clientWidth', {
      configurable: true,
      get: () => 220,
    });
    try {
      const micState = {
        ...state,
        backed: state.backed | BACKED.recording,
        level: 321,
        recordings: [{ id: 2, ms: 1_500, bytes: 4_096 }],
      };
      const device = session({ state: micState });
      renderWithMantine(
        <MicSection session={device} state={micState} send={() => {}} online />,
      );
      await waitFor(() =>
        expect(
          screen.queryByRole('button', { name: 'About audio level' }),
        ).toBeNull(),
      );
      expect(
        screen.queryByRole('button', { name: 'Browser volume' }),
      ).toBeNull();
      expect(
        screen.getByRole('button', { name: 'Hear the device microphone' }),
      ).toBeTruthy();
      expect(
        screen.getByRole('button', { name: 'Start recording' }),
      ).toBeTruthy();
      const listToggle = screen.getByRole('button', {
        name: 'View recordings',
      });
      expect(listToggle).toBeTruthy();

      fireEvent.click(screen.getByRole('button', { name: 'More actions' }));
      expect(
        await screen.findByRole('button', { name: 'Browser volume' }),
      ).toBeTruthy();
      fireEvent.click(
        screen.getByRole('button', { name: 'About audio level' }),
      );
      expect(
        await screen.findByText('A-weighted microphone RMS, in LSB.'),
      ).toBeTruthy();
      fireEvent.click(screen.getByRole('button', { name: 'Back' }));
      fireEvent.click(
        await screen.findByRole('button', { name: 'Browser volume' }),
      );
      expect(
        await screen.findByText(/Only changes the device microphone/),
      ).toBeTruthy();
    } finally {
      if (descriptor) {
        Object.defineProperty(HTMLElement.prototype, 'clientWidth', descriptor);
      } else {
        delete (HTMLElement.prototype as { clientWidth?: number }).clientWidth;
      }
    }
  });

  it('shows only the recordings area with the record button when audio listening is absent', async () => {
    const recordOnly = {
      ...state,
      backed: BACKED.recording,
      recordings: [],
    };
    const device = session({ state: recordOnly });
    renderWithMantine(
      <MicSection session={device} state={recordOnly} send={() => {}} online />,
    );

    expect(screen.getByText('Device recordings')).toBeTruthy();
    expect(screen.queryByText('No saved recordings yet.')).toBeNull();
    expect(
      screen.getByRole('button', { name: 'View recordings' }),
    ).toBeTruthy();
    expect(
      screen.getByRole('button', { name: 'Start recording' }),
    ).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'View recordings' }));
    expect(await screen.findByText('No saved recordings yet.')).toBeTruthy();
    expect(screen.queryByText('Device microphone')).toBeNull();
    expect(screen.queryByText('Audio level')).toBeNull();
    expect(document.querySelector('.mic-spectrum')).toBeNull();
    expect(
      document.querySelector('.media-recorder > .audio-player-row'),
    ).toBeNull();
  });

  it('paginates recordings four per page and keeps the page across collapse', async () => {
    const micState = {
      ...state,
      backed: state.backed | BACKED.recording,
      recordings: Array.from({ length: 6 }, (_, index) => ({
        id: index + 1,
        ms: 1_500,
        bytes: 4_096,
      })),
    };
    const device = session({ state: micState });
    const actions = (device as unknown as FakeSession).actions;
    renderWithMantine(
      <MicSection session={device} state={micState} send={() => {}} online />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'View recordings' }));
    expect(await screen.findByText('Recording 1')).toBeTruthy();
    expect(actions).toContainEqual({ op: 'recording', action: 'refresh' });
    expect(
      document.querySelector('.recordings-inline')
        ?.firstElementChild?.classList.contains('recording-pager'),
    ).toBe(true);
    expect(screen.getByText('Recording 4')).toBeTruthy();
    expect(screen.queryByText('Recording 5')).toBeNull();
    expect(screen.getByText('6 recordings · Page 1/2')).toBeTruthy();
    const previous = screen.getByRole('button', {
      name: 'Previous page',
    }) as HTMLButtonElement;
    const next = screen.getByRole('button', {
      name: 'Next page',
    }) as HTMLButtonElement;
    expect(previous.disabled).toBe(true);
    expect(next.disabled).toBe(false);

    fireEvent.click(next);
    expect(await screen.findByText('Recording 5')).toBeTruthy();
    expect(screen.getByText('Recording 6')).toBeTruthy();
    expect(screen.queryByText('Recording 1')).toBeNull();
    expect(screen.getByText('6 recordings · Page 2/2')).toBeTruthy();
    expect(
      (
        screen.getByRole('button', {
          name: 'Previous page',
        }) as HTMLButtonElement
      ).disabled,
    ).toBe(false);
    expect(
      (
        screen.getByRole('button', {
          name: 'Next page',
        }) as HTMLButtonElement
      ).disabled,
    ).toBe(true);

    const row = document.querySelector(
      '.recording-item[data-recording="5"]',
    ) as HTMLElement;
    fireEvent.click(
      row.querySelector(
        'button[aria-label="Play on device"]',
      ) as HTMLButtonElement,
    );
    expect(row.getAttribute('data-playing')).toBe('device');

    fireEvent.click(screen.getByRole('button', { name: 'Hide recordings' }));
    await waitFor(() => expect(screen.queryByText('Recording 5')).toBeNull());
    fireEvent.click(screen.getByRole('button', { name: 'View recordings' }));
    expect(await screen.findByText('Recording 5')).toBeTruthy();
    expect(screen.getByText('6 recordings · Page 2/2')).toBeTruthy();
    expect(
      document
        .querySelector('.recording-item[data-recording="5"]')
        ?.getAttribute('data-playing'),
    ).toBe('device');
    expect(
      actions.filter(
        (action) =>
          typeof action === 'object' &&
          action !== null &&
          (action as { action?: string }).action === 'refresh',
      ),
    ).toHaveLength(2);
  });

  it('lets the recordings page size switch from four to eight at the top', async () => {
    const micState = {
      ...state,
      backed: state.backed | BACKED.recording,
      recordings: Array.from({ length: 8 }, (_, index) => ({
        id: index + 1,
        ms: 1_500,
        bytes: 4_096,
      })),
    };
    const device = session({ state: micState });
    renderWithMantine(
      <MicSection session={device} state={micState} send={() => {}} online />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'View recordings' }));
    expect(await screen.findByText('Recording 1')).toBeTruthy();
    expect(screen.getByText('8 recordings · Page 1/2')).toBeTruthy();
    const size = screen.getByRole('combobox', { name: 'Per page' });
    expect((size as HTMLInputElement).value).toBe('4');

    fireEvent.click(size);
    fireEvent.click(await screen.findByRole('option', { name: '8' }));
    await waitFor(() =>
      expect(screen.getByText('8 recordings · Page 1/1')).toBeTruthy(),
    );
    expect(screen.getByText('Recording 8')).toBeTruthy();
    expect((size as HTMLInputElement).value).toBe('8');

    fireEvent.click(screen.getByRole('button', { name: 'Hide recordings' }));
    await waitFor(() => expect(screen.queryByText('Recording 8')).toBeNull());
    fireEvent.click(screen.getByRole('button', { name: 'View recordings' }));
    expect(await screen.findByText('Recording 8')).toBeTruthy();
    expect(screen.getByText('8 recordings · Page 1/1')).toBeTruthy();
    expect(
      (
        screen.getByRole('combobox', {
          name: 'Per page',
        }) as HTMLInputElement
      ).value,
    ).toBe('8');
  });

  it('reorders audio sources with the header arrow buttons', async () => {
    const device = session();
    renderWithMantine(
      <MediaPlaybackSection
        session={device}
        state={state}
        send={() => {}}
        online
      />,
    );

    fireEvent.click(screen.getByLabelText('Add source'));
    fireEvent.click(await screen.findByText('This microphone'));
    await waitFor(() =>
      expect(document.querySelector('[data-source="mic"]')).toBeTruthy(),
    );

    expect(screen.queryByLabelText('Reorder')).toBeNull();
    fireEvent.click(screen.getByLabelText('Move File playback down'));
    await waitFor(() =>
      expect(loadAudioSourcePrefs(entry.address)).toEqual(['mic', 'file']),
    );
  });

  it('collapses and expands an audio source card and persists the state', async () => {
    const device = session();
    renderWithMantine(
      <MediaPlaybackSection
        session={device}
        state={state}
        send={() => {}}
        online
      />,
    );

    expect(document.querySelector('.audio-player-row')).toBeTruthy();
    fireEvent.click(screen.getByLabelText('Collapse File playback'));
    await waitFor(() =>
      expect(document.querySelector('.audio-player-row')).toBeNull(),
    );
    expect(screen.getByLabelText('Expand File playback')).toBeTruthy();
    expect(loadAudioSourceCollapsed(entry.address)).toEqual(['file']);

    fireEvent.click(screen.getByLabelText('Expand File playback'));
    await waitFor(() =>
      expect(document.querySelector('.audio-player-row')).toBeTruthy(),
    );
    expect(loadAudioSourceCollapsed(entry.address)).toEqual([]);
  });

  it('keeps video previews unmounted until a source is turned on', async () => {
    const device = session();
    const { container } = renderWithMantine(
      <MediaVideoSection
        session={device}
        state={state}
        send={() => {}}
        online
      />,
    );
    const deviceCard = container.querySelector('[data-source="device-camera"]');
    const browserCard = container.querySelector(
      '[data-source="browser-camera"]',
    );

    expect(deviceCard).toBeTruthy();
    expect(browserCard).toBeTruthy();
    expect(deviceCard?.textContent).toContain('Device → browser');
    expect(browserCard?.textContent).toContain('Browser → device');
    expect(screen.queryByText('Video sources')).toBeNull();
    expect(container.querySelectorAll('.mantine-Select-root')).toHaveLength(0);
    expect(container.querySelector('canvas')).toBeNull();
    expect(container.querySelector('video')).toBeNull();

    fireEvent.click(
      screen.getByRole('switch', { name: 'Watch the device camera' }),
    );
    await waitFor(() => expect(container.querySelector('canvas')).toBeTruthy());
    expect(container.querySelectorAll('.mantine-Select-root')).toHaveLength(1);

    fireEvent.click(
      screen.getByRole('switch', { name: 'Watch the device camera' }),
    );
    await waitFor(() => expect(container.querySelector('canvas')).toBeNull());
    expect(container.querySelectorAll('.mantine-Select-root')).toHaveLength(0);
  });
});
