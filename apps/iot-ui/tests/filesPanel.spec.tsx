import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { FilesPanel } from '../src/components/workspace/FilesPanel';
import { FILE_FLAG_FIN, LANE_FILES_OUT, encodeFileFrame } from '../src/fileProtocol';
import type { FilesEvent } from '../src/fileProtocol';
import type { DeviceSession } from '../src/session';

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

function setupDownload(complete: boolean, entries: SetupEntry[] = ['recording-0.vlr']) {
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
      <FilesPanel session={session.asSession()} online />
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
