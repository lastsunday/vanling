import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { FilesPanel } from '../src/components/workspace/FilesPanel';
import { FILE_FLAG_FIN, LANE_FILES_OUT, encodeFileFrame } from '../src/fileProtocol';
import type { FilesEvent } from '../src/fileProtocol';
import { BACKED, type DeviceState } from '../src/schemas';
import type { DeviceSession } from '../src/session';
import { state as baseState } from './fixtures';

class FakeSession {
  readonly requests: Array<Record<string, unknown>> = [];
  handler: (body: Record<string, unknown>) => Promise<Record<string, unknown>> =
    async () => ({});
  private readonly events = new Set<(event: FilesEvent) => void>();
  private readonly binary = new Set<(payload: ArrayBuffer) => void>();

  requestFiles = (body: Record<string, unknown>) => {
    this.requests.push(structuredClone(body));
    return this.handler(body);
  };

  onFilesEvent = (handler: (event: FilesEvent) => void) => {
    this.events.add(handler);
    return () => this.events.delete(handler);
  };

  onBinary = (handler: (payload: ArrayBuffer) => void) => {
    this.binary.add(handler);
    return () => this.binary.delete(handler);
  };

  sendBinary = () => true;

  emitEvent(event: FilesEvent) {
    for (const handler of this.events) handler(event);
  }

  emitBinary(bytes: Uint8Array) {
    const copy = bytes.slice();
    for (const handler of this.binary) handler(copy.buffer);
  }

  asSession(): DeviceSession {
    return this as unknown as DeviceSession;
  }
}

function vlrFile() {
  const payload = new Uint8Array([0, 2, 0xaa, 0xbb]);
  const vlr = new Uint8Array(28 + payload.length);
  vlr.set([0x56, 0x4c, 0x52, 0x31, 1]);
  new DataView(vlr.buffer).setUint32(20, payload.length, true);
  vlr.set(payload, 28);
  return vlr;
}

type SetupEntry = string | { name: string; dir?: boolean };

function setupDownload(
  complete: boolean,
  entries: SetupEntry[] = ['recording-0.vlr'],
  options: { online?: boolean; state?: DeviceState } = {},
) {
  const session = new FakeSession();
  let nextTransfer = 3;
  session.handler = async (body) => {
    if (body.action === 'list') {
      return {
        action: 'list',
        path: '',
        entries: entries.map((entry) => {
          const name = typeof entry === 'string' ? entry : entry.name;
          const dir = typeof entry === 'string' ? false : entry.dir === true;
          return {
            name,
            path: name,
            dir,
            size: dir ? 0 : vlrFile().length,
          };
        }),
        total: entries.length,
      };
    }
    if (body.action === 'download') {
      const transfer = nextTransfer;
      nextTransfer += 1;
      return {
        action: 'download',
        transfer,
        path: body.path,
        size: vlrFile().length,
        chunk: 2048,
        window: 8192,
      };
    }
    if (body.action === 'cancel') {
      return { action: 'cancel', transfer: body.transfer };
    }
    if (body.action === 'delete') {
      return { action: 'delete', path: body.path };
    }
    if (body.action === 'openText') {
      return { action: 'openText', path: body.path };
    }
    if (body.action === 'playMedia') {
      return { action: 'playMedia', path: body.path };
    }
    if (body.action === 'stopMedia') {
      return { action: 'stopMedia' };
    }
    if (body.action === 'pauseMedia') {
      return { action: 'pauseMedia' };
    }
    if (body.action === 'resumeMedia') {
      return { action: 'resumeMedia' };
    }
    return { action: 'ack', transfer: body.transfer, offset: body.offset };
  };
  const createObjectURL = vi.fn((_blob: Blob) => 'blob:test');
  vi.stubGlobal('URL', {
    ...URL,
    createObjectURL,
    revokeObjectURL: vi.fn(),
  });
  const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {});
  const view = render(
    <MantineProvider env="test">
      <FilesPanel
        session={session.asSession()}
        online={options.online ?? true}
        state={options.state}
      />
    </MantineProvider>,
  );
  return { session, createObjectURL, click, view };
}

