import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DeviceSession } from '../src/session';
import { info, makeEntry, manifest, state } from './fixtures';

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

class FakeChannel {
  static readonly peers = new Set<FakeChannel>();
  onmessage: ((event: { data: unknown }) => void) | null = null;
  constructor(readonly name: string) {
    FakeChannel.peers.add(this);
  }
  postMessage(message: unknown) {
    for (const peer of FakeChannel.peers) {
      if (peer !== this && peer.name === this.name) {
        peer.onmessage?.({ data: structuredClone(message) });
      }
    }
  }
  close() {
    FakeChannel.peers.delete(this);
  }
}

const sent = (socket: FakeSocket) =>
  socket.sent.map((line) => JSON.parse(line) as Record<string, unknown>);

beforeEach(() => {
  FakeSocket.sockets.length = 0;
  FakeChannel.peers.clear();
  localStorage.clear();
  vi.stubGlobal('WebSocket', FakeSocket);
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const entry = makeEntry({ addresses: ['http://192.168.1.20'], addedAt: 1 });

describe('a device session', () => {
  it('owns one socket, records history and forwards commands and subscriptions', () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    const session = new DeviceSession(entry);
    const snapshots: number[] = [];
    const stop = session.subscribe(() => snapshots.push(session.getSnapshot().revision));
    const socket = FakeSocket.sockets[0]!;
    socket.open();
    socket.receive({ t: 'ready' });
    socket.receive({ t: 'describe', id: 1, device: info, manifest });
    socket.receive({ t: 'state', state: { ...state, level: 7 } });

    expect(session.getSnapshot()).toMatchObject({ status: 'open', device: info, manifest });
    expect(session.getSnapshot().state?.level).toBe(7);
    expect(session.history.ring.size).toBe(1);
    expect(session.history.ring.latest()).toMatchObject({
      rxBytes: 3_072,
      txBytes: 512,
      wsSessions: 2,
      wsRxBytes: 2_048,
      wsTxBytes: 1_024,
      wsRxMessages: 34,
      wsTxMessages: 21,
    });
    expect(snapshots.length).toBeGreaterThan(0);

    expect(session.sendAction({ op: 'audio', action: 'start' })).toBe(true);
    expect(session.sendMedia({ audio: true })).toBe(true);
    session.setFields(['link']);
    session.setFields(['link']);
    session.setFields(null);

    const types = sent(socket).map((line) => line.t);
    expect(types).toContain('op');
    expect(types).toContain('media');
    expect(sent(socket).filter((line) => line.t === 'sub')).toEqual([
      { t: 'sub', fields: 'link' },
      { t: 'sub' },
    ]);
    session.close();
    expect(socket.readyState).toBe(3);
    stop();
  });

  it('shares one leader socket across tabs and unions their field requests', () => {
    vi.stubGlobal('BroadcastChannel', FakeChannel);
    const leader = new DeviceSession(entry);
    const follower = new DeviceSession(entry);
    expect(leader.isLeader).toBe(true);
    expect(follower.isLeader).toBe(false);
    expect(FakeSocket.sockets).toHaveLength(1);
    const socket = FakeSocket.sockets[0]!;
    socket.open();
    socket.receive({ t: 'ready' });
    socket.receive({ t: 'describe', id: 1, device: info, manifest });
    socket.receive({ t: 'state', state });

    leader.setFields(['health', 'dropped']);
    follower.setFields(['link']);
    expect(sent(socket).filter((line) => line.t === 'sub').at(-1)).toEqual({
      t: 'sub',
      fields: 'health,dropped,link',
    });

    expect(follower.sendAction({ op: 'playback', action: 'play', sound: 'tap' })).toBe(true);
    expect(sent(socket).at(-1)).toMatchObject({ t: 'op', op: 'playback', action: 'play', sound: 'tap' });

    const followerState = follower.getSnapshot();
    expect(followerState.status).toBe('open');

    socket.sent.length = 0;
    expect(leader.refresh()).toBe(true);
    expect(sent(socket)).toEqual([{ t: 'state', id: expect.any(Number) }]);
    expect(follower.refresh()).toBe(true);
    expect(sent(socket)).toHaveLength(2);
    expect(sent(socket)[1]).toMatchObject({ t: 'state' });

    follower.close();
    expect(sent(socket).filter((line) => line.t === 'sub').at(-1)).toEqual({
      t: 'sub',
      fields: 'health,dropped',
    });
    expect(leader.isLeader).toBe(true);

    leader.disconnect();
    socket.sent.length = 0;
    expect(leader.refresh()).toBe(false);
    expect(follower.refresh()).toBe(false);
    expect(sent(socket)).toEqual([]);
    expect(FakeSocket.sockets).toHaveLength(1);
    leader.close();
  });

  it('refuses a refresh while connecting without triggering a reconnect', () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    const session = new DeviceSession(entry);
    const socket = FakeSocket.sockets[0]!;
    expect(session.getSnapshot().status).toBe('connecting');
    expect(session.refresh()).toBe(false);
    expect(sent(socket)).toHaveLength(0);
    expect(FakeSocket.sockets).toHaveLength(1);

    socket.open();
    socket.receive({ t: 'ready' });
    expect(session.getSnapshot().status).toBe('connecting');
    expect(session.refresh()).toBe(false);
    socket.receive({ t: 'describe', id: 1, device: info, manifest });
    expect(session.getSnapshot().status).toBe('open');
    socket.sent.length = 0;
    expect(session.refresh()).toBe(true);
    expect(sent(socket)).toEqual([{ t: 'state', id: expect.any(Number) }]);
    session.close();
  });

  it('unions page and named field owners across tabs and clears owners independently', () => {
    vi.stubGlobal('BroadcastChannel', FakeChannel);
    const leader = new DeviceSession(entry);
    const follower = new DeviceSession(entry);
    const socket = FakeSocket.sockets[0]!;
    socket.open();
    socket.receive({ t: 'ready' });
    socket.receive({ t: 'describe', id: 1, device: info, manifest });
    socket.receive({ t: 'state', state });

    leader.setFields(['health'], 'page');
    leader.setFields(['audio'], 'media');
    follower.setFields(['link'], 'page');
    follower.setFields(['level'], 'media');
    expect(sent(socket).filter((line) => line.t === 'sub').at(-1)).toEqual({
      t: 'sub',
      fields: 'health,link,audio,level',
    });

    follower.clearFields('media');
    expect(sent(socket).filter((line) => line.t === 'sub').at(-1)).toEqual({
      t: 'sub',
      fields: 'health,link,audio',
    });

    leader.clearFields('media');
    expect(sent(socket).filter((line) => line.t === 'sub').at(-1)).toEqual({
      t: 'sub',
      fields: 'health,link',
    });

    follower.close();
    expect(sent(socket).filter((line) => line.t === 'sub').at(-1)).toEqual({
      t: 'sub',
      fields: 'health',
    });
    leader.close();
  });

  it('pauses the console socket on disconnect until reconnect, across tabs and reloads', () => {
    vi.stubGlobal('BroadcastChannel', FakeChannel);
    const leader = new DeviceSession(entry);
    const follower = new DeviceSession(entry);
    const socket = FakeSocket.sockets[0]!;
    socket.open();
    socket.receive({ t: 'ready' });
    socket.receive({ t: 'describe', id: 1, device: info, manifest });
    socket.receive({ t: 'state', state });
    expect(follower.getSnapshot().status).toBe('open');

    follower.disconnect();
    expect(leader.getSnapshot().status).toBe('disconnected');
    expect(follower.getSnapshot().status).toBe('disconnected');
    expect(socket.readyState).toBe(3);
    expect(FakeSocket.sockets).toHaveLength(1);
    expect(localStorage.getItem(`vanling.paused.${entry.id}`)).toBe('1');
    leader.disconnect();
    expect(FakeSocket.sockets).toHaveLength(1);

    // A fresh tab opens paused and does not open a socket until someone reconnects.
    const fresh = new DeviceSession(entry);
    expect(fresh.getSnapshot().status).toBe('disconnected');
    expect(FakeSocket.sockets).toHaveLength(1);

    leader.reconnect();
    leader.reconnect();
    expect(leader.getSnapshot().status).toBe('connecting');
    expect(follower.getSnapshot().status).toBe('connecting');
    expect(fresh.getSnapshot().status).toBe('connecting');
    expect(leader.isLeader).toBe(true);
    expect(FakeSocket.sockets).toHaveLength(2);
    const next = FakeSocket.sockets[1]!;
    next.open();
    next.receive({ t: 'ready' });
    next.receive({ t: 'describe', id: 1, device: info });
    expect(follower.getSnapshot().status).toBe('open');
    expect(fresh.getSnapshot().status).toBe('open');
    fresh.close();
    follower.close();
    leader.close();
  });

  it('lets a resumed follower take over when the paused leader lease expired', () => {
    vi.stubGlobal('BroadcastChannel', FakeChannel);
    const leader = new DeviceSession(entry);
    const follower = new DeviceSession(entry);
    const first = FakeSocket.sockets[0]!;
    first.open();
    first.receive({ t: 'ready' });
    first.receive({ t: 'describe', id: 1, device: info });
    leader.disconnect();
    expect(leader.isLeader).toBe(true);
    localStorage.removeItem(`vanling.session.${entry.id}`);

    follower.reconnect();
    expect(follower.isLeader).toBe(true);
    expect(leader.isLeader).toBe(false);
    expect(FakeSocket.sockets).toHaveLength(2);
    const next = FakeSocket.sockets[1]!;
    next.open();
    next.receive({ t: 'ready' });
    next.receive({ t: 'describe', id: 1, device: info });
    expect(follower.getSnapshot().status).toBe('open');
    expect(leader.getSnapshot().status).toBe('open');
    follower.close();
    leader.close();
  });

  it('relays files requests and events between leader and follower tabs', async () => {
    vi.stubGlobal('BroadcastChannel', FakeChannel);
    const leader = new DeviceSession(entry);
    const follower = new DeviceSession(entry);
    const socket = FakeSocket.sockets[0]!;
    socket.open();
    socket.receive({ t: 'ready' });
    socket.receive({ t: 'describe', id: 1, device: info, manifest });

    const listed = follower.requestFiles({ action: 'list', path: '' });
    const listFrame = sent(socket).at(-1)!;
    expect(listFrame).toMatchObject({ t: 'op', op: 'files', action: 'list', path: '' });
    socket.receive({
      t: 'ack',
      id: listFrame.id,
      files: { action: 'list', path: '', entries: [], total: 0 },
    });
    await expect(listed).resolves.toEqual({
      action: 'list',
      path: '',
      entries: [],
      total: 0,
    });

    const failed = follower.requestFiles({ action: 'stat', path: 'missing' });
    const statFrame = sent(socket).at(-1)!;
    socket.receive({ t: 'err', id: statFrame.id, msg: 'no such file' });
    await expect(failed).rejects.toThrow('no such file');

    const direct = leader.requestFiles({ action: 'mkdir', path: 'new' });
    const mkdirFrame = sent(socket).at(-1)!;
    socket.receive({ t: 'ack', id: mkdirFrame.id, files: { action: 'mkdir', path: 'new' } });
    await expect(direct).resolves.toEqual({ action: 'mkdir', path: 'new' });

    const events: unknown[] = [];
    follower.onFilesEvent((event) => events.push(event));
    socket.receive({ t: 'files', transfer: 3, event: 'progress', offset: 2048, total: 4096 });
    expect(events).toEqual([{ event: 'progress', transfer: 3, offset: 2048, total: 4096 }]);

    const aborted = follower.requestFiles({ action: 'list', path: 'later' });
    leader.disconnect();
    await expect(aborted).rejects.toThrow('session paused');

    follower.close();
    leader.close();
  });

  it('marks every tab lost on reboot and reconnects them', () => {
    vi.stubGlobal('BroadcastChannel', FakeChannel);
    vi.useFakeTimers();
    const leader = new DeviceSession(entry);
    const follower = new DeviceSession(entry);
    const socket = FakeSocket.sockets[0]!;
    socket.open();
    socket.receive({ t: 'ready' });
    socket.receive({ t: 'describe', id: 1, device: info, manifest });
    socket.receive({ t: 'state', state });
    expect(follower.getSnapshot().status).toBe('open');

    expect(follower.sendAction({ op: 'system', action: 'reboot' })).toBe(true);
    expect(sent(socket).at(-1)).toMatchObject({ t: 'op', op: 'system', action: 'reboot' });
    expect(leader.getSnapshot().status).toBe('lost');
    expect(follower.getSnapshot().status).toBe('lost');
    expect(FakeSocket.sockets).toHaveLength(1);

    vi.advanceTimersByTime(600);
    expect(FakeSocket.sockets).toHaveLength(2);
    expect(leader.getSnapshot().status).toBe('connecting');
    expect(follower.getSnapshot().status).toBe('connecting');
    const next = FakeSocket.sockets[1]!;
    next.open();
    next.receive({ t: 'ready' });
    next.receive({ t: 'describe', id: 1, device: info });
    expect(leader.getSnapshot().status).toBe('open');
    expect(follower.getSnapshot().status).toBe('open');
    leader.close();
    follower.close();
  });

  it('keeps a server pause deadline across reconnect and clears it on resume', () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-01-01T00:00:00.000Z'));
    const session = new DeviceSession(entry);
    const socket = FakeSocket.sockets[0]!;
    socket.open();
    socket.receive({ t: 'ready' });
    socket.receive({ t: 'describe', id: 1, device: info, manifest });
    const paused = {
      ...state,
      server: { ...state.server!, serving: false, resumeIn: 42 },
    };
    socket.receive({ t: 'state', state: paused });
    const until = Date.now() + 42_000;
    expect(session.getSnapshot().serverPauseUntil).toBe(until);

    vi.advanceTimersByTime(1_000);
    socket.receive({ t: 'state', state: paused });
    expect(session.getSnapshot().serverPauseUntil).toBe(until);

    expect(session.sendAction({ op: 'system', action: 'reboot' })).toBe(true);
    expect(session.getSnapshot().status).toBe('lost');
    expect(session.getSnapshot().serverPauseUntil).toBe(until);
    vi.advanceTimersByTime(600);
    const next = FakeSocket.sockets[1]!;
    next.open();
    next.receive({ t: 'ready' });
    next.receive({ t: 'describe', id: 1, device: info, manifest });
    next.receive({
      t: 'state',
      state: { ...paused, server: { ...paused.server!, resumeIn: 41 } },
    });
    expect(session.getSnapshot().serverPauseUntil).toBe(until);

    next.receive({ t: 'state', state });
    expect(session.getSnapshot().serverPauseUntil).toBeNull();
    session.close();
  });

  it('does not reconnect while a known server pause is counting down', () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-01-01T00:00:00.000Z'));
    const session = new DeviceSession(entry);
    const socket = FakeSocket.sockets[0]!;
    socket.open();
    socket.receive({ t: 'ready' });
    socket.receive({ t: 'describe', id: 1, device: info, manifest });
    const paused = {
      ...state,
      server: { ...state.server!, serving: false, resumeIn: 42 },
    };
    socket.receive({ t: 'state', state: paused });
    expect(session.getSnapshot().serverPauseUntil).toBe(Date.now() + 42_000);

    socket.onclose?.({ code: 1001 });
    expect(session.getSnapshot().status).toBe('lost');
    vi.advanceTimersByTime(42_499);
    expect(FakeSocket.sockets).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(FakeSocket.sockets).toHaveLength(2);
    expect(session.getSnapshot().status).toBe('connecting');
    const next = FakeSocket.sockets[1]!;
    next.open();
    next.receive({ t: 'ready' });
    next.receive({ t: 'describe', id: 1, device: info, manifest });
    next.receive({ t: 'state', state });
    expect(session.getSnapshot().status).toBe('open');
    expect(session.getSnapshot().serverPauseUntil).toBeNull();
    session.close();
  });

  it('shares the server pause deadline with follower tabs while paused', () => {
    vi.stubGlobal('BroadcastChannel', FakeChannel);
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-01-01T00:00:00.000Z'));
    const leader = new DeviceSession(entry);
    const follower = new DeviceSession(entry);
    const socket = FakeSocket.sockets[0]!;
    socket.open();
    socket.receive({ t: 'ready' });
    socket.receive({ t: 'describe', id: 1, device: info, manifest });
    socket.receive({
      t: 'state',
      state: { ...state, server: { ...state.server!, serving: false, resumeIn: 42 } },
    });
    const until = Date.now() + 42_000;
    expect(follower.getSnapshot().serverPauseUntil).toBe(until);

    vi.advanceTimersByTime(1_000);
    expect(leader.getSnapshot().serverPauseUntil).toBe(until);
    expect(follower.getSnapshot().serverPauseUntil).toBe(until);
    leader.disconnect();
    expect(follower.getSnapshot().status).toBe('disconnected');
    expect(follower.getSnapshot().serverPauseUntil).toBe(until);
    leader.close();
    follower.close();
  });

  it('elects a new leader on reconnect when the paused leader tab is gone', () => {
    vi.stubGlobal('BroadcastChannel', FakeChannel);
    const leader = new DeviceSession(entry);
    const follower = new DeviceSession(entry);
    const socket = FakeSocket.sockets[0]!;
    socket.open();
    socket.receive({ t: 'ready' });
    socket.receive({ t: 'describe', id: 1, device: info });
    leader.disconnect();
    expect(follower.getSnapshot().status).toBe('disconnected');
    leader.close();

    follower.reconnect();
    expect(follower.isLeader).toBe(true);
    expect(follower.getSnapshot().status).toBe('connecting');
    expect(FakeSocket.sockets).toHaveLength(2);
    const next = FakeSocket.sockets[1]!;
    next.open();
    next.receive({ t: 'ready' });
    next.receive({ t: 'describe', id: 1, device: info });
    expect(follower.getSnapshot().status).toBe('open');
    follower.close();
  });
});

