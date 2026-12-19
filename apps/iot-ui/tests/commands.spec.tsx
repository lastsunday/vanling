import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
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
});

afterEach(() => {
  cleanup();
  closeAllSessions();
  clearToasts();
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
    const toasts = () => document.querySelector<HTMLElement>('.toast-host')!;
    await waitFor(() => expect(toasts().textContent).toContain('sent'));
    expect(toasts().textContent).toContain('unsupported');
    expect(toasts().textContent).not.toContain('offline');
    expect(within(row(A.address)).queryByText('sent')).toBeNull();
    expect(within(row(B.address)).queryByText('unsupported')).toBeNull();
    expect(sent(socketA).at(-1)).toMatchObject({
      t: 'op',
      op: 'playback',
      action: 'mute',
      muted: true,
    });
    expect(sent(socketB).filter((line) => line.t === 'op')).toHaveLength(0);

    fireEvent.click(checkbox(C.address));
    await waitFor(() => expect(screen.getByText('3 selected')).toBeTruthy());
    expect(toasts().textContent).toContain('sent');
    expect(selectAll.checked).toBe(true);

    fireEvent.click(button('Lights on'));
    await waitFor(() => expect(toasts().textContent).toContain('offline'));
    expect(toasts().textContent).toContain('sent');
    expect(within(row(C.address)).queryByText('offline')).toBeNull();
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
    expect(toasts().textContent).toContain('offline');

    fireEvent.click(checkbox(A.address));
    fireEvent.click(checkbox(B.address));
    fireEvent.click(button('Stop tasks'));
    await waitFor(() => expect(toasts().textContent).toContain('stopped'));
    expect(toasts().textContent).toContain('no tasks');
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
    expect(summary.textContent).toContain('Telemetry');
    expect(summary.textContent).toContain('1 KiB / 2 KiB');
    expect(summary.textContent).toContain('-55 dBm');
    expect(summary.textContent).toContain('0 LSB');
    expect(summary.textContent).toContain('Six axes');
    expect(summary.textContent).toContain('1.0°');
    expect(summary.textContent).toContain('-2.0°');
    expect(summary.textContent).toContain('3.0°');
    expect(summary.textContent).toContain('Device playback');
    expect(summary.textContent).toContain('Basic info');
    expect(summary.textContent).toContain('Identity');
    expect(within(summary).getByRole('button', { name: 'Stop' })).toBeTruthy();
    expect(within(summary).getByRole('button', { name: 'Play a prompt tone' })).toBeTruthy();
    expect(within(summary).getByRole('button', { name: 'Mute' })).toBeTruthy();
    expect(within(summary).getByRole('button', { name: 'Lights on' })).toBeTruthy();
    expect(within(summary).getByRole('button', { name: 'Lights off' })).toBeTruthy();
    expect(within(summary).getByRole('button', { name: 'Open audio' })).toBeTruthy();
    expect(within(summary).getByRole('button', { name: 'Open camera' })).toBeTruthy();
    expect(within(summary).getByRole('button', { name: 'Stop tasks' })).toBeTruthy();
    expect(summary.textContent).toContain('Screen backlight');
    expect(summary.textContent).toContain('Lamp 2 · Brightness');
    expect(container.querySelector('.device-panel')).toBeNull();

    const main = container.querySelector<HTMLButtonElement>('.device-card-main')!;
    fireEvent.click(main);
    const tabs = await screen.findByRole('tablist', { name: 'Device workspace' });
    expect(tabs).toBeTruthy();
    const drawer = document.querySelector<HTMLElement>('.workspace-drawer')!;
    expect(drawer).toBeTruthy();
    expect(main.getAttribute('aria-expanded')).toBe('true');
    expect(window.location.hash).toBe('');
    expect(onOpen).not.toHaveBeenCalled();
    const workspace = () => drawer.querySelector<HTMLElement>('.device-workspace')!;
    const expandedSummary = container.querySelector<HTMLElement>('.device-card-summary')!;
    expect(expandedSummary).toBeTruthy();
    expect(expandedSummary.contains(workspace())).toBe(false);
    expect(await within(workspace()).findByText('Identity')).toBeTruthy();
    expect(workspace().querySelector('.device-controls')).toBeTruthy();
    const tab = (name: string) => within(screen.getByRole('tablist', { name: 'Device workspace' })).getByRole('tab', { name });
    expect(tab('Overview & controls').getAttribute('aria-selected')).toBe('true');

    fireEvent.click(tab('Display & lighting'));
    await waitFor(() => expect(tab('Display & lighting').getAttribute('aria-selected')).toBe('true'));
    expect(window.location.hash).toBe('');
    expect(onOpen).not.toHaveBeenCalled();
    expect(await within(workspace()).findByText('Screen glow')).toBeTruthy();
    await waitFor(() => {
      const sub = socket.sent
        .map((line) => JSON.parse(line) as Record<string, unknown>)
        .filter((line) => line.t === 'sub')
        .at(-1);
      const requested = String(sub?.fields).split(',');
      for (const field of ['page', 'roles', 'backlight']) {
        expect(requested).toContain(field);
      }
    });

    fireEvent.click(within(workspace()).getByRole('button', { name: 'Enlarge workspace' }));
    await waitFor(() => expect(document.querySelector('.workspace-modal')).toBeTruthy());
    expect(window.location.hash).toBe('');
    expect(onOpen).not.toHaveBeenCalled();
    const modal = () => document.querySelector<HTMLElement>('.workspace-modal')!;
    expect(within(modal()).getByRole('tab', { name: 'Display & lighting' }).getAttribute('aria-selected')).toBe('true');
    expect(container.querySelector('.device-card-summary')).toBeTruthy();

    const close = document.querySelector<HTMLButtonElement>('.workspace-modal .mantine-Modal-close');
    expect(close).toBeTruthy();
    fireEvent.click(close!);
    await waitFor(() => expect(document.querySelector('.workspace-modal')).toBeNull());
    expect(window.location.hash).toBe('');
    expect(sent(socket).filter((line) => line.t === 'op')).toHaveLength(0);

    fireEvent.click(main);
    await waitFor(() => expect(document.querySelector('.workspace-drawer .device-workspace')).toBeTruthy());
    expect(tab('Display & lighting').getAttribute('aria-selected')).toBe('true');
    fireEvent.click(tab('Overview & controls'));
    await waitFor(() => expect(tab('Overview & controls').getAttribute('aria-selected')).toBe('true'));
    fireEvent.click(screen.getByRole('button', { name: 'Open full console' }));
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

    fireEvent.click(within(summary).getByRole('button', { name: 'Play a prompt tone' }));
    expect(lastOp()).toMatchObject({ op: 'playback', action: 'next' });
    fireEvent.click(within(summary).getByRole('button', { name: 'Mute' }));
    expect(lastOp()).toMatchObject({ op: 'playback', action: 'mute', muted: true });
    fireEvent.click(within(summary).getByRole('button', { name: 'Lights off' }));
    expect(ops()).toContainEqual(
      expect.objectContaining({ op: 'glow', scope: 0 }),
    );
    expect(ops()).toContainEqual(
      expect.objectContaining({ op: 'lamp', instance: 1, mode: 'off', brightness: 60 }),
    );
    fireEvent.click(within(summary).getByRole('button', { name: 'Lights on' }));
    expect(ops()).toContainEqual(
      expect.objectContaining({ op: 'glow', scope: 2, peak: 128 }),
    );
    expect(ops()).toContainEqual(
      expect.objectContaining({ op: 'lamp', instance: 1, mode: 'solid', brightness: 60 }),
    );

    const sliders = within(summary).getAllByRole('slider');
    expect(sliders).toHaveLength(2);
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

    fireEvent.click(within(summary).getByRole('button', { name: 'Stop tasks' }));
    expect(lastOp()).toMatchObject({ op: 'playback', action: 'mute', muted: true });
    await waitFor(() =>
      expect(document.querySelector('.toast-host')?.textContent).toContain('stopped'),
    );
    expect(within(summary).queryByText('stopped')).toBeNull();
  });

  it('opens the media workspace from summary entries and keeps summary fields subscribed', async () => {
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
    fireEvent.click(within(summary).getByRole('button', { name: 'Open audio' }));
    expect(await screen.findByText('Hear the device microphone')).toBeTruthy();
    const tab = (name: string) => within(screen.getByRole('tablist', { name: 'Device workspace' })).getByRole('tab', { name });
    await waitFor(() => expect(tab('Media').getAttribute('aria-selected')).toBe('true'));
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

    fireEvent.click(document.querySelector<HTMLButtonElement>('.device-card-main')!);
    await waitFor(() => expect(document.querySelector('.workspace-drawer .device-workspace')).toBeTruthy());
    expect(document.querySelector('.device-panel')).toBeNull();
    expect(document.querySelector('.device-card-summary')).toBeTruthy();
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

    fireEvent.click(within(document.querySelector<HTMLElement>('.device-card-summary')!).getByRole('button', { name: 'Open camera' }));
    expect(await screen.findByText('Device picture')).toBeTruthy();
    await waitFor(() => expect(tab('Media').getAttribute('aria-selected')).toBe('true'));
    expect(FakeSocket.sockets.some((item) => item.url.endsWith('/ws/video'))).toBe(true);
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

    rerender(
      <MantineProvider><ToastHost />
        <DeviceWorkspace {...props} selection="camera" />
      </MantineProvider>,
    );
    await waitFor(() => expect(tab('Media').getAttribute('aria-selected')).toBe('true'));
    expect(await screen.findByText('Device picture')).toBeTruthy();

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
      'Media',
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
    await waitFor(() => expect(document.querySelector('.toast-host')?.textContent).toContain('sent'));
    expect(sent(socketA).at(-1)).toMatchObject({ t: 'op', op: 'playback', action: 'mute', muted: true });
    expect(sent(socketB).filter((line) => line.t === 'op')).toHaveLength(0);
    expect(document.querySelector('.matrix-feedback-summary')).toBeNull();
    expect(within(row(A.address)!).queryByText('sent')).toBeNull();

    const search = screen.getByLabelText('Search devices');
    fireEvent.change(search, { target: { value: 'lamp' } });
    await waitFor(() => expect(row(A.address)).toBeNull());
    expect(row(B.address)).toBeTruthy();
    expect(row(C.address)).toBeNull();
    await waitFor(() => expect(screen.getByText('1 selected')).toBeTruthy());
    expect(document.querySelector('.toast-host')?.textContent).toContain('sent');
    expect(within(row(B.address)!).queryByText('sent')).toBeNull();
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