async function startArchive(
  session: FakeSession,
  mode: 'Keep originals' | 'Convert recordings to Opus' = 'Keep originals',
  select: string[] = ['recording-0.vlr'],
) {
  await waitFor(() =>
    expect(session.requests.some((body) => body.action === 'list')).toBe(true),
  );
  for (const name of select) {
    fireEvent.click(await screen.findByLabelText(`Select ${name}`));
  }
  fireEvent.click(screen.getByRole('button', { name: 'Download selected' }));
  fireEvent.click(await screen.findByRole('button', { name: mode }));
  await waitFor(() =>
    expect(session.requests.some((body) => body.action === 'download')).toBe(true),
  );
  await waitFor(() =>
    expect(screen.getByText(/Downloading recording-0\.vlr/)).toBeTruthy(),
  );
  await new Promise((resolve) => window.setTimeout(resolve, 0));
}

function completeTransfer(
  session: FakeSession,
  transfer: number,
  path: string,
  bytes: Uint8Array,
) {
  session.emitBinary(
    encodeFileFrame(LANE_FILES_OUT, 0, transfer, bytes.length, 0, bytes),
  );
  session.emitBinary(
    encodeFileFrame(
      LANE_FILES_OUT,
      FILE_FLAG_FIN,
      transfer,
      bytes.length,
      bytes.length,
      new Uint8Array(),
    ),
  );
  session.emitEvent({ event: 'complete', transfer, path, size: bytes.length });
}

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('FilesPanel downloads', () => {
  it('builds a ZIP after archive completion and converts recordings on request', async () => {
    const { session, createObjectURL, click } = setupDownload(true);
    await startArchive(session, 'Convert recordings to Opus');
    const vlr = vlrFile();
    completeTransfer(session, 3, 'recording-0.vlr', vlr);
    await waitFor(() => expect(click).toHaveBeenCalled());
    expect(createObjectURL).toHaveBeenCalled();
    const blob = createObjectURL.mock.calls[0]?.[0] as Blob;
    expect(blob.type).toBe('application/zip');
    expect(click.mock.instances[0]).toMatchObject({ download: 'files.zip' });
    const archive = new TextDecoder().decode(await blob.arrayBuffer());
    expect(archive).toContain('recording-0.opus');
    expect(archive).toContain('OggS');
    expect(archive).not.toContain('recording-0.vlr');
    await waitFor(() =>
      expect(screen.queryByText(/Downloading recording-0\.vlr/)).toBeNull(),
    );
  });

  it('downloads a recording source and its converted copy without changing the source', async () => {
    const { session, createObjectURL, click } = setupDownload(true);
    await waitFor(() =>
      expect(session.requests.some((body) => body.action === 'list')).toBe(true),
    );
    const vlr = vlrFile();
    fireEvent.click(await screen.findByLabelText('More actions recording-0.vlr'));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Download original (.vlr)' }));
    await waitFor(() =>
      expect(session.requests.some((body) => body.action === 'download')).toBe(true),
    );
    completeTransfer(session, 3, 'recording-0.vlr', vlr);
    await waitFor(() => expect(click).toHaveBeenCalledTimes(1));
    const original = createObjectURL.mock.calls[0]?.[0] as Blob;
    expect(original.type).toBe('application/octet-stream');
    expect(click.mock.instances[0]).toMatchObject({ download: 'recording-0.vlr' });
    expect(new Uint8Array(await original.arrayBuffer())).toEqual(vlr);

    fireEvent.click(screen.getByLabelText('More actions recording-0.vlr'));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Download converted (.opus)' }));
    await waitFor(() =>
      expect(session.requests.filter((body) => body.action === 'download')).toHaveLength(2),
    );
    completeTransfer(session, 4, 'recording-0.vlr', vlr);
    await waitFor(() => expect(click).toHaveBeenCalledTimes(2));
    const converted = createObjectURL.mock.calls[1]?.[0] as Blob;
    expect(converted.type).toBe('audio/ogg');
    expect(click.mock.instances[1]).toMatchObject({ download: 'recording-0.opus' });
  });

  it('clears the progress bar immediately when cancelled', async () => {
    const { session } = setupDownload(false);
    await startArchive(session);
    fireEvent.click(screen.getByRole('button', { name: 'Cancel download' }));
    expect(screen.queryByText(/Downloading recording-0\.vlr/)).toBeNull();
    await waitFor(() =>
      expect(session.requests.some((body) => body.action === 'cancel')).toBe(true),
    );
  });

  it('stops a batch archive after cancellation and lets a new download start', async () => {
    const { session, click } = setupDownload(false, [
      'recording-0.vlr',
      'recording-1.vlr',
    ]);
    await startArchive(session, 'Keep originals', [
      'recording-0.vlr',
      'recording-1.vlr',
    ]);
    fireEvent.click(screen.getByRole('button', { name: 'Cancel download' }));
    await waitFor(() =>
      expect(session.requests.some((body) => body.action === 'cancel')).toBe(true),
    );
    await new Promise((resolve) => window.setTimeout(resolve, 0));
    expect(
      session.requests.filter((body) => body.action === 'download'),
    ).toHaveLength(1);
    expect(screen.queryByText(/Downloading recording-/)).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Download selected' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Keep originals' }));
    await waitFor(
      () =>
        expect(
          session.requests.filter((body) => body.action === 'download'),
        ).toHaveLength(2),
      { timeout: 2000 },
    );
    const second = session.requests.filter(
      (body) => body.action === 'download',
    )[1]!;
    expect(second.path).toBe('recording-0.vlr');
    const vlr = vlrFile();
    completeTransfer(session, 4, 'recording-0.vlr', vlr);
    await waitFor(
      () =>
        expect(
          session.requests.filter((body) => body.action === 'download'),
        ).toHaveLength(3),
      { timeout: 2000 },
    );
    completeTransfer(session, 5, 'recording-1.vlr', vlr);
    await waitFor(() => expect(click).toHaveBeenCalled());
    expect(click.mock.instances[0]).toMatchObject({ download: 'files.zip' });
  });

  it('keeps selection actions in the top group and disables them without a selection', async () => {
    const { session, view } = setupDownload(true, [
      { name: 'recordings', dir: true },
      'recording-0.vlr',
    ]);
    await waitFor(() =>
      expect(session.requests.some((body) => body.action === 'list')).toBe(true),
    );
    const actions = view.container.querySelector('.files-actions');
    expect(actions).not.toBeNull();
    const selectionGroup = actions?.querySelector('.files-selection-actions');
    expect(selectionGroup).not.toBeNull();
    expect(document.querySelector('.files-batch-bar')).toBeNull();
    const clear = screen.getByRole('button', { name: 'Clear selection' }) as HTMLButtonElement;
    const download = screen.getByRole('button', { name: 'Download selected' }) as HTMLButtonElement;
    const remove = screen.getByRole('button', { name: 'Delete selected' }) as HTMLButtonElement;
    for (const button of [clear, download, remove]) {
      expect(selectionGroup?.contains(button)).toBe(true);
      expect(button.disabled).toBe(true);
    }
    expect(screen.getByText('2 / 2 items')).toBeTruthy();

    fireEvent.click(await screen.findByLabelText('Select recordings'));
    expect(screen.getByText('1 selected')).toBeTruthy();
    expect((screen.getByLabelText('Select recordings') as HTMLInputElement).checked).toBe(true);
    for (const button of [clear, download, remove]) {
      expect(button.disabled).toBe(false);
    }
    fireEvent.click(clear);
    expect(screen.getByText('2 / 2 items')).toBeTruthy();
    expect((screen.getByLabelText('Select recordings') as HTMLInputElement).checked).toBe(false);
    for (const button of [clear, download, remove]) {
      expect(button.disabled).toBe(true);
    }
  });

  it('confirms and deletes the selected entries from the top group', async () => {
    const { session } = setupDownload(true, ['a.txt', 'b.txt']);
    await waitFor(() =>
      expect(session.requests.some((body) => body.action === 'list')).toBe(true),
    );
    fireEvent.click(await screen.findByLabelText('Select a.txt'));
    fireEvent.click(screen.getByLabelText('Select b.txt'));
    fireEvent.click(screen.getByRole('button', { name: 'Delete selected' }));
    expect(await screen.findByText('Delete 2 items?')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    await waitFor(() =>
      expect(
        session.requests
          .filter((body) => body.action === 'delete')
          .map((body) => body.path),
      ).toEqual(['a.txt', 'b.txt']),
    );
    await waitFor(() => expect(screen.queryByText('Delete 2 items?')).toBeNull());
  });
});

