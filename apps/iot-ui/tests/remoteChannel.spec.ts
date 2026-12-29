import { StrictMode, createElement } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook, waitFor } from '@testing-library/react';
import { useRemoteChannel, type RealtimeFrame } from '../src/remoteChannel';
import {
  CAP_JPEG,
  CAP_MIRROR_CONFIG,
  CAP_RAW565,
  CAP_SCENE,
  FrameKind,
  encodeCapabilityPayload,
  encodeConfig,
  encodeError,
  encodeFrame,
  encodeReady,
  generationsOf,
  parseAck,
  parsePointer,
  type Generations,
} from '../src/remoteProtocol';
import { makeEntry } from './fixtures';

const generations: Generations = generationsOf(1, 2, 3, 4, 5);

class FakeSocket {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSING = 2;
  static readonly CLOSED = 3;
  static readonly sockets: FakeSocket[] = [];
  readonly url: string;
  readonly text: string[] = [];
  readonly binary: Uint8Array[] = [];
  binaryType = '';
  readyState = FakeSocket.CONNECTING;
  onopen: (() => void) | null = null;
  onmessage: ((event: { data: unknown }) => void) | null = null;
  onclose: ((event: { code: number }) => void) | null = null;
  onerror: (() => void) | null = null;

  constructor(url: string) {
    this.url = url;
    FakeSocket.sockets.push(this);
  }

  send(data: string | Uint8Array) {
    if (typeof data === 'string') {
      this.text.push(data);
    } else {
      this.binary.push(data);
    }
  }

  open() {
    this.readyState = FakeSocket.OPEN;
    this.onopen?.();
  }

  textMessage(text: string) {
    this.onmessage?.({ data: text });
  }

  binaryMessage(bytes: Uint8Array) {
    const copy = new Uint8Array(bytes);
    this.onmessage?.({ data: copy.buffer });
  }

  fail() {
    this.readyState = FakeSocket.CLOSED;
    this.onclose?.({ code: 1006 });
  }

  close() {
    this.readyState = FakeSocket.CLOSED;
    this.onclose?.({ code: 1000 });
  }
}

const entry = makeEntry({ addresses: ['http://192.168.1.20'] });

