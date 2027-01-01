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
  MediaPanel,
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
import { MediaSession } from '../src/media';
import { PlaylistRepository } from '../src/playlistStore';
import { clearFeedback, getFeedback } from '../src/feedback';
import {
  FakeFileHandle,
  MemoryPlaylistStorage,
  addInput,
  asFileHandle,
  makeFile,
  makeMeta,
} from './playlistFixtures';
import { BACKED } from '../src/schemas';
import type { DeviceSession, DeviceSnapshot } from '../src/session';
import { makeEntry, state } from './fixtures';

const entry: DeviceEntry = makeEntry({ addresses: ['http://192.168.1.20'], addedAt: 1 });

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
    serverPauseUntil: null,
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
  clearFeedback();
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

  it('queues multiple files and a folder from the file source card', async () => {
    const device = session();
    const controller = mediaControllerFor(device);
    vi.spyOn(MediaSession.prototype, 'fileWaveform').mockResolvedValue([0.5, 1]);
    renderWithMantine(
      <MediaPlaybackSection
        session={device}
        state={state}
        send={() => {}}
        online
      />,
    );
    const card = document.querySelector('[data-source="file"]') as HTMLElement;
    const inputs = card.querySelectorAll<HTMLInputElement>(
      'input[type="file"]',
    );
    expect(inputs).toHaveLength(2);
    expect(inputs[0]?.multiple).toBe(true);
    expect(inputs[0]?.accept).toBe('audio/*');
    expect(inputs[1]?.multiple).toBe(true);
    expect(
      (inputs[1] as (HTMLInputElement & { webkitdirectory: boolean }) | undefined)
        ?.webkitdirectory,
    ).toBe(true);

    const relative = (name: string, path: string) => {
      const file = new File([name], name, { type: 'audio/mpeg' });
      Object.defineProperty(file, 'webkitRelativePath', { value: path });
      return file;
    };
    const files = [
      relative('03.mp3', 'Set/03.mp3'),
      relative('01.mp3', 'Set/01.mp3'),
      relative('02.mp3', 'Set/02.mp3'),
    ];
    fireEvent.change(inputs[1]!, { target: { files } });
    await waitFor(() =>
      expect(card.querySelectorAll('.audio-playlist-item')).toHaveLength(3),
    );
    expect(card.querySelector('.audio-player-copy')?.textContent).toContain(
      '01.mp3',
    );
    expect(card.querySelector('.audio-player-copy')?.textContent).toContain(
      '1 / 3',
    );
    expect(controller.getSnapshot().playlist.map((track) => track.path)).toEqual(
      ['Set/01.mp3', 'Set/02.mp3', 'Set/03.mp3'],
    );

    fireEvent.click(screen.getByLabelText('Next track'));
    await waitFor(() =>
      expect(card.querySelector('.audio-player-copy')?.textContent).toContain(
        '02.mp3',
      ),
    );
    expect(card.querySelector('.is-current')?.textContent).toContain('02.mp3');

    fireEvent.click(screen.getByLabelText('Remove 01.mp3'));
    await waitFor(() =>
      expect(card.querySelectorAll('.audio-playlist-item')).toHaveLength(2),
    );
    expect(controller.getSnapshot().playlist.map((track) => track.name)).toEqual(
      ['02.mp3', '03.mp3'],
    );

    fireEvent.click(screen.getByRole('button', { name: 'More actions' }));
    fireEvent.click(
      await screen.findByRole('button', { name: 'Clear playlist' }),
    );
    await waitFor(() =>
      expect(card.querySelector('.audio-playlist')).toBeNull(),
    );
    expect(card.querySelector('.audio-player-copy')?.textContent).toContain(
      'No file selected',
    );
  });

  it('keeps the file header reorder controls and shows playback actions in the main row', async () => {
    const device = session();
    renderWithMantine(
      <MediaPlaybackSection
        session={device}
        state={state}
        send={() => {}}
        online
      />,
    );
    const card = document.querySelector('[data-source="file"]') as HTMLElement;
    expect(
      Array.from(
        card.querySelectorAll('.media-source-controls button'),
        (button) => button.getAttribute('aria-label'),
      ),
    ).toEqual([
      'Collapse File playback',
      'Move File playback up',
      'Move File playback down',
      'Remove File playback',
    ]);
    expect(
      Array.from(
        card.querySelectorAll('.audio-player-actions > button'),
        (button) => button.getAttribute('aria-label'),
      ),
    ).toEqual([
      'Add audio',
      'Previous track',
      'Play on device',
      'Next track',
      'Stop',
      'Advanced parameters',
      'Waveform style',
      'More actions',
    ]);

    fireEvent.click(screen.getByRole('button', { name: 'Add audio' }));
    expect(
      await screen.findByRole('menuitem', { name: 'Add files' }),
    ).toBeTruthy();
    expect(screen.getByRole('menuitem', { name: 'Add folder' })).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'More actions' }));
    const menu = document.querySelector('.media-more-list') as HTMLElement;
    expect(
      Array.from(menu.querySelectorAll('button'), (button) =>
        button.getAttribute('aria-label'),
      ),
    ).toEqual(['Remove File playback', 'Clear playlist']);
  });

  it('applies every file transport setting from the advanced popover', async () => {
    const device = session();
    const controller = mediaControllerFor(device);
    renderWithMantine(
      <MediaPlaybackSection
        session={device}
        state={state}
        send={() => {}}
        online
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Advanced parameters' }));

    const choose = async (label: string, option: string) => {
      const select = await screen.findByRole('combobox', { name: label });
      fireEvent.mouseDown(select);
      fireEvent.click(select);
      const item = await screen.findByRole('option', { name: option });
      fireEvent.mouseDown(item);
      fireEvent.mouseUp(item);
      fireEvent.click(item);
    };

    await choose('Packets per batch', '200');
    await waitFor(() =>
      expect(controller.getSnapshot().audioConfig.fileBatch).toBe(200),
    );
    await choose('Frame duration', '40 ms');
    await waitFor(() =>
      expect(controller.getSnapshot().audioConfig.frameMs).toBe(40),
    );
    await choose('File playback bitrate', '96 kbit/s');
    await waitFor(() =>
      expect(controller.getSnapshot().audioConfig.fileBitrate).toBe(96_000),
    );
    expect(
      (screen.getByRole('combobox', {
        name: 'Packets per batch',
      }) as HTMLInputElement).value,
    ).toBe('200');
  });

  it('applies live voice settings from the microphone advanced popover', async () => {
    const device = session();
    const controller = mediaControllerFor(device);
    renderWithMantine(
      <MediaPlaybackSection
        session={device}
        state={state}
        send={() => {}}
        online
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Add source' }));
    fireEvent.click(
      await screen.findByRole('menuitem', { name: 'This microphone' }),
    );
    const card = document.querySelector('[data-source="mic"]') as HTMLElement;
    fireEvent.click(
      card.querySelector(
        'button[aria-label="Advanced parameters"]',
      ) as HTMLButtonElement,
    );

    const choose = async (label: string, option: string) => {
      const select = await screen.findByRole('combobox', { name: label });
      fireEvent.mouseDown(select);
      fireEvent.click(select);
      const item = await screen.findByRole('option', { name: option });
      fireEvent.mouseDown(item);
      fireEvent.mouseUp(item);
      fireEvent.click(item);
    };

    await choose('Frame duration', '40 ms');
    await waitFor(() =>
      expect(controller.getSnapshot().audioConfig.frameMs).toBe(40),
    );
    await choose('Live voice bitrate', '32 kbit/s');
    await waitFor(() =>
      expect(controller.getSnapshot().audioConfig.liveBitrate).toBe(32_000),
    );
  });

  it('keeps only add, play and more on a narrow card and folds navigation into the menu', async () => {
    const descriptor = Object.getOwnPropertyDescriptor(
      HTMLElement.prototype,
      'clientWidth',
    );
    Object.defineProperty(HTMLElement.prototype, 'clientWidth', {
      configurable: true,
      // A 4-column card at the 1320px workspace width yields a 253px row.
      get: () => 253,
    });
    try {
      const device = session();
      renderWithMantine(
        <MediaPlaybackSection
          session={device}
          state={state}
          send={() => {}}
          online
        />,
      );
      const card = document.querySelector('[data-source="file"]') as HTMLElement;
      await waitFor(() =>
        expect(card.querySelector('.audio-player-row.is-narrow')).toBeTruthy(),
      );
      expect(
        Array.from(
          card.querySelectorAll('.audio-player-actions > button'),
          (button) => button.getAttribute('aria-label'),
        ),
      ).toEqual(['Add audio', 'Play on device', 'More actions']);

      fireEvent.click(screen.getByRole('button', { name: 'More actions' }));
      const menu = document.querySelector('.media-more-list') as HTMLElement;
      expect(
        Array.from(menu.querySelectorAll('button'), (button) =>
          button.getAttribute('aria-label'),
        ),
      ).toEqual([
        'Previous track',
        'Next track',
        'Stop',
        'Advanced parameters',
        'Waveform style',
        'Remove File playback',
        'Clear playlist',
      ]);
      expect(
        screen
          .getByRole('button', { name: 'Next track' })
          .hasAttribute('disabled'),
      ).toBe(true);
      fireEvent.click(
        await screen.findByRole('button', { name: 'Advanced parameters' }),
      );
      expect(
        await screen.findByRole('button', { name: 'Back' }),
      ).toBeTruthy();
      fireEvent.click(screen.getByRole('button', { name: 'Back' }));
      fireEvent.click(
        await screen.findByRole('button', { name: 'Waveform style' }),
      );
      expect(
        await screen.findByRole('button', { name: 'Back' }),
      ).toBeTruthy();
      expect(document.querySelector('.waveform-style-option')).toBeTruthy();
    } finally {
      if (descriptor) {
        Object.defineProperty(HTMLElement.prototype, 'clientWidth', descriptor);
      } else {
        delete (HTMLElement.prototype as { clientWidth?: number }).clientWidth;
      }
    }
  });

  it('keeps six row actions on a medium card and truncates status lines with titles', async () => {
    const descriptor = Object.getOwnPropertyDescriptor(
      HTMLElement.prototype,
      'clientWidth',
    );
    Object.defineProperty(HTMLElement.prototype, 'clientWidth', {
      configurable: true,
      get: () => 340,
    });
    try {
      const device = session();
      const controller = mediaControllerFor(device);
      vi.spyOn(MediaSession.prototype, 'fileWaveform').mockResolvedValue([1]);
      renderWithMantine(
        <MediaPlaybackSection
          session={device}
          state={state}
          send={() => {}}
          online
        />,
      );
      const card = document.querySelector('[data-source="file"]') as HTMLElement;
      await waitFor(() =>
        expect(card.querySelector('.audio-player-row.is-medium')).toBeTruthy(),
      );
      const input = card.querySelector<HTMLInputElement>(
        'input[type="file"]',
      )!;
      fireEvent.change(input, {
        target: {
          files: [new File(['one'], '01.wav', { type: 'audio/wav' })],
        },
      });
      await waitFor(() =>
        expect(card.querySelectorAll('.audio-playlist-item')).toHaveLength(1),
      );
      expect(controller.getSnapshot().playlist).toHaveLength(1);
      expect(
        Array.from(
          card.querySelectorAll('.audio-player-actions > button'),
          (button) => button.getAttribute('aria-label'),
        ),
      ).toEqual([
        'Add audio',
        'Previous track',
        'Play on device',
        'Next track',
        'Stop',
        'More actions',
      ]);
      const statuses = Array.from(
        card.querySelectorAll('.audio-player-status'),
        (node) => ({ text: node.textContent, title: node.getAttribute('title') }),
      );
      expect(statuses).toEqual([
        { text: 'ready · 1 / 1', title: 'ready · 1 / 1' },
        {
          text: 'File 48 kbit/s · Batch 50',
          title: 'File 48 kbit/s · Batch 50',
        },
      ]);

      fireEvent.click(screen.getByRole('button', { name: 'More actions' }));
      const menu = document.querySelector('.media-more-list') as HTMLElement;
      expect(
        Array.from(menu.querySelectorAll('button'), (button) =>
          button.getAttribute('aria-label'),
        ),
      ).toEqual([
        'Advanced parameters',
        'Waveform style',
        'Remove File playback',
        'Clear playlist',
      ]);
    } finally {
      if (descriptor) {
        Object.defineProperty(HTMLElement.prototype, 'clientWidth', descriptor);
      } else {
        delete (HTMLElement.prototype as { clientWidth?: number }).clientWidth;
      }
    }
  });

  it('selects on click, plays on double click or the row play button, and shows two status lines', async () => {
    const device = session();
    const controller = mediaControllerFor(device);
    vi.spyOn(MediaSession.prototype, 'startPlayback').mockImplementation(
      () => {},
    );
    vi.spyOn(MediaSession.prototype, 'stopFile').mockImplementation(() => {});
    vi.spyOn(MediaSession.prototype, 'fileWaveform').mockResolvedValue([0.5, 1]);
    const playFile = vi
      .spyOn(MediaSession.prototype, 'playFile')
      .mockResolvedValue();
    renderWithMantine(
      <MediaPlaybackSection
        session={device}
        state={state}
        send={() => {}}
        online
      />,
    );
    const card = document.querySelector('[data-source="file"]') as HTMLElement;
    const inputs = card.querySelectorAll<HTMLInputElement>(
      'input[type="file"]',
    );
    fireEvent.change(inputs[0]!, {
      target: {
        files: [
          new File(['one'], '01.wav', { type: 'audio/wav' }),
          new File(['two'], '02.wav', { type: 'audio/wav' }),
          new File(['three'], '03.wav', { type: 'audio/wav' }),
        ],
      },
    });
    await waitFor(() =>
      expect(card.querySelectorAll('.audio-playlist-item')).toHaveLength(3),
    );
    const statuses = Array.from(
      card.querySelectorAll('.audio-player-status'),
      (node) => node.textContent,
    );
    expect(statuses).toEqual([
      'ready · 1 / 3',
      'File 48 kbit/s · Batch 50',
    ]);

    fireEvent.click(screen.getByLabelText('Select 02.wav'));
    expect(controller.getSnapshot()).toMatchObject({
      selectedTrackId: controller.getSnapshot().playlist[1]?.id,
      currentTrackId: controller.getSnapshot().playlist[0]?.id,
      filePlaying: false,
    });
    expect(playFile).not.toHaveBeenCalled();
    expect(card.querySelector('.is-selected')?.textContent).toContain('02.wav');
    expect(card.querySelector('.is-current')?.textContent).toContain('01.wav');

    fireEvent.doubleClick(screen.getByLabelText('Select 02.wav'));
    await waitFor(() =>
      expect(controller.getSnapshot()).toMatchObject({
        fileName: '02.wav',
        filePlaying: true,
      }),
    );
    expect(playFile).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByLabelText('Play 03.wav'));
    await waitFor(() =>
      expect(controller.getSnapshot()).toMatchObject({
        fileName: '03.wav',
        filePlaying: true,
      }),
    );
    expect(playFile).toHaveBeenCalledTimes(2);
    await waitFor(() =>
      expect(card.querySelector('.is-current')?.textContent).toContain(
        '03.wav',
      ),
    );
  });

  it('collapses the playlist title, switches modes from the mode menu and scrolls rows into view', async () => {
    const device = session();
    const controller = mediaControllerFor(device);
    vi.spyOn(MediaSession.prototype, 'fileWaveform').mockResolvedValue([1]);
    renderWithMantine(
      <MediaPlaybackSection
        session={device}
        state={state}
        send={() => {}}
        online
      />,
    );
    const card = document.querySelector('[data-source="file"]') as HTMLElement;
    const inputs = card.querySelectorAll<HTMLInputElement>(
      'input[type="file"]',
    );
    fireEvent.change(inputs[0]!, {
      target: {
        files: [
          new File(['one'], '01.wav', { type: 'audio/wav' }),
          new File(['two'], '02.wav', { type: 'audio/wav' }),
        ],
      },
    });
    await waitFor(() =>
      expect(card.querySelectorAll('.audio-playlist-item')).toHaveLength(2),
    );

    fireEvent.click(screen.getByRole('button', { name: 'Collapse playlist' }));
    await waitFor(() =>
      expect(card.querySelector('.audio-playlist-items')).toBeNull(),
    );
    fireEvent.click(screen.getByRole('button', { name: 'Expand playlist' }));
    await waitFor(() =>
      expect(card.querySelectorAll('.audio-playlist-item')).toHaveLength(2),
    );

    fireEvent.click(screen.getByRole('button', { name: 'Play mode' }));
    for (const name of ['In order', 'Repeat all', 'Repeat one', 'Shuffle']) {
      expect(
        await screen.findByRole('menuitem', { name }),
      ).toBeTruthy();
    }
    fireEvent.click(screen.getByRole('menuitem', { name: 'Shuffle' }));
    expect(controller.getSnapshot().playMode).toBe('shuffle');

    const scrollIntoView = vi.mocked(Element.prototype.scrollIntoView);
    scrollIntoView.mockClear();
    fireEvent.click(screen.getByLabelText('Select 02.wav'));
    await waitFor(() =>
      expect(scrollIntoView).toHaveBeenCalledWith({ block: 'nearest' }),
    );
  });

  it('appends files while playing without interrupting and updates the queue status', async () => {
    const device = session();
    const controller = mediaControllerFor(device);
    vi.spyOn(MediaSession.prototype, 'startPlayback').mockImplementation(
      () => {},
    );
    vi.spyOn(MediaSession.prototype, 'stopFile').mockImplementation(() => {});
    vi.spyOn(MediaSession.prototype, 'fileWaveform').mockResolvedValue([1]);
    const playFile = vi
      .spyOn(MediaSession.prototype, 'playFile')
      .mockResolvedValue();
    renderWithMantine(
      <MediaPlaybackSection
        session={device}
        state={state}
        send={() => {}}
        online
      />,
    );
    const card = document.querySelector('[data-source="file"]') as HTMLElement;
    const input = card.querySelector<HTMLInputElement>(
      'input[type="file"]',
    )!;
    fireEvent.change(input, {
      target: {
        files: [
          new File(['one'], '01.wav', { type: 'audio/wav' }),
          new File(['two'], '02.wav', { type: 'audio/wav' }),
        ],
      },
    });
    await waitFor(() =>
      expect(card.querySelectorAll('.audio-playlist-item')).toHaveLength(2),
    );
    fireEvent.click(screen.getByLabelText('Play on device'));
    await waitFor(() =>
      expect(controller.getSnapshot()).toMatchObject({
        fileName: '01.wav',
        filePlaying: true,
      }),
    );

    fireEvent.change(input, {
      target: {
        files: [
          new File(['three'], '03.wav', { type: 'audio/wav' }),
          new File(['notes'], 'notes.txt', { type: 'text/plain' }),
        ],
      },
    });
    await waitFor(() =>
      expect(card.querySelectorAll('.audio-playlist-item')).toHaveLength(3),
    );
    expect(controller.getSnapshot()).toMatchObject({
      fileName: '01.wav',
      filePlaying: true,
    });
    expect(playFile).toHaveBeenCalledTimes(1);
    expect(
      Array.from(
        card.querySelectorAll('.audio-player-status'),
        (node) => node.textContent,
      ),
    ).toEqual(['playing · 1 / 3', 'File 48 kbit/s · Batch 50']);
    expect(getFeedback(controller.deviceId)).toMatchObject({
      message: 'media.addedTracks',
      params: { added: 1, ignored: 1 },
    });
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
    expect(loadAudioSourcePrefs(entry.id)).toEqual(['file', 'mic']);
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
    expect(loadAudioSourcePrefs(entry.id)).toEqual([]);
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
    expect(loadAudioSourcePrefs(entry.id)).toEqual(['file', 'tone']);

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
    expect(loadAudioSourcePrefs(entry.id)).toEqual(['file']);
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
    fireEvent.click(screen.getByRole('button', { name: 'Download' }));
    expect(
      await screen.findByRole('menuitem', { name: 'Source (.vlr)' }),
    ).toBeTruthy();
    expect(screen.getByRole('menuitem', { name: 'WAV' })).toBeTruthy();
    expect(screen.getByRole('menuitem', { name: 'Opus' })).toBeTruthy();
    fireEvent.click(screen.getByRole('menuitem', { name: 'Source (.vlr)' }));
    expect(
      (device as unknown as { actions: unknown[] }).actions,
    ).toContainEqual({ op: 'recording', action: 'download', id: 2 });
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
      expect(loadAudioSourcePrefs(entry.id)).toEqual(['mic', 'file']),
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
    expect(loadAudioSourceCollapsed(entry.id)).toEqual(['file']);

    fireEvent.click(screen.getByLabelText('Expand File playback'));
    await waitFor(() =>
      expect(document.querySelector('.audio-player-row')).toBeTruthy(),
    );
    expect(loadAudioSourceCollapsed(entry.id)).toEqual([]);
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
    expect(container.querySelectorAll('.mantine-Select-root')).toHaveLength(4);
    expect(deviceCard?.textContent).toContain('Resolution');
    expect(deviceCard?.textContent).toContain('Quality');
    expect(deviceCard?.textContent).toContain('Image format');

    fireEvent.click(
      screen.getByRole('switch', { name: 'Watch the device camera' }),
    );
    await waitFor(() => expect(container.querySelector('canvas')).toBeNull());
    expect(container.querySelectorAll('.mantine-Select-root')).toHaveLength(0);
  });
  it('gives each camera direction its own resource tier', async () => {
    const device = session();
    const controller = mediaControllerFor(device);
    vi.spyOn(MediaSession.prototype, 'startCamera').mockResolvedValue({
      getTracks: () => [],
    } as unknown as MediaStream);
    vi.spyOn(MediaSession.prototype, 'startCameraFrames').mockImplementation(
      () => {},
    );
    renderWithMantine(
      <MediaVideoSection
        session={device}
        state={state}
        send={() => {}}
        online
      />,
    );
    fireEvent.click(
      screen.getByRole('switch', { name: 'Watch the device camera' }),
    );
    const deviceSelect = await screen.findByRole('combobox', {
      name: 'Device resource tier',
    });
    fireEvent.click(deviceSelect);
    expect(
      (await screen.findAllByRole('option')).map((option) => option.textContent),
    ).toEqual(['Low', 'Medium', 'High', 'Unlimited']);
    fireEvent.click(screen.getByRole('option', { name: 'High' }));
    expect(controller.getSnapshot().videoTier).toBe('high');
    expect(controller.getSnapshot().remoteTier).toBe('medium');

    fireEvent.click(
      screen.getByRole('switch', { name: 'Send the camera to the device' }),
    );
    const uplinkSelect = await screen.findByRole('combobox', {
      name: 'Uplink resource tier',
    });
    fireEvent.click(uplinkSelect);
    fireEvent.click(
      await screen.findByRole('option', { name: 'Unlimited' }),
    );
    await waitFor(() =>
      expect(controller.getSnapshot().remoteTier).toBe('unlimited'),
    );
    expect(controller.getSnapshot().videoTier).toBe('high');
  });
  it('shows and authorizes restored permission and missing track states', async () => {
    const storage = new MemoryPlaylistStorage();
    const repository = new PlaylistRepository(storage);
    const rest = new FakeFileHandle(
      'rest',
      '01-rest.mp3',
      makeFile('01-rest.mp3', 'rest'),
      'prompt',
    );
    const gone = new FakeFileHandle(
      'gone',
      '02-gone.mp3',
      new Error('gone'),
    );
    await repository.add(
      entry.id,
      0,
      makeMeta({ nextTrackId: 4, currentTrackId: 1, selectedTrackId: 1 }),
      [
        addInput(1, '01-rest.mp3', makeFile('01-rest.mp3', 'rest'), {
          handle: asFileHandle(rest),
        }),
        addInput(2, '02-gone.mp3', makeFile('02-gone.mp3', 'gone'), {
          handle: asFileHandle(gone),
        }),
        addInput(3, '03-blob.mp3', 'blob'),
      ],
    );
    const device = session();
    const controller = mediaControllerFor(device, {
      persistence: repository,
    });
    vi.spyOn(MediaSession.prototype, 'fileWaveform').mockResolvedValue([1]);
    vi.spyOn(MediaSession.prototype, 'stopFile').mockImplementation(() => {});
    renderWithMantine(
      <MediaPlaybackSection
        session={device}
        state={state}
        send={() => {}}
        online
      />,
    );
    const card = document.querySelector('[data-source="file"]') as HTMLElement;
    await waitFor(() =>
      expect(card.querySelectorAll('.audio-playlist-item')).toHaveLength(3),
    );
    expect(card.textContent).toContain('Access needed');
    expect(card.textContent).toContain('File unavailable');
    expect(card.querySelector('.audio-player-copy')?.textContent).toContain(
      'Access needed',
    );
    expect(rest.requestCalls).toHaveLength(0);

    fireEvent.click(
      screen.getByRole('button', { name: 'Allow access to 01-rest.mp3' }),
    );
    await waitFor(() => expect(card.textContent).not.toContain('Access needed'));
    expect(rest.requestCalls).toHaveLength(1);
    expect(controller.getSnapshot().file?.name).toBe('01-rest.mp3');
    expect(card.querySelector('.audio-player-copy')?.textContent).toContain(
      '01-rest.mp3',
    );

    const rows = [...card.querySelectorAll('.audio-playlist-item')];
    const missing = rows[1] as HTMLElement;
    const play = missing.querySelector(
      'button[aria-label="Play 02-gone.mp3"]',
    ) as HTMLButtonElement;
    expect(play.disabled).toBe(true);

    fireEvent.click(screen.getByLabelText('Remove 02-gone.mp3'));
    await waitFor(() =>
      expect(card.querySelectorAll('.audio-playlist-item')).toHaveLength(2),
    );
    expect(controller.getSnapshot().playlist.map((track) => track.name)).toEqual(
      ['01-rest.mp3', '03-blob.mp3'],
    );
  });

});

describe('media workspace tab', () => {
  it('switches between the available playback, microphone and video sections', () => {
    const device = session({
      state: { ...state, backed: state.backed | BACKED.recording },
    });
    mediaControllerFor(device);
    renderWithMantine(
      <MediaPanel
        session={device}
        state={device.getSnapshot().state!}
        send={() => {}}
        online
        sections={['media-playback', 'media-mic', 'media-video']}
      />,
    );
    expect(screen.getByRole('radio', { name: 'Playback & sources' })).toBeTruthy();
    expect(screen.getByText('Sources')).toBeTruthy();

    fireEvent.click(screen.getByRole('radio', { name: 'Device microphone' }));
    expect(
      screen.getByRole('button', { name: 'Hear the device microphone' }),
    ).toBeTruthy();
    expect(screen.queryByText('Sources')).toBeNull();

    fireEvent.click(screen.getByRole('radio', { name: 'Video sources' }));
    expect(screen.getByText('Device → browser')).toBeTruthy();
    expect(screen.queryByText('Sources')).toBeNull();
  });
});
