import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { useState } from 'react';
import { MantineProvider } from '@mantine/core';
import { CommandPalette } from '../src/components/CommandPalette';
import { DeviceCard } from '../src/components/DeviceCard';
import { DeviceMatrix } from '../src/components/DeviceMatrix';
import { DeviceWorkspace } from '../src/components/DeviceWorkspace';
import { ToastHost } from '../src/components/ToastHost';
import { sessionFor, closeAllSessions } from '../src/hub';
import type { DeviceEntry } from '../src/devices';
import { SUMMARY_FIELDS } from '../src/manifest';
import type { DeviceState } from '../src/schemas';
import { clearToasts } from '../src/toast';
import { clearFeedback } from '../src/feedback';
import { info, manifest, state } from './fixtures';

class FakeSocket {
  static readonly OPEN = 1;
  static readonly sockets: FakeSocket[] = [];
  readonly sent: string[] = [];
  readyState = 0;
  binaryType = '';
  onopen: (() => void) | null = null;
  onmessage: ((event: { data: string }) => void) | null = null;
  onclose: ((event: { code: number }) => void) | null = null;
  onerror: (() => void) | null = null;

  constructor(readonly url: string) {
    FakeSocket.sockets.push(this);
  }
  send(data: string) {
    this.sent.push(data);
  }
  open() {
    this.readyState = FakeSocket.OPEN;
    this.onopen?.();
  }
  receive(payload: unknown) {
    this.onmessage?.({ data: JSON.stringify(payload) });
  }
  close() {
    this.readyState = 3;
  }
}

const entry = (address: string, label?: string): DeviceEntry => ({
  address,
  key: 'ABCD2345',
  ...(label ? { label } : {}),
  addedAt: 1,
});

const A = entry('http://192.168.1.20', 'desk');
const B = entry('http://192.168.1.21', 'lamp');
const C = entry('http://192.168.1.22', 'spare');

function connect(entryValue: DeviceEntry, deviceState: DeviceState, deviceManifest = manifest) {
  sessionFor(entryValue);
  const socket = FakeSocket.sockets[FakeSocket.sockets.length - 1]!;
  socket.open();
  socket.receive({ t: 'ready' });
  socket.receive({ t: 'describe', id: 1, device: { ...info, name: entryValue.label ?? 'vanling' }, manifest: deviceManifest });
  socket.receive({ t: 'state', state: deviceState });
  return socket;
}

const sent = (socket: FakeSocket) =>
  socket.sent.map((line) => JSON.parse(line) as Record<string, unknown>);

class TestResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

beforeEach(async () => {
  await import('../src/i18n');
  vi.stubGlobal('BroadcastChannel', undefined);
  vi.stubGlobal('WebSocket', FakeSocket);
  vi.stubGlobal('ResizeObserver', TestResizeObserver);
  FakeSocket.sockets.length = 0;
  localStorage.clear();
  clearToasts();
  clearFeedback();
});

afterEach(() => {
  cleanup();
  closeAllSessions();
  clearToasts();
  clearFeedback();
  vi.unstubAllGlobals();
});