beforeEach(() => {
  FakeSocket.sockets.length = 0;
  vi.stubGlobal('WebSocket', FakeSocket);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

async function mount(
  onFrame?: (frame: RealtimeFrame) => void | Promise<void>,
  caps = CAP_SCENE | CAP_JPEG,
) {
  const frames: RealtimeFrame[] = [];
  const ready: unknown[] = [];
  const hook = renderHook(() =>
    useRemoteChannel({
      form: 'scene',
      entry,
      screenId: 1,
      capabilities: caps,
      onFrame: (frame) => {
        frames.push(frame);
        return onFrame?.(frame);
      },
      onReady: (message) => ready.push(message),
    }),
  );
  await waitFor(() => expect(FakeSocket.sockets).toHaveLength(1));
  const socket = FakeSocket.sockets[0]!;
  expect(hook.result.current.status).toBe('connecting');
  act(() => socket.open());
  expect(socket.url).toBe('ws://192.168.1.20/ws/scene');
  expect(JSON.parse(socket.text[0]!)).toEqual({
    t: 'hello',
    version: 2,
    screen_id: 1,
    key: entry.key,
    caps,
  });
  act(() =>
    socket.textMessage(
      encodeReady({ screen_id: 1, generations, capabilities: CAP_SCENE, session: 7, buttons: [] }),
    ),
  );
  await waitFor(() => expect(hook.result.current.status).toBe('live'));
  return { hook, socket, frames, ready };
}

describe('the remote WebSocket channel hook', () => {
  it('opens one WebSocket with key hello, handles frames with ACKs and exposes controls', async () => {
    const fetchMock = vi.fn();
    vi.stubGlobal('fetch', fetchMock);
    const { hook, socket, frames, ready } = await mount();

    expect(fetchMock).not.toHaveBeenCalled();
    expect(ready).toHaveLength(1);
    expect(hook.result.current).toMatchObject({
      generations,
      caps: CAP_SCENE,
      session: 7,
      error: null,
    });

    const patch = encodeFrame({
      
        version: 2,
        kind: FrameKind.Patch,
        screen_id: 1,
        flags: 0,
        seq: 11,
        generations,
      }, new Uint8Array([1, 2, 3]),
    );
    act(() => socket.binaryMessage(patch));
    await waitFor(() => expect(frames).toHaveLength(1));
    expect(frames[0]).toMatchObject({ type: 'patch', seq: 11 });
    expect(parseAck(socket.text.at(-1)!)).toMatchObject({ seq: 11 });

    const capability = encodeFrame({
        version: 2,
        kind: FrameKind.Capability,
        screen_id: 1,
        flags: 0,
        seq: 0,
        generations,
      }, encodeCapabilityPayload(CAP_SCENE | CAP_JPEG),
    );
    act(() => socket.binaryMessage(capability));
    await waitFor(() => expect(frames.some((frame) => frame.type === 'capability')).toBe(true));
    expect(hook.result.current.caps).toBe(CAP_SCENE | CAP_JPEG);
    expect(parseAck(socket.text.at(-1)!)).toMatchObject({ seq: 11 });

    act(() => socket.textMessage(JSON.stringify({ t: 'caps', caps: CAP_SCENE })));
    await waitFor(() => expect(hook.result.current.caps).toBe(CAP_SCENE));

    const sentBefore = socket.text.length;
    act(() => {
      expect(hook.result.current.sendPointer(12.6, 7.2, 'down', 3)).toBe(true);
      expect(hook.result.current.sendPointer(13, 8, 'up', 3)).toBe(true);
      expect(hook.result.current.sendCaps(CAP_JPEG)).toBe(true);
    });
    const sent = socket.text.slice(sentBefore);
    expect(parsePointer(sent[0]!)).toMatchObject({
      id: 3,
      seq: 1,
      x: 13,
      y: 7,
      phase: 'down',
      generations,
    });
    expect(parsePointer(sent[1]!)).toMatchObject({ id: 3, seq: 2, phase: 'up' });
    expect(JSON.parse(sent[2]!)).toEqual({ t: 'caps', caps: CAP_JPEG });

    const moved = generationsOf(1, 2, 3, 5, 6);
    act(() => socket.textMessage(encodeError('stale', moved)));
    await waitFor(() => expect(hook.result.current.generations).toEqual(moved));
    expect(hook.result.current.error).toBeNull();
    expect(hook.result.current.status).toBe('live');
    const resentBefore = socket.text.length;
    act(() => expect(hook.result.current.sendPointer(1, 2, 'up', 3)).toBe(true));
    expect(parsePointer(socket.text.slice(resentBefore)[0]!)).toMatchObject({
      seq: 3,
      phase: 'up',
      generations: moved,
    });

    act(() => hook.result.current.detach());
    expect(JSON.parse(socket.text.at(-1)!)).toEqual({ t: 'detach' });
    expect(hook.result.current.status).toBe('detached');
    hook.unmount();
  });

  it('treats stale input after a page switch as a silent generation resync', async () => {
    const { hook, socket } = await mount();
    const moved = generationsOf(1, 2, 3, 6, 7);
    act(() => socket.textMessage(encodeError('stale', moved)));
    await waitFor(() => expect(hook.result.current.generations).toEqual(moved));
    expect(hook.result.current.error).toBeNull();
    expect(hook.result.current.status).toBe('live');
    act(() => socket.fail());
    await waitFor(() => expect(hook.result.current.status).toBe('closed'));
    expect(hook.result.current.error).toBeNull();
    hook.unmount();
  });

  it('reports invalid server frames and auth failures as errors', async () => {
    const { hook, socket, frames } = await mount();
    act(() => socket.binaryMessage(new Uint8Array([1, 2, 3])));
    await waitFor(() => expect(hook.result.current.error).toBe('bad-frame'));
    const badCapability = encodeFrame({
        version: 2,
        kind: FrameKind.Capability,
        screen_id: 1,
        flags: 0,
        seq: 0,
        generations,
      }, new Uint8Array([1, 2]),
    );
    act(() => socket.binaryMessage(badCapability));
    await waitFor(() => expect(frames).toHaveLength(0));
    act(() => socket.textMessage('not json'));
    await waitFor(() => expect(hook.result.current.error).toBe('bad-message'));
    act(() => socket.textMessage(encodeError('unsupported', generations)));
    await waitFor(() => expect(hook.result.current.error).toBe('unsupported'));
    act(() => socket.textMessage(encodeError('version', generations)));
    await waitFor(() => expect(hook.result.current.error).toBe('version'));
    expect(hook.result.current.status).toBe('error');
    act(() => socket.textMessage(encodeError('capability', generations)));
    await waitFor(() => expect(hook.result.current.error).toBe('capability'));
    expect(hook.result.current.status).toBe('error');
    act(() => socket.fail());
    await waitFor(() => expect(hook.result.current.status).toBe('error'));
    hook.unmount();

    FakeSocket.sockets.length = 0;
    const failure = renderHook(() =>
      useRemoteChannel({
        form: 'mirror',
        entry,
        capabilities: CAP_JPEG,
      }),
    );
    await waitFor(() => expect(FakeSocket.sockets).toHaveLength(1));
    const deniedSocket = FakeSocket.sockets[0]!;
    act(() => deniedSocket.open());
    expect(JSON.parse(deniedSocket.text[0]!)).toEqual({
      t: 'hello',
      version: 2,
      screen_id: 0,
      key: entry.key,
      caps: CAP_JPEG,
    });
    act(() => deniedSocket.textMessage(encodeError('unauthorized', generationsOf(0))));
    await waitFor(() => expect(failure.result.current.error).toBe('unauthorized'));
    act(() => {
      deniedSocket.onerror?.();
      deniedSocket.fail();
    });
    await waitFor(() => expect(failure.result.current.status).toBe('error'));
    expect(failure.result.current.error).toBe('unauthorized');
    await new Promise((resolve) => setTimeout(resolve, 300));
    expect(FakeSocket.sockets).toHaveLength(1);
    failure.unmount();
  });

  it('defers the first socket so StrictMode setup-cleanup-setup opens one connection', async () => {
    const hook = renderHook(
      () =>
        useRemoteChannel({
          form: 'scene',
          entry,
          screenId: 1,
          capabilities: CAP_SCENE,
        }),
      {
        wrapper: ({ children }) => createElement(StrictMode, null, children),
      },
    );
    await waitFor(() => expect(FakeSocket.sockets).toHaveLength(1));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(FakeSocket.sockets).toHaveLength(1);
    expect(hook.result.current.status).toBe('connecting');
    hook.unmount();
  });

  it('retries a transient initial failure with backoff and reaches live', async () => {
    const hook = renderHook(() =>
      useRemoteChannel({
        form: 'scene',
        entry,
        screenId: 1,
        capabilities: CAP_SCENE,
      }),
    );
    await waitFor(() => expect(FakeSocket.sockets).toHaveLength(1));
    const first = FakeSocket.sockets[0]!;
    act(() => {
      first.onerror?.();
      first.fail();
    });
    expect(hook.result.current.error).toBe('connection-error');
    await waitFor(() => expect(FakeSocket.sockets).toHaveLength(2), { timeout: 1500 });
    const second = FakeSocket.sockets[1]!;
    act(() => second.open());
    expect(JSON.parse(second.text[0]!)).toMatchObject({ t: 'hello', key: entry.key });
    act(() =>
      second.textMessage(
        encodeReady({ screen_id: 1, generations, capabilities: CAP_SCENE, session: 8, buttons: [] }),
      ),
    );
    await waitFor(() => expect(hook.result.current.status).toBe('live'));
    expect(hook.result.current.error).toBeNull();
    hook.unmount();
  });

  it('gives up after bounded initial retries', async () => {
    const hook = renderHook(() =>
      useRemoteChannel({
        form: 'scene',
        entry,
        screenId: 1,
        capabilities: CAP_SCENE,
      }),
    );
    await waitFor(() => expect(FakeSocket.sockets).toHaveLength(1));
    for (let count = 1; count <= 3; count += 1) {
      const socket = FakeSocket.sockets[count - 1]!;
      act(() => socket.fail());
      if (count < 3) {
        await waitFor(() => expect(FakeSocket.sockets).toHaveLength(count + 1), {
          timeout: 1500,
        });
      }
    }
    await waitFor(() => expect(hook.result.current.status).toBe('error'));
    expect(hook.result.current.error).toBe('connection-error');
    await new Promise((resolve) => setTimeout(resolve, 500));
    expect(FakeSocket.sockets).toHaveLength(3);
    hook.unmount();
  });

  it('reconnects with a fresh authenticated socket and closes the old one', async () => {
    const fetchMock = vi.fn();
    vi.stubGlobal('fetch', fetchMock);
    const { hook, socket } = await mount();
    act(() => hook.result.current.reconnect());
    await waitFor(() => expect(FakeSocket.sockets).toHaveLength(2));
    expect(fetchMock).not.toHaveBeenCalled();
    expect(socket.readyState).toBe(FakeSocket.CLOSED);
    const next = FakeSocket.sockets[1]!;
    expect(next).not.toBe(socket);
    expect(next.url).toBe('ws://192.168.1.20/ws/scene');
    expect(hook.result.current.status).toBe('connecting');
    expect(hook.result.current.generations).toBeNull();
    hook.unmount();
    await waitFor(() => expect(next.readyState).toBe(FakeSocket.CLOSED));
  });

  it('closes on unmount and handles detach messages', async () => {
    const { hook, socket } = await mount();
    expect(hook.result.current.generations).toEqual(generations);
    act(() =>
      socket.textMessage(JSON.stringify({ t: 'detach', screen_id: 1, topology_gen: 2, reason: 'removed' })),
    );
    await waitFor(() => expect(hook.result.current.status).toBe('detached'));
    expect(hook.result.current.error).toBe('removed');
    expect(socket.readyState).toBe(FakeSocket.CLOSED);
    hook.unmount();
  });

  it('reports pointer/send refusal before ready and survives renderer failures', async () => {
    const onFrame = vi.fn(async () => {
      throw new Error('render failed');
    });
    const frames: RealtimeFrame[] = [];
    const hook = renderHook(() => useRemoteChannel({
      form: 'scene',
      entry,
      screenId: 1,
      capabilities: CAP_SCENE,
      onFrame,
    }));
    await waitFor(() => expect(FakeSocket.sockets).toHaveLength(1));
    expect(hook.result.current.sendPointer(1, 2, 'down')).toBe(false);
    expect(hook.result.current.sendCaps(CAP_SCENE)).toBe(false);
    const socket = FakeSocket.sockets[0]!;
    act(() => socket.open());
    expect(socket.text[0]).toContain('"t":"hello"');
    act(() =>
      socket.textMessage(
        encodeReady({ screen_id: 1, generations, capabilities: CAP_SCENE, session: 1, buttons: [] }),
      ),
    );
    await waitFor(() => expect(hook.result.current.status).toBe('live'));
    const baseline = encodeFrame({
        version: 2,
        kind: FrameKind.Baseline,
        screen_id: 1,
        flags: 0,
        seq: 4,
        generations,
      }, new Uint8Array([9]),
    );
    act(() => socket.binaryMessage(baseline));
    await waitFor(() => expect(onFrame).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(parseAck(socket.text.at(-1)!)).toMatchObject({ seq: 4 }));
    expect(frames).toHaveLength(0);
    hook.unmount();
  });

  it('negotiates mirror config in hello, tracks ready/config replies and applies stored config on reconnect', async () => {
    const mirrorCaps = CAP_RAW565 | CAP_JPEG | CAP_MIRROR_CONFIG;
    const hook = renderHook(
      ({ config }: { config: { quality: number; max_fps: number } }) =>
        useRemoteChannel({
          form: 'mirror',
          entry,
          screenId: 1,
          capabilities: mirrorCaps,
          mirrorConfig: config,
        }),
      { initialProps: { config: { quality: 80, max_fps: 12 } } },
    );
    await waitFor(() => expect(FakeSocket.sockets).toHaveLength(1));
    const socket = FakeSocket.sockets[0]!;
    act(() => socket.open());
    expect(JSON.parse(socket.text[0]!)).toEqual({
      t: 'hello',
      version: 2,
      screen_id: 1,
      key: entry.key,
      caps: mirrorCaps,
      mirror_quality: 80,
      mirror_fps: 12,
    });
    act(() =>
      socket.textMessage(
        encodeReady({
          screen_id: 1,
          generations,
          capabilities: mirrorCaps,
          session: 9,
          buttons: [],
          mirror: { quality: 75, max_fps: 10 },
        }),
      ),
    );
    await waitFor(() => expect(hook.result.current.status).toBe('live'));
    expect(hook.result.current.mirrorConfig).toEqual({ quality: 75, max_fps: 10 });

    act(() => socket.textMessage(encodeConfig({ quality: 60, max_fps: 8 })));
    await waitFor(() =>
      expect(hook.result.current.mirrorConfig).toEqual({ quality: 60, max_fps: 8 }),
    );

    hook.rerender({ config: { quality: 70, max_fps: 5 } });
    act(() => hook.result.current.reconnect());
    await waitFor(() => expect(FakeSocket.sockets).toHaveLength(2));
    const next = FakeSocket.sockets[1]!;
    act(() => next.open());
    expect(JSON.parse(next.text[0]!)).toMatchObject({
      t: 'hello',
      mirror_quality: 70,
      mirror_fps: 5,
    });
    expect(hook.result.current.mirrorConfig).toBeNull();
    hook.unmount();
  });

  it('exposes reported physical buttons and sends down/up on the shared input sequence', async () => {
    const hook = renderHook(() =>
      useRemoteChannel({
        form: 'mirror',
        entry,
        screenId: 1,
        capabilities: CAP_RAW565,
      }),
    );
    await waitFor(() => expect(FakeSocket.sockets).toHaveLength(1));
    expect(hook.result.current.buttons).toEqual([]);
    expect(hook.result.current.sendButton(0, 'down')).toBe(false);
    const socket = FakeSocket.sockets[0]!;
    act(() => socket.open());
    act(() =>
      socket.textMessage(
        encodeReady({
          screen_id: 1,
          generations,
          capabilities: CAP_RAW565,
          session: 3,
          buttons: [
            { id: 0, label: 'Boot' },
            { id: 2, label: 'Key B' },
          ],
        }),
      ),
    );
    await waitFor(() => expect(hook.result.current.status).toBe('live'));
    expect(hook.result.current.buttons).toEqual([
      { id: 0, label: 'Boot' },
      { id: 2, label: 'Key B' },
    ]);
    expect(hook.result.current.sendPointer(10, 20, 'down', 1)).toBe(true);
    expect(hook.result.current.sendButton(0, 'down')).toBe(true);
    expect(hook.result.current.sendButton(0, 'up')).toBe(true);
    const sent = socket.text.slice(-3).map((message) => JSON.parse(message));
    expect(sent.map((message) => [message.t, message.seq])).toEqual([
      ['pointer', 1],
      ['button', 2],
      ['button', 3],
    ]);
    expect(sent[1]).toMatchObject({ t: 'button', id: 0, phase: 'down', screen_id: 1 });
    expect(sent[2]).toMatchObject({ t: 'button', id: 0, phase: 'up', screen_id: 1 });
    hook.unmount();
  });

});
