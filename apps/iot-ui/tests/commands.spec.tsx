import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { CommandPalette } from '../src/components/CommandPalette';
import { DeviceMatrix } from '../src/components/DeviceMatrix';
import { sessionFor, closeAllSessions } from '../src/hub';
import type { DeviceEntry } from '../src/devices';
import type { DeviceState } from '../src/schemas';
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

function connect(entryValue: DeviceEntry, deviceState: DeviceState) {
  sessionFor(entryValue);
  const socket = FakeSocket.sockets[FakeSocket.sockets.length - 1]!;
  socket.open();
  socket.receive({ t: 'ready' });
  socket.receive({ t: 'describe', id: 1, device: { ...info, name: entryValue.label ?? 'vanling' }, manifest });
  socket.receive({ t: 'state', state: deviceState });
  return socket;
}

const sent = (socket: FakeSocket) =>
  socket.sent.map((line) => JSON.parse(line) as Record<string, unknown>);

beforeEach(async () => {
  await import('../src/i18n');
  vi.stubGlobal('BroadcastChannel', undefined);
  vi.stubGlobal('WebSocket', FakeSocket);
  FakeSocket.sockets.length = 0;
  localStorage.clear();
});

afterEach(() => {
  cleanup();
  closeAllSessions();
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
      <MantineProvider>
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
      <MantineProvider>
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
      <MantineProvider>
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
    await waitFor(() => expect(within(row(A.address)).getByText('sent')).toBeTruthy());
    expect(within(row(B.address)).getByText('unsupported')).toBeTruthy();
    expect(row(C.address).textContent).not.toContain('offline');
    expect(sent(socketA).at(-1)).toMatchObject({
      t: 'op',
      op: 'playback',
      action: 'mute',
      muted: true,
    });
    expect(sent(socketB).filter((line) => line.t === 'op')).toHaveLength(0);

    fireEvent.click(checkbox(C.address));
    await waitFor(() => expect(screen.getByText('3 selected')).toBeTruthy());
    expect(within(row(A.address)).queryByText('sent')).toBeNull();
    expect(selectAll.checked).toBe(true);

    fireEvent.click(button('Lights on'));
    await waitFor(() => expect(within(row(A.address)).getByText('sent')).toBeTruthy());
    expect(within(row(B.address)).getByText('sent')).toBeTruthy();
    expect(within(row(C.address)).getByText('offline')).toBeTruthy();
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
    expect(within(row(A.address)).queryByText('sent')).toBeNull();

    fireEvent.click(checkbox(A.address));
    fireEvent.click(checkbox(B.address));
    fireEvent.click(button('Stop tasks'));
    await waitFor(() => expect(within(row(A.address)).getByText('stopped')).toBeTruthy());
    expect(within(row(B.address)).getByText('none')).toBeTruthy();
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
