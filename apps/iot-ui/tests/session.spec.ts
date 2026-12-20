import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DeviceSession } from '../src/session';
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
  vi.unstubAllGlobals();
});

const entry = { address: 'http://192.168.1.20', key: 'ABCD2345', addedAt: 1 };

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
    follower.close();
    expect(sent(socket).filter((line) => line.t === 'sub').at(-1)).toEqual({
      t: 'sub',
      fields: 'health,dropped',
    });
    expect(leader.isLeader).toBe(true);
    expect(followerState.status).toBe('open');
    leader.close();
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