describe('FilesPanel device reading', () => {
  it('sends openText from the context menu for text files only', async () => {
    const { session } = setupDownload(true, ['notes.txt', 'song.mp3']);
    await waitFor(() =>
      expect(session.requests.some((body) => body.action === 'list')).toBe(true),
    );
    fireEvent.click(await screen.findByLabelText('More actions notes.txt'));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Read on device' }));
    await waitFor(() =>
      expect(session.requests).toContainEqual({
        action: 'openText',
        path: 'notes.txt',
      }),
    );
    fireEvent.click(screen.getByLabelText('More actions song.mp3'));
    expect(screen.queryByRole('menuitem', { name: 'Read on device' })).toBeNull();
  });

  it('disables reading on device without storage or while offline', async () => {
    const noStorage: DeviceState = {
      ...baseState,
      backed: baseState.backed & ~BACKED.files,
    };
    const { session, view } = setupDownload(true, ['notes.txt'], {
      state: noStorage,
    });
    await waitFor(() =>
      expect(session.requests.some((body) => body.action === 'list')).toBe(true),
    );
    fireEvent.click(await screen.findByLabelText('More actions notes.txt'));
    const disabled = screen.getByRole('menuitem', {
      name: 'Read on device',
    }) as HTMLButtonElement;
    expect(disabled.disabled).toBe(true);
    fireEvent.click(disabled);
    expect(session.requests.some((body) => body.action === 'openText')).toBe(false);

    view.rerender(
      <MantineProvider env="test">
        <FilesPanel session={session.asSession()} online={false} state={baseState} />
      </MantineProvider>,
    );
    const offline = screen.getByRole('menuitem', {
      name: 'Read on device',
    }) as HTMLButtonElement;
    expect(offline.disabled).toBe(true);
  });

  it('shows opening, reading and failure states from local_media', async () => {
    const loading: DeviceState = {
      ...baseState,
      local_media: { kind: 1, phase: 1, error: 0, path: 'notes.txt', paused: false },
    };
    const { session, view } = setupDownload(true, ['notes.txt'], {
      state: loading,
    });
    expect(await screen.findByText('Opening notes.txt on the device…')).toBeTruthy();
    const active: DeviceState = {
      ...baseState,
      local_media: { kind: 1, phase: 2, error: 0, path: 'notes.txt', paused: false },
    };
    view.rerender(
      <MantineProvider env="test">
        <FilesPanel session={session.asSession()} online state={active} />
      </MantineProvider>,
    );
    expect(await screen.findByText('Reading notes.txt on the device')).toBeTruthy();
    const failed: DeviceState = {
      ...baseState,
      local_media: { kind: 1, phase: 3, error: 7, path: 'notes.txt', paused: false },
    };
    view.rerender(
      <MantineProvider env="test">
        <FilesPanel session={session.asSession()} online state={failed} />
      </MantineProvider>,
    );
    expect(
      await screen.findByText('On-device reading failed (notes.txt): Device busy'),
    ).toBeTruthy();
  });

  it('surfaces an openText request failure in the panel alert', async () => {
    const { session } = setupDownload(true, ['notes.txt']);
    await waitFor(() =>
      expect(session.requests.some((body) => body.action === 'list')).toBe(true),
    );
    const handler = session.handler;
    session.handler = async (body) => {
      if (body.action === 'openText') {
        throw new Error('device busy');
      }
      return handler(body);
    };
    fireEvent.click(await screen.findByLabelText('More actions notes.txt'));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Read on device' }));
    expect(await screen.findByText('Action failed: device busy')).toBeTruthy();
  });
});