function fakePermissions(initial: 'granted' | 'prompt' | 'denied') {
  let listener: (() => void) | null = null;
  const status = {
    state: initial,
    addEventListener: vi.fn((type: string, callback: () => void) => {
      if (type === 'change') {
        listener = callback;
      }
    }),
    removeEventListener: vi.fn(() => {
      listener = null;
    }),
  };
  return {
    permissions: { query: vi.fn(async () => status as unknown as PermissionStatus) },
    status,
    change(next: 'granted' | 'prompt' | 'denied') {
      status.state = next;
      listener?.();
    },
  };
}

describe('local network permission gating', () => {
  it('waits for a user gesture before connecting from a more public page', async () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    const fake = fakePermissions('prompt');
    vi.stubGlobal('navigator', { permissions: fake.permissions });
    const session = new DeviceSession(entry, 'https://console.example');

    expect(session.getSnapshot().localPermission).toBe('prompt');
    expect(FakeSocket.sockets).toHaveLength(0);
    await vi.waitFor(() => expect(fake.status.addEventListener).toHaveBeenCalled());

    session.authorize();
    expect(session.getSnapshot().localPermission).toBe('requesting');
    expect(FakeSocket.sockets).toHaveLength(1);
    const socket = FakeSocket.sockets[0]!;
    socket.open();
    socket.receive({ t: 'ready' });
    socket.receive({ t: 'describe', id: 1, device: info });
    expect(session.getSnapshot().status).toBe('open');
    session.close();
  });

  it('holds the connection while denied and retries once permission changes to granted', async () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    const fake = fakePermissions('denied');
    vi.stubGlobal('navigator', { permissions: fake.permissions });
    const session = new DeviceSession(entry, 'https://console.example');

    await vi.waitFor(() => expect(session.getSnapshot().localPermission).toBe('denied'));
    expect(FakeSocket.sockets).toHaveLength(0);
    session.authorize();
    expect(FakeSocket.sockets).toHaveLength(0);

    fake.change('granted');
    await vi.waitFor(() => expect(FakeSocket.sockets).toHaveLength(1));
    expect(session.getSnapshot().localPermission).toBe('granted');
    session.close();
  });

  it('connects without a permission gate from loopback or a same-space page', () => {
    vi.stubGlobal('BroadcastChannel', undefined);
    const session = new DeviceSession(entry, 'http://localhost:4201');
    expect(session.getSnapshot().localPermission).toBeNull();
    expect(FakeSocket.sockets).toHaveLength(1);
    session.close();
  });
});