describe('the command palette', () => {
  it('filters devices, views and actions and runs the chosen command', async () => {
    const socket = connect(A, state);
    const onNavigate = vi.fn();
    const onOpenMatrix = vi.fn();
    const onToggleTheme = vi.fn();
    const onAddDevice = vi.fn();
    const onClose = vi.fn();
    render(
      <MantineProvider><ToastHost />
        <CommandPalette
          entries={[A]}
          selectedAddress={A.address}
          onNavigate={onNavigate}
          onOpenMatrix={onOpenMatrix}
          onToggleTheme={onToggleTheme}
          onAddDevice={onAddDevice}
          onClose={onClose}
        />
      </MantineProvider>,
    );

    const input = await screen.findByLabelText('Search devices, pages or actions…');
    fireEvent.change(input, { target: { value: 'System' } });
    expect(screen.queryByRole('option', { name: /http:\/\/192\.168\.1\.20/ })).toBeNull();
    expect(screen.getByRole('option', { name: /System/ })).toBeTruthy();
    fireEvent.click(screen.getByRole('option', { name: /System/ }));
    expect(onNavigate).toHaveBeenCalledWith(A.address, 'system');
    expect(onClose).toHaveBeenCalled();
    expect(sent(socket).filter((line) => line.t === 'op')).toHaveLength(0);
  });

  it('opens the matrix action by keyboard from the palette', async () => {
    const onOpenMatrix = vi.fn();
    render(
      <MantineProvider><ToastHost />
        <CommandPalette
          entries={[A]}
          selectedAddress={null}
          onNavigate={vi.fn()}
          onOpenMatrix={onOpenMatrix}
          onToggleTheme={vi.fn()}
          onAddDevice={vi.fn()}
          onClose={vi.fn()}
        />
      </MantineProvider>,
    );

    const input = await screen.findByLabelText('Search devices, pages or actions…');
    fireEvent.change(input, { target: { value: 'matrix' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(onOpenMatrix).toHaveBeenCalledTimes(1);
  });
});

describe('the device matrix', () => {
  it('batches actions only for checked rows and reports feedback per device', async () => {
    const aState: DeviceState = { ...state, roles: [1, 0], backed: 31, audio: 1, playback: 1 };
    const bState: DeviceState = { ...state, roles: [0, 2], backed: 16, audio: 0, playback: 0 };
    const socketA = connect(A, aState);
    const socketB = connect(B, bState);
    const socketC = sessionFor(C);
    const socketCOffline = FakeSocket.sockets[FakeSocket.sockets.length - 1]!;
    expect(socketC.getSnapshot().status).toBe('connecting');

    render(
      <MantineProvider><ToastHost />
        <DeviceMatrix entries={[A, B, C]} onClose={vi.fn()} />
      </MantineProvider>,
    );

    await waitFor(() => expect(document.querySelector('.matrix-row[data-address="http://192.168.1.20"]')).toBeTruthy());
    expect(document.querySelector('.matrix-table')).toBeTruthy();
    const row = (address: string) =>
      document.querySelector<HTMLElement>(`.matrix-row[data-address="${address}"]`)!;
    const checkbox = (address: string) => within(row(address)).getByRole('checkbox');
    const button = (name: string) =>
      screen.getByRole('button', { name }) as HTMLButtonElement;
    const selectAll = screen.getByRole('checkbox', { name: 'Select all devices' }) as HTMLInputElement;

    expect(row(A.address).textContent).toContain('1 KiB');
    expect(row(A.address).textContent).toContain('-55 dBm');
    expect(row(A.address).textContent).toContain('Device capture');
    expect(screen.getByText('0 selected')).toBeTruthy();
    expect(button('Mute').disabled).toBe(true);
    expect(button('Stop tasks').disabled).toBe(true);

    fireEvent.click(checkbox(A.address));
    fireEvent.click(checkbox(B.address));
    await waitFor(() => expect(screen.getByText('2 selected')).toBeTruthy());
    expect(button('Mute').disabled).toBe(false);
    await waitFor(() => expect(selectAll.indeterminate).toBe(true));

    fireEvent.click(button('Mute'));
    const feedbackOf = (address: string) =>
      row(address).querySelector('.command-feedback-slot')?.textContent ?? '';
    await waitFor(() => expect(feedbackOf(A.address)).toContain('sent'));
    expect(feedbackOf(B.address)).toContain('unsupported');
    expect(feedbackOf(C.address)).toBe('');
    expect(document.querySelector('.toast-host')).toBeNull();
    expect(sent(socketA).at(-1)).toMatchObject({
      t: 'op',
      op: 'playback',
      action: 'mute',
      muted: true,
    });
    expect(sent(socketB).filter((line) => line.t === 'op')).toHaveLength(0);

    fireEvent.click(checkbox(C.address));
    await waitFor(() => expect(screen.getByText('3 selected')).toBeTruthy());
    expect(feedbackOf(A.address)).toContain('sent');
    expect(selectAll.checked).toBe(true);

    fireEvent.click(button('Lights on'));
    await waitFor(() => expect(feedbackOf(C.address)).toContain('offline'));
    expect(feedbackOf(A.address)).toContain('sent');
    expect(sent(socketA).at(-1)).toMatchObject({
      t: 'op',
      op: 'glow',
      scope: 2,
      peak: 128,
    });
    expect(sent(socketB).at(-1)).toMatchObject({
      t: 'op',
      op: 'lamp',
      instance: 1,
      mode: 'solid',
      brightness: 60,
    });

    fireEvent.click(button('Clear selection'));
    await waitFor(() => expect(screen.getByText('0 selected')).toBeTruthy());
    expect(button('Mute').disabled).toBe(true);
    expect(feedbackOf(C.address)).toContain('offline');

    fireEvent.click(checkbox(A.address));
    fireEvent.click(checkbox(B.address));
    fireEvent.click(button('Stop tasks'));
    await waitFor(() => expect(feedbackOf(A.address)).toContain('stopped'));
    expect(feedbackOf(B.address)).toContain('no tasks');
    const tail = sent(socketA).slice(-2);
    expect(tail[0]).toMatchObject({ t: 'op', op: 'audio', action: 'stop' });
    expect(tail[1]).toMatchObject({ t: 'op', op: 'playback', action: 'mute', muted: true });
    expect(socketCOffline.sent.filter((line) => line.includes('"op"'))).toHaveLength(0);

    fireEvent.click(selectAll);
    await waitFor(() => expect(screen.getByText('3 selected')).toBeTruthy());
    fireEvent.click(selectAll);
    await waitFor(() => expect(screen.getByText('0 selected')).toBeTruthy());
    expect(button('Mute').disabled).toBe(true);
  });
});


describe('the device card summary and workspace', () => {
  function Harness({
    entry,
    onOpen,
  }: {
    entry: DeviceEntry;
    onOpen: (selection?: string) => void;
  }) {
    const [size, setSize] = useState<'half' | 'wide' | 'full' | 'compact'>('half');
    return (
      <DeviceCard
        entry={entry}
        index={0}
        total={1}
        size={size}
        dragging={false}
        dropTarget={false}
        onOpen={onOpen}
        onEdit={vi.fn()}
        onRemove={vi.fn()}
        onMove={vi.fn()}
        onSize={setSize}
        onDragStart={vi.fn()}
        onDragEnd={vi.fn()}
        onDragOver={vi.fn()}
        onDrop={vi.fn()}
      />
    );
  }

  it('shows live telemetry, six axes and tasks in the summary, then opens a drawer and modal', async () => {
    const socket = connect(A, { ...state, playback: 1, muted: false });
    const onOpen = vi.fn();
    const { container } = render(
      <MantineProvider><ToastHost />
        <Harness entry={A} onOpen={onOpen} />
      </MantineProvider>,
    );

    await waitFor(() => {
      const sub = socket.sent
        .map((line) => JSON.parse(line) as Record<string, unknown>)
        .filter((line) => line.t === 'sub')
        .at(-1);
      expect(sub?.fields).toBeDefined();
      const requested = String(sub?.fields).split(',');
      for (const field of SUMMARY_FIELDS) {
        expect(requested).toContain(field);
      }
    });
    const summary = container.querySelector<HTMLElement>('.device-card-summary')!;
    expect(summary.textContent).toContain('esp32c6');
    expect(summary.textContent).toContain('test');
    expect(summary.textContent).toContain('home');
    expect(summary.textContent).toContain('lab');
    expect(summary.textContent).not.toContain('192.168.1.20');
    expect(summary.textContent).toContain('1 KiB / 2 KiB');
    expect(summary.textContent).toContain('-55 dBm');
    expect(summary.textContent).toContain('0 LSB');
    expect(summary.textContent).toContain('Screen');
    expect(summary.textContent).toContain('Lamp');
    expect(summary.textContent).toContain('Six axes');
    expect(summary.textContent).toContain('Microphone');
    expect(summary.textContent).toContain('Playback');
    expect(summary.textContent).toContain('Camera');
    expect(summary.textContent).toContain('Network');
    expect(summary.querySelector('.card-capabilities')).toBeTruthy();
    expect(summary.querySelector('.attitude-scene')).toBeNull();
    expect(summary.querySelector('.card-media-row')).toBeNull();
    expect(summary.textContent).not.toContain('1.0°');
    expect(summary.textContent).not.toContain('-2.0°');
    expect(summary.textContent).not.toContain('3.0°');
    expect(summary.textContent).not.toContain('No media file selected');
    expect(summary.textContent).not.toContain('Basic info');
    expect(summary.textContent).not.toContain('Identity');

    fireEvent.click(within(summary).getByRole('button', { name: 'Device info' }));
    expect(await screen.findByText('Identity')).toBeTruthy();
    expect(within(screen.getByRole('dialog')).getByText('http://192.168.1.20')).toBeTruthy();
    fireEvent.click(within(summary).getByRole('button', { name: 'Device info' }));

    const taskTrigger = screen.getByRole('button', { name: '1 active tasks' });
    fireEvent.click(taskTrigger);
    expect(await screen.findByRole('button', { name: 'Stop' })).toBeTruthy();
    expect(screen.getByText('Device playback')).toBeTruthy();
    fireEvent.click(taskTrigger);

    expect(within(summary).queryByRole('button', { name: 'Choose file' })).toBeNull();
    expect(container.querySelector('.device-panel')).toBeNull();

    const main = container.querySelector<HTMLElement>('.device-card-main')!;
    fireEvent.click(main);
    expect(document.querySelector('.workspace-drawer')).toBeNull();
    expect(document.querySelector('.workspace-modal')).toBeNull();
    expect(container.querySelector('.device-workspace')).toBeNull();
    expect(onOpen).not.toHaveBeenCalled();

    const icon = (name: string) =>
      within(container.querySelector<HTMLElement>('.card-section-bar')!).getByRole('button', { name });
    const temp = () => container.querySelector<HTMLElement>('.card-section-temp');

    fireEvent.click(icon('Capture & mic'));
    const tempSection = await waitFor(() => {
      const element = temp();
      expect(element?.dataset.sectionId).toBe('media-capture');
      return element!;
    });
    await waitFor(() => expect(tempSection.textContent).toContain('Hear the device microphone'));
    expect(tempSection.querySelector('.panel')).toBeTruthy();
    expect(window.location.hash).toBe('');
    expect(onOpen).not.toHaveBeenCalled();

    fireEvent.click(within(tempSection).getByRole('button', { name: 'Pin Capture & mic' }));
    const pinned = await waitFor(() => {
      const element = container.querySelector<HTMLElement>(
        '.card-pinned-sections .card-section-pinned[data-section-id="media-capture"]',
      );
      expect(element).toBeTruthy();
      return element!;
    });
    expect(temp()).toBeNull();
    expect(pinned.querySelector('.card-section-body')).toBeTruthy();
    expect(icon('Capture & mic').getAttribute('aria-pressed')).toBe('true');

    fireEvent.click(icon('Display & glow'));
    await waitFor(() => {
      expect(temp()?.dataset.sectionId).toBe('display-screen');
    });
    expect(container.querySelectorAll('.card-section-pinned[data-section-id="media-capture"]')).toHaveLength(1);

    fireEvent.click(icon('Capture & mic'));
    await waitFor(() => expect(temp()).toBeNull());
    expect(icon('Capture & mic').getAttribute('aria-pressed')).toBe('true');
    expect(container.querySelectorAll('.card-section-pinned[data-section-id="media-capture"]')).toHaveLength(1);
    expect(
      container
        .querySelector('.card-section-pinned[data-section-id="media-capture"]')
        ?.classList.contains('is-active'),
    ).toBe(true);

    fireEvent.click(icon('Capture & mic'));
    await waitFor(() => expect(temp()).toBeNull());
    expect(
      container
        .querySelector('.card-section-pinned[data-section-id="media-capture"]')
        ?.classList.contains('is-active'),
    ).toBe(true);

    const stored = () =>
      JSON.parse(localStorage.getItem('vanling.card-sections') ?? '{}') as Record<
        string,
        { pinned: string[]; collapsed: string[] }
      >;
    expect(stored()[A.address]?.pinned).toEqual(['media-capture']);

    fireEvent.click(within(pinned).getByRole('button', { name: 'Collapse Capture & mic' }));
    await waitFor(() => expect(pinned.querySelector('.card-section-body')).toBeNull());
    expect(stored()[A.address]?.collapsed).toEqual(['media-capture']);
    fireEvent.click(within(pinned).getByRole('button', { name: 'Expand Capture & mic' }));
    await waitFor(() => expect(pinned.querySelector('.card-section-body')).toBeTruthy());

    fireEvent.click(screen.getByRole('button', { name: 'More actions desk' }));
    fireEvent.click(await screen.findByText('Open full page'));
    expect(onOpen).toHaveBeenCalledWith('overview');
  });

  it('runs capability quick actions and brightness sliders from the summary', async () => {
    const socket = connect(A, { ...state, playback: 1, muted: false, glow: { ...state.glow, scope: 0 } });
    render(
      <MantineProvider><ToastHost />
        <Harness entry={A} onOpen={vi.fn()} />
      </MantineProvider>,
    );
    const summary = await waitFor(() => {
      const element = document.querySelector<HTMLElement>('.device-card-summary');
      expect(element).toBeTruthy();
      return element!;
    });
    const ops = () => sent(socket).filter((line) => line.t === 'op');
    const lastOp = () => ops().at(-1);

    fireEvent.click(screen.getByRole('button', { name: 'Quick controls' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Play a prompt tone' }));
    expect(lastOp()).toMatchObject({ op: 'playback', action: 'next' });
    fireEvent.click(screen.getByRole('button', { name: 'Mute' }));
    expect(lastOp()).toMatchObject({ op: 'playback', action: 'mute', muted: true });
    fireEvent.click(screen.getByRole('button', { name: 'Lights off' }));
    expect(ops()).toContainEqual(
      expect.objectContaining({ op: 'glow', scope: 0 }),
    );
    expect(ops()).toContainEqual(
      expect.objectContaining({ op: 'lamp', instance: 1, mode: 'off', brightness: 60 }),
    );
    fireEvent.click(screen.getByRole('button', { name: 'Lights on' }));
    expect(ops()).toContainEqual(
      expect.objectContaining({ op: 'glow', scope: 2, peak: 128 }),
    );
    expect(ops()).toContainEqual(
      expect.objectContaining({ op: 'lamp', instance: 1, mode: 'solid', brightness: 60 }),
    );

    const sliders = screen.getAllByRole('slider');
    expect(sliders).toHaveLength(3);
    fireEvent.keyDown(sliders[0]!, { key: 'ArrowRight' });
    await waitFor(() =>
      expect(ops()).toContainEqual(
        expect.objectContaining({ op: 'lighting', control: 7, pct: 51 }),
      ),
    );
    fireEvent.keyDown(sliders[1]!, { key: 'ArrowRight' });
    await waitFor(() =>
      expect(ops()).toContainEqual(
        expect.objectContaining({ op: 'lamp', instance: 1, mode: 'solid', brightness: 61 }),
      ),
    );
    fireEvent.keyDown(sliders[2]!, { key: 'ArrowRight' });
    await waitFor(() =>
      expect(sent(socket)).toContainEqual(
        expect.objectContaining({ t: 'media', volume: 61 }),
      ),
    );

    const taskTrigger = screen.getByRole('button', { name: '1 active tasks' });
    fireEvent.click(taskTrigger);
    fireEvent.click(await screen.findByRole('button', { name: 'Stop tasks' }));
    expect(lastOp()).toMatchObject({ op: 'playback', action: 'mute', muted: true });
    await waitFor(() =>
      expect(document.querySelector('.device-card-actions .command-feedback-slot')?.textContent).toContain('stopped'),
    );
    expect(within(summary).queryByText('stopped')).toBeNull();
  });

  it('opens merged media card sections from summary entries and keeps summary fields subscribed', async () => {
    const socket = connect(A, state);
    render(
      <MantineProvider><ToastHost />
        <Harness entry={A} onOpen={vi.fn()} />
      </MantineProvider>,
    );

    const summary = await waitFor(() => {
      const element = document.querySelector<HTMLElement>('.device-card-summary');
      expect(element).toBeTruthy();
      return element!;
    });
    expect(summary.textContent).not.toContain('No media file selected');
    expect(summary.querySelector('.card-media-row')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Quick controls' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Open audio' }));
    expect(await screen.findByText('Local audio')).toBeTruthy();
    expect(screen.getByText('File playback')).toBeTruthy();
    expect(screen.getByText('Device speaker')).toBeTruthy();
    await waitFor(() => {
      expect(document.querySelector('.card-section-temp')?.getAttribute('data-section-id')).toBe(
        'media-playback',
      );
    });
    await waitFor(() => {
      const sub = socket.sent
        .map((line) => JSON.parse(line) as Record<string, unknown>)
        .filter((line) => line.t === 'sub')
        .at(-1);
      const requested = String(sub?.fields).split(',');
      for (const field of SUMMARY_FIELDS) {
        expect(requested).toContain(field);
      }
      expect(requested).toContain('volume');
    });

    expect(document.querySelector('.workspace-drawer')).toBeNull();
    expect(document.querySelector('.workspace-modal')).toBeNull();
    expect(document.querySelector('.device-panel')).toBeNull();
    expect(document.querySelector('.device-card-summary')).toBeTruthy();
    fireEvent.click(document.querySelector<HTMLElement>('.device-card-main')!);
    expect(document.querySelector('.workspace-drawer')).toBeNull();
    expect(document.querySelector('.device-card-pinned')).toBeNull();
    await waitFor(() => {
      const sub = socket.sent
        .map((line) => JSON.parse(line) as Record<string, unknown>)
        .filter((line) => line.t === 'sub')
        .at(-1);
      const requested = String(sub?.fields).split(',');
      for (const field of SUMMARY_FIELDS) {
        expect(requested).toContain(field);
      }
    });

    fireEvent.click(screen.getByRole('button', { name: 'Quick controls' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Open camera' }));
    expect(await screen.findByText('Device picture')).toBeTruthy();
    await waitFor(() =>
      expect(document.querySelector('.card-section-temp')?.getAttribute('data-section-id')).toBe(
        'media-device-camera',
      ),
    );
    expect(FakeSocket.sockets.some((item) => item.url.endsWith('/ws/video'))).toBe(true);
  });

  it('shows live and file audio parameters in section popovers and updates summaries immediately', async () => {
    connect(A, state);
    const { container } = render(
      <MantineProvider><ToastHost />
        <Harness entry={A} onOpen={vi.fn()} />
      </MantineProvider>,
    );
    const bar = await waitFor(() => {
      const element = container.querySelector<HTMLElement>('.card-section-bar');
      expect(element).toBeTruthy();
      return element!;
    });

    fireEvent.click(within(bar).getByRole('button', { name: 'Capture & mic' }));
    const capture = await waitFor(() => {
      const element = container.querySelector<HTMLElement>(
        '.card-section-temp[data-section-id="media-capture"]',
      );
      expect(element).toBeTruthy();
      return element!;
    });
    await waitFor(() =>
      expect(capture.textContent).toContain('Frame 20 ms · Live 24 kbit/s'),
    );
    fireEvent.click(within(capture).getByRole('button', { name: 'Advanced parameters' }));
    expect(await screen.findByText(/Format is fixed to Opus/)).toBeTruthy();
    const frame = screen.getByLabelText('Frame duration', { selector: 'input' });
    fireEvent.click(frame);
    fireEvent.click(await screen.findByRole('option', { name: '40 ms', hidden: true }));
    await waitFor(() =>
      expect(capture.textContent).toContain('Frame 40 ms · Live 24 kbit/s'),
    );
    const liveRate = screen.getByLabelText('Live voice bitrate', { selector: 'input' });
    fireEvent.click(liveRate);
    fireEvent.click(await screen.findByRole('option', { name: '32 kbit/s', hidden: true }));
    await waitFor(() =>
      expect(capture.textContent).toContain('Frame 40 ms · Live 32 kbit/s'),
    );

    fireEvent.click(within(bar).getByRole('button', { name: 'Media playback' }));
    const playback = await waitFor(() => {
      const element = container.querySelector<HTMLElement>(
        '.card-section-temp[data-section-id="media-playback"]',
      );
      expect(element).toBeTruthy();
      return element!;
    });
    await waitFor(() =>
      expect(playback.textContent).toContain('File 48 kbit/s · Batch 50'),
    );
    fireEvent.click(within(playback).getByRole('button', { name: 'Advanced parameters' }));
    const rate = await screen.findByLabelText('File playback bitrate', { selector: 'input' });
    fireEvent.click(rate);
    fireEvent.click(await screen.findByRole('option', { name: '96 kbit/s', hidden: true }));
    await waitFor(() =>
      expect(playback.textContent).toContain('File 96 kbit/s · Batch 50'),
    );
    const batch = screen.getByLabelText('Packets per batch', { selector: 'input' });
    fireEvent.click(batch);
    fireEvent.click(await screen.findByRole('option', { name: '25', hidden: true }));
    await waitFor(() =>
      expect(playback.textContent).toContain('File 96 kbit/s · Batch 25'),
    );
  });

  it('merges display controls and puts the 3D attitude with touch and tilt history in one section', async () => {
    connect(A, state);
    const { container } = render(
      <MantineProvider><ToastHost />
        <Harness entry={A} onOpen={vi.fn()} />
      </MantineProvider>,
    );
    const bar = await waitFor(() => {
      const element = container.querySelector<HTMLElement>('.card-section-bar');
      expect(element).toBeTruthy();
      return element!;
    });
    const names = within(bar)
      .getAllByRole('button')
      .map((button) => button.getAttribute('aria-label'));
    expect(names).not.toContain('Backlight');
    expect(names).not.toContain('Screen glow');
    expect(names).not.toContain('Touch input');
    expect(names).not.toContain('Six axes');
    expect(names).not.toContain('Tilt history');
    expect(names).not.toContain('Advanced parameters');
    expect(names).toContain('Display & glow');
    expect(names).toContain('Attitude');

    fireEvent.click(within(bar).getByRole('button', { name: 'Display & glow' }));
    const screen = await waitFor(() => {
      const element = container.querySelector<HTMLElement>(
        '.card-section-temp[data-section-id="display-screen"]',
      );
      expect(element).toBeTruthy();
      return element!;
    });
    await waitFor(() => expect(screen.textContent).toContain('Screen backlight'));
    expect(screen.textContent).toContain('Screen glow');
    expect(screen.querySelectorAll('.panel')).toHaveLength(2);

    fireEvent.click(within(bar).getByRole('button', { name: 'Attitude' }));
    const attitude = await waitFor(() => {
      const element = container.querySelector<HTMLElement>(
        '.card-section-temp[data-section-id="attitude"]',
      );
      expect(element).toBeTruthy();
      return element!;
    });
    expect(await within(attitude).findByText('Accel')).toBeTruthy();
    expect(attitude.querySelector('.attitude-section-grid .attitude-scene')).toBeTruthy();
    expect(attitude.textContent).toContain('Touch');
    expect(attitude.textContent).toContain('Attitude history');
    expect(attitude.querySelectorAll('.panel')).toHaveLength(3);
  });

  it('keeps playback-only media sections gated to the speaker without capture or file modules', async () => {
    connect(A, { ...state, backed: 4, audio: 0, playback: 0 });
    const { container } = render(
      <MantineProvider><ToastHost />
        <Harness entry={A} onOpen={vi.fn()} />
      </MantineProvider>,
    );
    const bar = await waitFor(() => {
      const element = container.querySelector<HTMLElement>('.card-section-bar');
      expect(element).toBeTruthy();
      return element!;
    });
    expect(within(bar).getByRole('button', { name: 'Media playback' })).toBeTruthy();
    expect(within(bar).queryByRole('button', { name: 'Capture & mic' })).toBeNull();
    expect(within(bar).queryByRole('button', { name: 'Recordings' })).toBeNull();
    fireEvent.click(within(bar).getByRole('button', { name: 'Media playback' }));
    const playback = await waitFor(() => {
      const element = container.querySelector<HTMLElement>(
        '.card-section-temp[data-section-id="media-playback"]',
      );
      expect(element).toBeTruthy();
      return element!;
    });
    expect(playback.textContent).toContain('Device speaker');
    expect(playback.textContent).not.toContain('File playback');
    expect(playback.textContent).not.toContain('Local audio');
  });

  it('pins on long press, cancels on early release or move, and reorders pinned sections', async () => {
    connect(A, state);
    const { container } = render(
      <MantineProvider><ToastHost />
        <Harness entry={A} onOpen={vi.fn()} />
      </MantineProvider>,
    );
    await waitFor(() => expect(container.querySelector('.device-card-sections')).toBeTruthy());
    const bar = container.querySelector<HTMLElement>('.card-section-bar')!;
    const icon = (name: string) => within(bar).getByRole('button', { name });
    const temp = () => container.querySelector<HTMLElement>('.card-section-temp');
    const pinnedIds = () =>
      [...container.querySelectorAll<HTMLElement>('.card-section-pinned')].map(
        (element) => element.dataset.sectionId,
      );
    const storedPinned = () =>
      (
        JSON.parse(localStorage.getItem('vanling.card-sections') ?? '{}') as Record<
          string,
          { pinned: string[] }
        >
      )[A.address]?.pinned;

    const capture = icon('Capture & mic');
    fireEvent.pointerDown(capture, { pointerType: 'mouse', button: 0 });
    fireEvent.pointerUp(capture, { pointerType: 'mouse', button: 0 });
    fireEvent.click(capture);
    await waitFor(() => expect(temp()?.dataset.sectionId).toBe('media-capture'));
    expect(pinnedIds()).toEqual([]);

    const screen = icon('Display & glow');
    fireEvent.pointerDown(screen, { pointerType: 'touch' });
    fireEvent.pointerMove(screen, { pointerType: 'touch' });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 550));
    });
    fireEvent.pointerUp(screen, { pointerType: 'touch' });
    fireEvent.click(screen);
    await waitFor(() => expect(temp()?.dataset.sectionId).toBe('display-screen'));
    expect(pinnedIds()).toEqual([]);

    fireEvent.pointerDown(screen, { pointerType: 'mouse', button: 0 });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 550));
    });
    fireEvent.pointerUp(screen, { pointerType: 'mouse', button: 0 });
    fireEvent.click(screen);
    await waitFor(() => expect(pinnedIds()).toEqual(['display-screen']));
    expect(temp()).toBeNull();

    fireEvent.click(icon('Capture & mic'));
    const section = await waitFor(() => {
      const element = container.querySelector<HTMLElement>(
        '.card-section-temp[data-section-id="media-capture"]',
      );
      expect(element).toBeTruthy();
      return element!;
    });
    fireEvent.click(within(section).getByRole('button', { name: 'Pin Capture & mic' }));
    await waitFor(() => expect(pinnedIds()).toEqual(['display-screen', 'media-capture']));

    const source = container.querySelector<HTMLElement>(
      '.card-section-pinned[data-section-id="media-capture"]',
    )!;
    const target = container.querySelector<HTMLElement>(
      '.card-section-pinned[data-section-id="display-screen"]',
    )!;
    const dataTransfer = {
      effectAllowed: '',
      setData: vi.fn(),
      getData: vi.fn(() => 'media-capture'),
    };
    fireEvent.dragStart(
      within(source).getByRole('button', { name: 'Drag Capture & mic to reorder' }),
      { dataTransfer },
    );
    fireEvent.dragOver(target, { dataTransfer });
    fireEvent.drop(target, { dataTransfer });
    await waitFor(() => expect(pinnedIds()).toEqual(['media-capture', 'display-screen']));
    expect(storedPinned()).toEqual(['media-capture', 'display-screen']);

    const firstSection = container.querySelector<HTMLElement>(
      '.card-section-pinned[data-section-id="media-capture"]',
    )!;
    const up = within(firstSection).getByRole('button', { name: 'Move Capture & mic up' });
    expect((up as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(within(firstSection).getByRole('button', { name: 'Move Capture & mic down' }));
    await waitFor(() => expect(pinnedIds()).toEqual(['display-screen', 'media-capture']));
    expect(storedPinned()).toEqual(['display-screen', 'media-capture']);
  });

  it('persists pinned order and collapse state per device across remounts', async () => {
    connect(A, state);
    const view = render(
      <MantineProvider><ToastHost />
        <Harness entry={A} onOpen={vi.fn()} />
      </MantineProvider>,
    );
    await waitFor(() => expect(view.container.querySelector('.card-section-bar')).toBeTruthy());
    const bar = () => view.container.querySelector<HTMLElement>('.card-section-bar')!;
    fireEvent.click(within(bar()).getByRole('button', { name: 'Capture & mic' }));
    const temp = await waitFor(() => {
      const element = view.container.querySelector<HTMLElement>('.card-section-temp');
      expect(element).toBeTruthy();
      return element!;
    });
    const pinned = within(temp).getByRole('button', { name: 'Pin Capture & mic' });
    fireEvent.click(pinned);
    const capture = await waitFor(() => {
      const element = view.container.querySelector<HTMLElement>(
        '.card-section-pinned[data-section-id="media-capture"]',
      );
      expect(element).toBeTruthy();
      return element!;
    });
    fireEvent.click(within(capture).getByRole('button', { name: 'Collapse Capture & mic' }));
    await waitFor(() => expect(capture.querySelector('.card-section-body')).toBeNull());
    view.unmount();

    connect(B, state);
    const other = render(
      <MantineProvider><ToastHost />
        <Harness entry={B} onOpen={vi.fn()} />
      </MantineProvider>,
    );
    await waitFor(() => expect(other.container.querySelector('.card-section-bar')).toBeTruthy());
    expect(other.container.querySelector('.card-section-pinned')).toBeNull();
    other.unmount();

    const again = render(
      <MantineProvider><ToastHost />
        <Harness entry={A} onOpen={vi.fn()} />
      </MantineProvider>,
    );
    const restored = await waitFor(() => {
      const element = again.container.querySelector<HTMLElement>(
        '.card-section-pinned[data-section-id="media-capture"]',
      );
      expect(element).toBeTruthy();
      return element!;
    });
    expect(restored.querySelector('.card-section-body')).toBeNull();
    fireEvent.click(within(restored).getByRole('button', { name: 'Expand Capture & mic' }));
    await waitFor(() => expect(restored.querySelector('.card-section-body')).toBeTruthy());
  });

  it('keeps media sections in the icon bar without the media summary row', async () => {
    connect(A, state);
    render(
      <MantineProvider><ToastHost />
        <Harness entry={A} onOpen={vi.fn()} />
      </MantineProvider>,
    );
    await waitFor(() => expect(document.querySelector('.device-card-summary')).toBeTruthy());
    expect(document.querySelector('.card-media-row')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'More actions desk' }));
    fireEvent.click(await screen.findByText('Compact'));
    await waitFor(() => expect(document.querySelector('.device-card-summary')?.getAttribute('data-size')).toBe('compact'));
    expect(document.querySelector('.card-media-row')).toBeNull();
    const bar = document.querySelector<HTMLElement>('.card-section-bar')!;
    fireEvent.click(within(bar).getByRole('button', { name: 'Media playback' }));
    const temp = await waitFor(() => {
      const element = document.querySelector<HTMLElement>(
        '.card-section-temp[data-section-id="media-playback"]',
      );
      expect(element).toBeTruthy();
      return element!;
    });
    expect(await within(temp).findByRole('button', { name: 'Choose file' })).toBeTruthy();
    expect(within(temp).getByText('Local audio')).toBeTruthy();
    expect(within(temp).getByText('Device speaker')).toBeTruthy();
  });

  it('maps legacy selections onto merged tabs and stacks generic modules together', async () => {
    const customManifest = {
      ...manifest,
      modules: [
        ...manifest.modules,
        {
          type: 'custom',
          instance: 0,
          version: '1.0',
          fields: ['level'],
          groups: ['extra'],
          actions: ['ping'],
          assets: [],
        },
        {
          type: 'custom',
          instance: 1,
          version: '2.0',
          fields: ['level'],
          groups: ['extra'],
          actions: ['ping'],
          assets: [],
        },
      ],
    };
    connect(A, state, customManifest);
    const onSelect = vi.fn();
    const props = {
      entry: A,
      onEdit: vi.fn(),
      onRemove: vi.fn(),
      onSelect,
    };
    const { rerender } = render(
      <MantineProvider><ToastHost />
        <DeviceWorkspace {...props} selection="rgb" />
      </MantineProvider>,
    );
    const tab = (name: string) => within(screen.getByRole('tablist', { name: 'Device workspace' })).getByRole('tab', { name });
    await waitFor(() => expect(tab('Display & lighting').getAttribute('aria-selected')).toBe('true'));
    expect(await screen.findByText('Screen glow')).toBeTruthy();

    for (const legacy of ['camera', 'audio', 'media', 'playback']) {
      rerender(
        <MantineProvider><ToastHost />
          <DeviceWorkspace {...props} selection={legacy} />
        </MantineProvider>,
      );
      await waitFor(() =>
        expect(tab('Overview & controls').getAttribute('aria-selected')).toBe('true'),
      );
      expect(screen.queryByRole('tab', { name: 'Media' })).toBeNull();
      expect(document.querySelector('.media-tabs')).toBeNull();
    }

    rerender(
      <MantineProvider><ToastHost />
        <DeviceWorkspace {...props} selection="network" />
      </MantineProvider>,
    );
    await waitFor(() => expect(tab('System & network').getAttribute('aria-selected')).toBe('true'));
    expect(await screen.findByText('Firmware')).toBeTruthy();
    expect(screen.getByText('Network')).toBeTruthy();

    const names = within(screen.getByRole('tablist', { name: 'Device workspace' }))
      .getAllByRole('tab')
      .map((item) => item.textContent);
    expect(names).toEqual([
      'Overview & controls',
      'Display & lighting',
      'Attitude',
      'System & network',
      'Generic modules',
    ]);

    rerender(
      <MantineProvider><ToastHost />
        <DeviceWorkspace {...props} selection="module:custom:0" />
      </MantineProvider>,
    );
    await waitFor(() => expect(tab('Generic modules').getAttribute('aria-selected')).toBe('true'));
    const body = document.querySelector<HTMLElement>('.workspace-body')!;
    await waitFor(() => expect(body.textContent).toContain('custom'));
    expect(body.textContent).toContain('instance 1');
    expect(onSelect).not.toHaveBeenCalled();
  });
});

