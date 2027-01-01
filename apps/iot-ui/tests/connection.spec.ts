import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DeviceConnection, probeDevice } from '../src/connection';
import type { FilesEvent } from '../src/fileProtocol';
import { deviceId, info, manifest, state } from './fixtures';

class FakeSocket {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSING = 2;
  static readonly CLOSED = 3;
  static readonly sockets: FakeSocket[] = [];
  readonly sent: string[] = [];
  readyState = FakeSocket.CONNECTING;
  binaryType = '';
  onopen: (() => void) | null = null;
  onmessage: ((event: { data: string | ArrayBuffer }) => void) | null = null;
  onclose: ((event: { code: number }) => void) | null = null;
  onerror: (() => void) | null = null;

  constructor(readonly url: string) {
    FakeSocket.sockets.push(this);
  }

  send(data: string | Uint8Array) {
    this.sent.push(typeof data === 'string' ? data : `binary:${data.length}`);
  }

  open() {
    this.readyState = FakeSocket.OPEN;
    this.onopen?.();
  }

  receive(payload: unknown) {
    this.onmessage?.({ data: typeof payload === 'string' ? payload : JSON.stringify(payload) });
  }

  close() {
    this.readyState = FakeSocket.CLOSED;
  }
}

beforeEach(() => {
  FakeSocket.sockets.length = 0;
  vi.stubGlobal('WebSocket', FakeSocket);
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const sent = (socket: FakeSocket) =>
  socket.sent
    .filter((line) => line.startsWith('{'))
    .map((line) => JSON.parse(line) as Record<string, unknown>);

describe('the device WebSocket connection', () => {
  it('authenticates, describes, remembers field subscriptions and merges diffs', () => {
    const statuses: string[] = [];
    const states: unknown[] = [];
    const devices: unknown[] = [];
    const manifests: unknown[] = [];
    const errors: string[] = [];
    const connection = new DeviceConnection('https://vanling.local/', 'ABCD2345', deviceId, {
      onStatus: (status) => statuses.push(status),
      onState: (next) => states.push(next),
      onDevice: (next) => devices.push(next),
      onManifest: (next) => manifests.push(next),
      onError: (message) => errors.push(message),
    });

    connection.subscribeFields(['link', 'health']);
    connection.connect();
    const socket = FakeSocket.sockets[0]!;
    expect(socket.url).toBe('wss://vanling.local/ws');
    socket.open();
    expect(sent(socket)).toEqual([
      { t: 'hello', key: 'ABCD2345' },
      { t: 'describe', id: 1 },
      { t: 'sub', fields: 'link,health' },
    ]);

    socket.receive({ t: 'ready' });
    socket.receive({ t: 'describe', id: 1, device: info, manifest });
    expect(statuses).toEqual(['connecting', 'open']);
    expect(devices).toEqual([info]);
    expect(manifests).toEqual([manifest]);

    socket.receive({ t: 'diff', d: { level: 9 } });
    expect(states).toHaveLength(0);
    socket.receive({ t: 'state', state });
    socket.receive({ t: 'diff', d: { level: 42 } });
    expect(states).toHaveLength(2);
    expect((states[1] as typeof state).level).toBe(42);
    expect((states[1] as typeof state).motion.tilt).toEqual([10, -20, 30]);

    socket.receive({ t: 'diff', d: { level: 'bad' } });
    expect(states).toHaveLength(2);
    socket.receive({ t: 'err', msg: 'no such field' });
    expect(errors).toEqual(['no such field']);
    connection.close();
  });

  it('accepts a state from firmware that predates the action and traffic counters', () => {
    const states: Array<{
      health: {
        actions?: number;
        rxBytes?: number;
        txBytes?: number;
        wsSessions?: number;
        wsRxBytes?: number;
        wsTxBytes?: number;
        wsRxMessages?: number;
        wsTxMessages?: number;
      };
    }> = [];
    const connection = new DeviceConnection('192.168.1.20', 'ABCD2345', deviceId, {
      onStatus: () => undefined,
      onState: (next) => states.push(next),
      onDevice: () => undefined,
      onManifest: () => undefined,
      onError: () => undefined,
    });
    connection.connect();
    const socket = FakeSocket.sockets[0]!;
    socket.open();
    socket.receive({ t: 'ready' });
    socket.receive({ t: 'describe', id: 1, device: info });
    const {
      actions: _omitted,
      rxBytes: _rx,
      txBytes: _tx,
      wsSessions: _ws,
      wsRxBytes: _wsRx,
      wsTxBytes: _wsTx,
      wsRxMessages: _wsRxMsg,
      wsTxMessages: _wsTxMsg,
      ...oldHealth
    } = state.health;
    socket.receive({ t: 'state', state: { ...state, health: oldHealth } });
    expect(states).toHaveLength(1);
    expect(states[0]!.health.actions).toBe(0);
    expect(states[0]!.health.rxBytes).toBeUndefined();
    expect(states[0]!.health.txBytes).toBeUndefined();
    expect(states[0]!.health.wsSessions).toBeUndefined();
    expect(states[0]!.health.wsRxBytes).toBeUndefined();
    expect(states[0]!.health.wsTxBytes).toBeUndefined();
    expect(states[0]!.health.wsRxMessages).toBeUndefined();
    expect(states[0]!.health.wsTxMessages).toBeUndefined();
    connection.close();
  });

  it('sends actions, media, speaker and binary frames only while open', () => {
    const connection = new DeviceConnection('192.168.1.20', 'ABCD2345', deviceId, {
      onStatus: () => undefined,
      onState: () => undefined,
      onDevice: () => undefined,
      onManifest: () => undefined,
      onError: () => undefined,
    });
    expect(connection.sendAction({ op: 'audio', action: 'start' })).toBe(false);
    expect(connection.requestState()).toBe(false);
    connection.connect();
    const socket = FakeSocket.sockets[0]!;
    expect(socket.url).toBe('ws://192.168.1.20/ws');
    socket.open();
    socket.receive({ t: 'ready' });
    socket.receive({ t: 'describe', id: 1, device: info });
    socket.sent.length = 0;
    expect(connection.subscribeFields(null)).toBe(true);
    expect(connection.sendMedia({ audio: true })).toBe(true);
    expect(connection.sendAction({ op: 'playback', action: 'play', sound: 'tap' })).toBe(true);
    expect(connection.flushSpeaker()).toBe(true);
    expect(connection.requestState()).toBe(true);
    expect(connection.sendBinary(new Uint8Array([1, 2, 3]))).toBe(true);
    expect(socket.sent[0]).toBe(JSON.stringify({ t: 'sub' }));
    expect(sent(socket)[1]).toMatchObject({ t: 'media', audio: true });
    expect(sent(socket).at(-3)).toMatchObject({
      t: 'op',
      op: 'playback',
      action: 'play',
      sound: 'tap',
    });
    expect(sent(socket).at(-1)).toMatchObject({ t: 'state' });
    expect(typeof sent(socket).at(-1)?.id).toBe('number');
    expect(socket.sent.at(-1)).toBe('binary:3');
    connection.close();
  });

  it('correlates files requests, forwards events and rejects pending work on close', async () => {
    const events: FilesEvent[] = [];
    const connection = new DeviceConnection('192.168.1.20', 'ABCD2345', deviceId, {
      onStatus: () => undefined,
      onState: () => undefined,
      onDevice: () => undefined,
      onManifest: () => undefined,
      onError: () => undefined,
      onFiles: (event) => events.push(event),
    });
    await expect(connection.requestFiles({ action: 'list', path: '' })).rejects.toThrow(
      'not connected',
    );
    connection.connect();
    const socket = FakeSocket.sockets[0]!;
    socket.open();
    socket.receive({ t: 'ready' });
    socket.receive({ t: 'describe', id: 1, device: info, manifest });

    const listed = connection.requestFiles({ action: 'list', path: '' });
    const listRequest = sent(socket).at(-1)!;
    expect(listRequest).toMatchObject({ t: 'op', op: 'files', action: 'list', path: '' });
    socket.receive({
      t: 'ack',
      id: listRequest.id,
      files: { action: 'list', path: '', entries: [], total: 0 },
    });
    await expect(listed).resolves.toEqual({
      action: 'list',
      path: '',
      entries: [],
      total: 0,
    });

    const failed = connection.requestFiles({ action: 'stat', path: 'missing' });
    const statRequest = sent(socket).at(-1)!;
    socket.receive({ t: 'err', id: statRequest.id, msg: 'no such file' });
    await expect(failed).rejects.toThrow('no such file');

    socket.receive({ t: 'files', transfer: 4, event: 'progress', offset: 2048, total: 4096 });
    socket.receive({ t: 'files', transfer: 4, event: 'complete', path: 'a.txt', size: 4096 });
    socket.receive({ t: 'files', transfer: 4, event: 'mystery' });
    expect(events).toEqual([
      { event: 'progress', transfer: 4, offset: 2048, total: 4096 },
      { event: 'complete', transfer: 4, path: 'a.txt', size: 4096 },
    ]);

    const closing = connection.requestFiles({ action: 'list', path: '' });
    const rejection = expect(closing).rejects.toThrow('connection closed');
    connection.close();
    await rejection;
  });

  it('reconnects after a drop and stops on a refused key', () => {
    const statuses: string[] = [];
    const connection = new DeviceConnection('192.168.1.20', 'ABCD2345', deviceId, {
      onStatus: (status) => statuses.push(status),
      onState: () => undefined,
      onDevice: () => undefined,
      onManifest: () => undefined,
      onError: () => undefined,
    });
    connection.connect();
    const first = FakeSocket.sockets[0]!;
    first.open();
    first.receive({ t: 'ready' });
    first.receive({ t: 'describe', id: 1, device: info });
    first.onclose?.({ code: 1006 });
    expect(statuses).toEqual(['connecting', 'open', 'lost']);
    vi.advanceTimersByTime(400);
    expect(FakeSocket.sockets).toHaveLength(2);
    const second = FakeSocket.sockets[1]!;
    second.onclose?.({ code: 1008 });
    expect(statuses.at(-1)).toBe('refused');
    vi.advanceTimersByTime(2_000);
    expect(FakeSocket.sockets).toHaveLength(2);
    connection.close();
  });

  it('retries a reboot with backoff until the device answers again', () => {
    const statuses: string[] = [];
    const connection = new DeviceConnection('http://192.168.1.20', 'ABCD2345', deviceId, {
      onStatus: (status) => statuses.push(status),
      onState: () => undefined,
      onDevice: () => undefined,
      onManifest: () => undefined,
      onError: () => undefined,
    });
    connection.connect();
    const first = FakeSocket.sockets[0]!;
    first.open();
    first.receive({ t: 'ready' });
    first.receive({ t: 'describe', id: 1, device: info });
    // The reboot drops the socket before the device is back; the second attempt fails too.
    first.onclose?.({ code: 1006 });
    vi.advanceTimersByTime(400);
    expect(FakeSocket.sockets).toHaveLength(2);
    const second = FakeSocket.sockets[1]!;
    second.onclose?.({ code: 1006 });
    vi.advanceTimersByTime(799);
    expect(FakeSocket.sockets).toHaveLength(2);
    vi.advanceTimersByTime(1);
    expect(FakeSocket.sockets).toHaveLength(3);
    const third = FakeSocket.sockets[2]!;
    third.open();
    third.receive({ t: 'ready' });
    third.receive({ t: 'describe', id: 1, device: info, manifest });
    expect(statuses).toEqual(['connecting', 'open', 'lost', 'connecting', 'lost', 'connecting', 'open']);
    connection.close();
  });

  it('reports a reboot as lost immediately and redials after the grace delay', () => {
    const statuses: string[] = [];
    const connection = new DeviceConnection('http://192.168.1.20', 'ABCD2345', deviceId, {
      onStatus: (status) => statuses.push(status),
      onState: () => undefined,
      onDevice: () => undefined,
      onManifest: () => undefined,
      onError: () => undefined,
    });
    connection.subscribeFields(['link']);
    connection.connect();
    const first = FakeSocket.sockets[0]!;
    first.open();
    first.receive({ t: 'ready' });
    first.receive({ t: 'describe', id: 1, device: info });
    expect(statuses).toEqual(['connecting', 'open']);

    expect(connection.sendAction({ op: 'system', action: 'reboot' })).toBe(true);
    expect(sent(first).at(-1)).toMatchObject({ t: 'op', op: 'system', action: 'reboot' });
    expect(statuses.at(-1)).toBe('lost');
    expect(first.readyState).toBe(FakeSocket.CLOSED);
    expect(FakeSocket.sockets).toHaveLength(1);

    vi.advanceTimersByTime(599);
    expect(FakeSocket.sockets).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(FakeSocket.sockets).toHaveLength(2);
    expect(statuses.at(-1)).toBe('connecting');
    const second = FakeSocket.sockets[1]!;
    second.open();
    expect(sent(second).find((line) => line.t === 'sub')).toEqual({ t: 'sub', fields: 'link' });
    second.receive({ t: 'ready' });
    second.receive({ t: 'describe', id: 1, device: info });
    expect(statuses.at(-1)).toBe('open');
    connection.close();
  });

  it('waits out a known server pause before reconnecting once', () => {
    vi.setSystemTime(new Date('2026-01-01T00:00:00.000Z'));
    const statuses: string[] = [];
    const connection = new DeviceConnection('http://192.168.1.20', 'ABCD2345', deviceId, {
      onStatus: (status) => statuses.push(status),
      onState: () => undefined,
      onDevice: () => undefined,
      onManifest: () => undefined,
      onError: () => undefined,
    });
    connection.connect();
    const first = FakeSocket.sockets[0]!;
    first.open();
    first.receive({ t: 'ready' });
    first.receive({ t: 'describe', id: 1, device: info });
    expect(statuses).toEqual(['connecting', 'open']);

    const until = Date.now() + 42_000;
    connection.setServerPauseUntil(until);
    first.onclose?.({ code: 1001 });
    expect(statuses).toEqual(['connecting', 'open', 'lost']);
    vi.advanceTimersByTime(42_499);
    expect(FakeSocket.sockets).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(FakeSocket.sockets).toHaveLength(2);
    expect(statuses.at(-1)).toBe('connecting');
    const second = FakeSocket.sockets[1]!;
    second.open();
    second.receive({ t: 'ready' });
    second.receive({ t: 'describe', id: 1, device: info });
    expect(statuses.at(-1)).toBe('open');
    connection.close();
  });

  it('defers the first connect until a known server pause deadline', () => {
    vi.setSystemTime(new Date('2026-01-01T00:00:00.000Z'));
    const statuses: string[] = [];
    const connection = new DeviceConnection('http://192.168.1.20', 'ABCD2345', deviceId, {
      onStatus: (status) => statuses.push(status),
      onState: () => undefined,
      onDevice: () => undefined,
      onManifest: () => undefined,
      onError: () => undefined,
    });
    connection.setServerPauseUntil(Date.now() + 10_000);
    connection.connect();
    expect(statuses).toEqual(['lost']);
    expect(FakeSocket.sockets).toHaveLength(0);
    vi.advanceTimersByTime(10_499);
    expect(FakeSocket.sockets).toHaveLength(0);
    vi.advanceTimersByTime(1);
    expect(FakeSocket.sockets).toHaveLength(1);
    expect(statuses.at(-1)).toBe('connecting');
    connection.close();
  });

  it('suspends the video lane while waiting out a known server pause', () => {
    vi.setSystemTime(new Date('2026-01-01T00:00:00.000Z'));
    const connection = new DeviceConnection('https://vanling.local', 'ABCD2345', deviceId, {
      onStatus: () => undefined,
      onState: () => undefined,
      onDevice: () => undefined,
      onManifest: () => undefined,
      onError: () => undefined,
    });
    connection.connect();
    const control = FakeSocket.sockets[0]!;
    control.open();
    control.receive({ t: 'ready' });
    control.receive({ t: 'describe', id: 1, device: info });
    connection.openVideo({
      video: true,
      remote: false,
      videoTier: 'low',
      remoteTier: 'medium',
    });
    const video = FakeSocket.sockets[1]!;
    video.open();

    connection.setServerPauseUntil(Date.now() + 10_000);
    control.onclose?.({ code: 1001 });
    expect(video.readyState).toBe(FakeSocket.CLOSED);
    vi.advanceTimersByTime(10_500);
    expect(FakeSocket.sockets).toHaveLength(3);
    const next = FakeSocket.sockets[2]!;
    next.open();
    next.receive({ t: 'ready' });
    next.receive({ t: 'describe', id: 1, device: info });
    expect(FakeSocket.sockets).toHaveLength(4);
    expect(FakeSocket.sockets[3]!.url).toBe('wss://vanling.local/ws/video');
    connection.close();
  });

  it('opens the video lane with its own ask and streams binary frames', () => {
    const connection = new DeviceConnection('https://vanling.local', 'ABCD2345', deviceId, {
      onStatus: () => undefined,
      onState: () => undefined,
      onDevice: () => undefined,
      onManifest: () => undefined,
      onError: () => undefined,
    });
    connection.connect();
    const control = FakeSocket.sockets[0]!;
    control.open();
    control.receive({ t: 'ready' });
    control.receive({ t: 'describe', id: 1, device: info });
    const frames: ArrayBuffer[] = [];
    connection.onVideoBinary((payload) => frames.push(payload));
    connection.openVideo({
      video: true,
      remote: false,
      videoTier: 'low',
      remoteTier: 'medium',
    });
    const video = FakeSocket.sockets[1]!;
    expect(video.url).toBe('wss://vanling.local/ws/video');
    video.open();
    expect(sent(video)).toEqual([
      { t: 'hello', key: 'ABCD2345' },
      {
        t: 'media',
        video: true,
        remote: false,
        videoTier: 'low',
        remoteTier: 'medium',
      },
    ]);
    const frame = new Uint8Array([7, 8]).buffer;
    video.onmessage?.({ data: frame });
    expect(frames).toEqual([frame]);
    connection.openVideo({
      video: true,
      remote: true,
      videoTier: 'high',
      remoteTier: 'unlimited',
      cameraWidth: 160,
      cameraHeight: 120,
      cameraQuality: 60,
      cameraFormat: 'gray',
    });
    expect(sent(video).at(-1)).toEqual({
      t: 'media',
      video: true,
      remote: true,
      videoTier: 'high',
      remoteTier: 'unlimited',
      cameraWidth: 160,
      cameraHeight: 120,
      cameraQuality: 60,
      cameraFormat: 'gray',
    });
    expect(connection.sendVideo(new Uint8Array([1]))).toBe(true);
    connection.close();
  });
});

describe('device probing', () => {
  it('reads the MAC over hello and describe and returns its derived id', async () => {
    const pending = probeDevice('192.168.1.20', 'ABCD2345');
    const socket = FakeSocket.sockets[0]!;
    expect(socket.url).toBe('ws://192.168.1.20/ws');
    socket.open();
    expect(sent(socket)).toEqual([{ t: 'hello', key: 'ABCD2345' }]);
    socket.receive({ t: 'ready' });
    expect(sent(socket)).toEqual([
      { t: 'hello', key: 'ABCD2345' },
      { t: 'describe', id: 1 },
    ]);
    socket.receive({ t: 'describe', id: 1, device: { ...info, mac: 'aa-bb-cc-dd-ee-ff' } });
    await expect(pending).resolves.toMatchObject({
      ok: true,
      probe: { mac: 'AA:BB:CC:DD:EE:FF', id: deviceId, info: { mac: 'AA:BB:CC:DD:EE:FF' } },
    });
  });

  it('rejects a key the device refuses', async () => {
    const refused = probeDevice('192.168.1.20', 'WXYZ2345');
    FakeSocket.sockets[0]!.open();
    FakeSocket.sockets[0]!.receive({ t: 'err', msg: 'bad key' });
    await expect(refused).resolves.toEqual({ ok: false, reason: 'refused' });

    const closed = probeDevice('192.168.1.20', 'QRST2345');
    FakeSocket.sockets[1]!.open();
    FakeSocket.sockets[1]!.onclose?.({ code: 1008 });
    await expect(closed).resolves.toEqual({ ok: false, reason: 'refused' });
  });

  it('reports unreachable endpoints without waiting forever', async () => {
    const unreachable = probeDevice('192.168.1.20', 'ABCD2345');
    FakeSocket.sockets[0]!.onerror?.();
    await expect(unreachable).resolves.toEqual({ ok: false, reason: 'unreachable' });

    const timedOut = probeDevice('192.168.1.20', 'ABCD2345');
    vi.advanceTimersByTime(4_000);
    await expect(timedOut).resolves.toEqual({ ok: false, reason: 'unreachable' });
  });

  it('rejects malformed or mismatched MACs', async () => {
    const malformed = probeDevice('192.168.1.20', 'ABCD2345');
    FakeSocket.sockets[0]!.open();
    FakeSocket.sockets[0]!.receive({ t: 'ready' });
    FakeSocket.sockets[0]!.receive({ t: 'describe', id: 1, device: { ...info, mac: '00:00:00:00:00:00' } });
    await expect(malformed).resolves.toEqual({ ok: false, reason: 'identity' });

    const mismatch = probeDevice('192.168.1.20', 'ABCD2345', deviceId);
    FakeSocket.sockets[1]!.open();
    FakeSocket.sockets[1]!.receive({ t: 'ready' });
    FakeSocket.sockets[1]!.receive({ t: 'describe', id: 1, device: { ...info, mac: '11:22:33:44:55:66' } });
    await expect(mismatch).resolves.toEqual({ ok: false, reason: 'identity' });
  });
});

describe('connection identity verification', () => {
  it('buffers state and rejects actions until describe proves the saved MAC hash', () => {
    const errors: string[] = [];
    const events: string[] = [];
    const live = new DeviceConnection(['http://192.168.1.20'], 'ABCD2345', deviceId, {
      onStatus: () => undefined,
      onState: (next) => events.push(`state:${next.level}`),
      onDevice: () => undefined,
      onManifest: () => undefined,
      onError: (message) => errors.push(message),
    });
    live.connect();
    const socket = FakeSocket.sockets.at(-1)!;
    socket.open();
    socket.receive({ t: 'ready' });
    socket.receive({ t: 'state', state: { ...state, level: 9 } });
    expect(events).toEqual([]);
    expect(live.sendAction({ op: 'audio', action: 'start' })).toBe(false);
    socket.receive({ t: 'describe', id: 1, device: info });
    expect(events).toEqual(['state:9']);
    expect(live.sendAction({ op: 'audio', action: 'start' })).toBe(true);

    socket.receive({ t: 'state', state: { ...state, level: 10 } });
    expect(events).toEqual(['state:9', 'state:10']);
    live.close();
  });

  it('skips an endpoint whose MAC does not match and retries the next address', () => {
    const errors: string[] = [];
    const statuses: string[] = [];
    const live = new DeviceConnection(
      ['http://192.168.1.20', 'http://192.168.1.21'],
      'ABCD2345',
      deviceId,
      {
        onStatus: (status) => statuses.push(status),
        onState: () => undefined,
        onDevice: () => undefined,
        onManifest: () => undefined,
        onError: (message) => errors.push(message),
      },
    );
    live.connect();
    const first = FakeSocket.sockets.at(-1)!;
    expect(first.url).toBe('ws://192.168.1.20/ws');
    first.open();
    first.receive({ t: 'ready' });
    first.receive({ t: 'describe', id: 1, device: { ...info, mac: '11:22:33:44:55:66' } });
    expect(errors).toEqual(['the device identity does not match the saved ID']);
    expect(statuses.at(-1)).toBe('lost');
    expect(live.sendAction({ op: 'audio', action: 'start' })).toBe(false);
    vi.advanceTimersByTime(400);
    const second = FakeSocket.sockets.at(-1)!;
    expect(second.url).toBe('ws://192.168.1.21/ws');
    second.open();
    second.receive({ t: 'ready' });
    second.receive({ t: 'describe', id: 1, device: info });
    expect(statuses.at(-1)).toBe('open');
    live.close();
  });
});