describe('FilesPanel device music', () => {
  it('sends playMedia from the context menu for device music formats only', async () => {
    const { session } = setupDownload(true, ['track.opus', 'notes.txt', 'clip.m4a']);
    await waitFor(() =>
      expect(session.requests.some((body) => body.action === 'list')).toBe(true),
    );
    fireEvent.click(await screen.findByLabelText('More actions track.opus'));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Play on device' }));
    await waitFor(() =>
      expect(session.requests).toContainEqual({
        action: 'playMedia',
        path: 'track.opus',
      }),
    );
    fireEvent.click(screen.getByLabelText('More actions notes.txt'));
    expect(screen.queryByRole('menuitem', { name: 'Play on device' })).toBeNull();
    fireEvent.click(screen.getByLabelText('More actions clip.m4a'));
    expect(screen.queryByRole('menuitem', { name: 'Play on device' })).toBeNull();
  });

  it('disables playback on device without storage or while offline', async () => {
    const noStorage: DeviceState = {
      ...baseState,
      backed: baseState.backed & ~BACKED.files,
    };
    const { session, view } = setupDownload(true, ['track.wav'], {
      state: noStorage,
    });
    await waitFor(() =>
      expect(session.requests.some((body) => body.action === 'list')).toBe(true),
    );
    fireEvent.click(await screen.findByLabelText('More actions track.wav'));
    const disabled = screen.getByRole('menuitem', {
      name: 'Play on device',
    }) as HTMLButtonElement;
    expect(disabled.disabled).toBe(true);
    fireEvent.click(disabled);
    expect(session.requests.some((body) => body.action === 'playMedia')).toBe(false);

    view.rerender(
      <MantineProvider env="test">
        <FilesPanel session={session.asSession()} online={false} state={baseState} />
      </MantineProvider>,
    );
    const offline = screen.getByRole('menuitem', {
      name: 'Play on device',
    }) as HTMLButtonElement;
    expect(offline.disabled).toBe(true);
  });

  it('shows buffering, playing and failure states and stops playback', async () => {
    const loading: DeviceState = {
      ...baseState,
      local_media: { kind: 2, phase: 1, error: 0, path: 'music/track.flac', paused: false },
    };
    const { session, view } = setupDownload(true, ['track.flac'], {
      state: loading,
    });
    expect(await screen.findByText('Buffering music/track.flac on the device…')).toBeTruthy();
    const active: DeviceState = {
      ...baseState,
      local_media: { kind: 2, phase: 2, error: 0, path: 'music/track.flac', paused: false },
    };
    view.rerender(
      <MantineProvider env="test">
        <FilesPanel session={session.asSession()} online state={active} />
      </MantineProvider>,
    );
    expect(await screen.findByText('Playing music/track.flac on the device')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Stop playback' }));
    await waitFor(() =>
      expect(session.requests).toContainEqual({ action: 'stopMedia' }),
    );
    const failed: DeviceState = {
      ...baseState,
      local_media: { kind: 2, phase: 3, error: 5, path: 'music/track.flac', paused: false },
    };
    view.rerender(
      <MantineProvider env="test">
        <FilesPanel session={session.asSession()} online state={failed} />
      </MantineProvider>,
    );
    expect(
      await screen.findByText('On-device playback failed (music/track.flac): Decode failed'),
    ).toBeTruthy();
  });

  it('surfaces a playMedia request failure in the panel alert', async () => {
    const { session } = setupDownload(true, ['track.mp3']);
    await waitFor(() =>
      expect(session.requests.some((body) => body.action === 'list')).toBe(true),
    );
    const handler = session.handler;
    session.handler = async (body) => {
      if (body.action === 'playMedia') {
        throw new Error('device busy');
      }
      return handler(body);
    };
    fireEvent.click(await screen.findByLabelText('More actions track.mp3'));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Play on device' }));
    expect(await screen.findByText('Action failed: device busy')).toBeTruthy();
  });
});

describe('FilesPanel device video', () => {
  it('sends playMedia from the context menu for MJPEG files only', async () => {
    const { session } = setupDownload(true, ['clip.mjpg', 'loop.MJPEG', 'film.mp4']);
    await waitFor(() =>
      expect(session.requests.some((body) => body.action === 'list')).toBe(true),
    );
    fireEvent.click(await screen.findByLabelText('More actions clip.mjpg'));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Play on device' }));
    await waitFor(() =>
      expect(session.requests).toContainEqual({
        action: 'playMedia',
        path: 'clip.mjpg',
      }),
    );
    fireEvent.click(screen.getByLabelText('More actions loop.MJPEG'));
    expect(screen.queryByRole('menuitem', { name: 'Play on device' })).not.toBeNull();
    fireEvent.click(screen.getByLabelText('More actions film.mp4'));
    expect(screen.queryByRole('menuitem', { name: 'Play on device' })).toBeNull();
  });

  it('hides video playback without a panel or storage and disables it offline', async () => {
    const withFiles: DeviceState = {
      ...baseState,
      backed: baseState.backed | BACKED.files,
    };
    const noPanel: DeviceState = {
      ...withFiles,
      display: { ...baseState.display!, panelPresent: false },
    };
    const noPanelSetup = setupDownload(true, ['clip.mjpg'], { state: noPanel });
    await waitFor(() =>
      expect(noPanelSetup.session.requests.some((body) => body.action === 'list')).toBe(true),
    );
    fireEvent.click(await screen.findByLabelText('More actions clip.mjpg'));
    expect(screen.queryByRole('menuitem', { name: 'Play on device' })).toBeNull();
    cleanup();

    const noStorage: DeviceState = {
      ...withFiles,
      backed: withFiles.backed & ~BACKED.files,
    };
    const noStorageSetup = setupDownload(true, ['clip.mjpg'], { state: noStorage });
    await waitFor(() =>
      expect(noStorageSetup.session.requests.some((body) => body.action === 'list')).toBe(true),
    );
    fireEvent.click(await screen.findByLabelText('More actions clip.mjpg'));
    expect(screen.queryByRole('menuitem', { name: 'Play on device' })).toBeNull();
    cleanup();

    const { session, view } = setupDownload(true, ['clip.mjpg'], { state: withFiles });
    await waitFor(() =>
      expect(session.requests.some((body) => body.action === 'list')).toBe(true),
    );
    fireEvent.click(await screen.findByLabelText('More actions clip.mjpg'));
    view.rerender(
      <MantineProvider env="test">
        <FilesPanel session={session.asSession()} online={false} state={withFiles} />
      </MantineProvider>,
    );
    const disabled = screen.getByRole('menuitem', {
      name: 'Play on device',
    }) as HTMLButtonElement;
    expect(disabled.disabled).toBe(true);
    fireEvent.click(disabled);
    expect(session.requests.some((body) => body.action === 'playMedia')).toBe(false);
  });

  it('shows video loading, paused and failure states and controls pause, resume and stop', async () => {
    const loading: DeviceState = {
      ...baseState,
      local_media: { kind: 3, phase: 1, error: 0, path: 'clips/loop.mjpg', paused: false },
    };
    const { session, view } = setupDownload(true, ['loop.mjpg'], { state: loading });
    expect(
      await screen.findByText('Buffering clips/loop.mjpg on the device…'),
    ).toBeTruthy();

    const active: DeviceState = {
      ...baseState,
      local_media: { kind: 3, phase: 2, error: 0, path: 'clips/loop.mjpg', paused: false },
    };
    view.rerender(
      <MantineProvider env="test">
        <FilesPanel session={session.asSession()} online state={active} />
      </MantineProvider>,
    );
    expect(
      await screen.findByText('Playing clips/loop.mjpg on the device'),
    ).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Pause' }));
    await waitFor(() =>
      expect(session.requests).toContainEqual({ action: 'pauseMedia' }),
    );

    const paused: DeviceState = {
      ...baseState,
      local_media: { kind: 3, phase: 2, error: 0, path: 'clips/loop.mjpg', paused: true },
    };
    view.rerender(
      <MantineProvider env="test">
        <FilesPanel session={session.asSession()} online state={paused} />
      </MantineProvider>,
    );
    expect(
      await screen.findByText('Paused clips/loop.mjpg on the device'),
    ).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Resume' }));
    await waitFor(() =>
      expect(session.requests).toContainEqual({ action: 'resumeMedia' }),
    );
    fireEvent.click(screen.getByRole('button', { name: 'Stop playback' }));
    await waitFor(() =>
      expect(session.requests).toContainEqual({ action: 'stopMedia' }),
    );

    const failed: DeviceState = {
      ...baseState,
      local_media: { kind: 3, phase: 3, error: 3, path: 'clips/loop.mjpg', paused: false },
    };
    view.rerender(
      <MantineProvider env="test">
        <FilesPanel session={session.asSession()} online state={failed} />
      </MantineProvider>,
    );
    expect(
      await screen.findByText('On-device playback failed (clips/loop.mjpg): Unsupported file type'),
    ).toBeTruthy();
  });
});