describe('the enhanced matrix filtering, sorting and details', () => {
  it('trims hidden selections, keeps global toast feedback, sorts rows and keeps state across the workspace', async () => {
    const aState: DeviceState = { ...state, roles: [1, 0], backed: 31, audio: 0, playback: 1, muted: false };
    const bState: DeviceState = { ...state, roles: [0, 2], backed: 16, audio: 0, playback: 0 };
    const socketA = connect(A, aState);
    const socketB = connect(B, bState);
    sessionFor(C);
    render(
      <MantineProvider><ToastHost />
        <DeviceMatrix entries={[A, B, C]} onClose={vi.fn()} onEdit={vi.fn()} onRemove={vi.fn()} />
      </MantineProvider>,
    );

    const row = (address: string) =>
      document.querySelector<HTMLElement>(`.matrix-row[data-address="${address}"]`);
    const rowOrder = () =>
      [...document.querySelectorAll<HTMLElement>('.matrix-row')].map((element) => element.dataset.address);
    await waitFor(() => expect(row(A.address)).toBeTruthy());
    expect(document.querySelector('.matrix-modal')).toBeTruthy();
    expect(document.querySelector('.matrix-stats')?.textContent).toContain('Online');
    expect(document.querySelector('.matrix-stats')?.textContent).toContain('2');

    fireEvent.click(within(row(A.address)!).getByRole('checkbox'));
    fireEvent.click(within(row(B.address)!).getByRole('checkbox'));
    await waitFor(() => expect(screen.getByText('2 selected')).toBeTruthy());

    fireEvent.click(screen.getByRole('button', { name: 'Mute desk' }));
    const rowFeedback = (address: string) =>
      row(address)?.querySelector('.command-feedback-slot')?.textContent ?? '';
    await waitFor(() => expect(rowFeedback(A.address)).toContain('sent'));
    expect(sent(socketA).at(-1)).toMatchObject({ t: 'op', op: 'playback', action: 'mute', muted: true });
    expect(sent(socketB).filter((line) => line.t === 'op')).toHaveLength(0);
    expect(document.querySelector('.matrix-feedback-summary')).toBeNull();
    expect(document.querySelector('.toast-host')).toBeNull();
    expect(rowFeedback(B.address)).toBe('');

    const search = screen.getByLabelText('Search devices');
    fireEvent.change(search, { target: { value: 'lamp' } });
    await waitFor(() => expect(row(A.address)).toBeNull());
    expect(row(B.address)).toBeTruthy();
    expect(row(C.address)).toBeNull();
    await waitFor(() => expect(screen.getByText('1 selected')).toBeTruthy());
    expect(rowFeedback(B.address)).toBe('');
    fireEvent.change(search, { target: { value: '' } });
    await waitFor(() => expect(row(A.address)).toBeTruthy());
    expect((within(row(A.address)!).getByRole('checkbox') as HTMLInputElement).checked).toBe(false);
    expect((within(row(B.address)!).getByRole('checkbox') as HTMLInputElement).checked).toBe(true);

    const status = screen.getByLabelText('Status filter');
    fireEvent.change(status, { target: { value: 'offline' } });
    await waitFor(() => expect(row(C.address)).toBeTruthy());
    expect(row(A.address)).toBeNull();
    expect(row(B.address)).toBeNull();
    await waitFor(() => expect(screen.getByText('0 selected')).toBeTruthy());
    fireEvent.change(status, { target: { value: 'all' } });
    await waitFor(() => expect(row(A.address)).toBeTruthy());

    const capability = screen.getByLabelText('Capability filter');
    fireEvent.change(capability, { target: { value: 'camera' } });
    await waitFor(() => expect(row(A.address)).toBeTruthy());
    expect(row(B.address)).toBeNull();
    expect(row(C.address)).toBeNull();
    fireEvent.change(capability, { target: { value: 'all' } });
    await waitFor(() => expect(row(B.address)).toBeTruthy());

    const sortDevice = screen.getByRole('button', { name: 'Sort by Device' });
    fireEvent.click(sortDevice);
    await waitFor(() => expect(rowOrder()).toEqual([A.address, B.address, C.address]));
    fireEvent.click(sortDevice);
    await waitFor(() => expect(rowOrder()).toEqual([C.address, B.address, A.address]));
    fireEvent.click(sortDevice);
    await waitFor(() => expect(rowOrder()).toEqual([A.address, B.address, C.address]));
    fireEvent.click(sortDevice);
    await waitFor(() => expect(rowOrder()).toEqual([C.address, B.address, A.address]));

    fireEvent.click(screen.getByRole('button', { name: 'Inspect desk' }));
    const detail = document.querySelector<HTMLElement>('.matrix-detail')!;
    expect(detail.getAttribute('aria-label')).toBe('Device details');
    await waitFor(() => expect(within(detail).getByText('Identity')).toBeTruthy());
    expect(within(detail).getAllByText('http://192.168.1.20').length).toBeGreaterThan(0);
    expect(within(detail).getByRole('button', { name: 'Mute' })).toBeTruthy();
    expect(within(detail).getByRole('button', { name: 'Stop' })).toBeTruthy();
    fireEvent.click(within(detail).getByRole('button', { name: 'Mute' }));
    await waitFor(() =>
      expect(sent(socketA).filter((line) => line.t === 'op').at(-1)).toMatchObject({
        t: 'op',
        op: 'playback',
        action: 'mute',
        muted: true,
      }),
    );

    fireEvent.change(search, { target: { value: 'lamp' } });
    await waitFor(() => expect(row(B.address)).toBeTruthy());
    fireEvent.click(within(row(B.address)!).getByRole('checkbox'));
    await waitFor(() => expect(screen.getByText('1 selected')).toBeTruthy());
    fireEvent.click(screen.getByRole('button', { name: 'Inspect lamp' }));
    await waitFor(() => expect(within(document.querySelector<HTMLElement>('.matrix-detail')!).getByText('Identity')).toBeTruthy());
    fireEvent.click(screen.getByRole('button', { name: 'Open workspace' }));
    await waitFor(() => expect(document.querySelector('.matrix-workspace')).toBeTruthy());
    const workspace = document.querySelector<HTMLElement>('.matrix-workspace')!;
    await waitFor(() => expect(within(workspace).getByRole('tab', { name: 'Overview & controls' })).toBeTruthy());
    expect(within(workspace).getByText('lamp · workspace')).toBeTruthy();
    expect(window.location.hash).toBe('');
    fireEvent.click(within(workspace).getByRole('button', { name: /Back to matrix/ }));
    await waitFor(() => expect(document.querySelector('.matrix-workspace')).toBeNull());
    expect((screen.getByLabelText('Search devices') as HTMLInputElement).value).toBe('lamp');
    expect(row(A.address)).toBeNull();
    expect(row(B.address)).toBeTruthy();
    expect(screen.getByText('1 selected')).toBeTruthy();
    expect((within(row(B.address)!).getByRole('checkbox') as HTMLInputElement).checked).toBe(true);
  });
});
