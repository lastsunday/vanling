import { afterEach, describe, expect, it, vi } from 'vitest';
import { DeviceStream, fetchScan, fetchState, hello, Unauthorized, Unavailable } from '../src/api';

const respond = (body: unknown, status = 200, headers: Record<string, string> = {}) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json', ...headers },
  });

afterEach(() => {
  vi.unstubAllGlobals();
  localStorage.clear();
});

describe('the device api', () => {
  it('turns 401 into Unauthorized', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => respond({}, 401)));

    await expect(fetchState()).rejects.toBeInstanceOf(Unauthorized);
  });

  it('turns 503 into Unavailable', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => respond({}, 503)));

    await expect(fetchState()).rejects.toBeInstanceOf(Unavailable);
  });

  it('sends the stored key and reads the scan generation', async () => {
    localStorage.setItem('vanling.device-key', 'ABCD2345');
    const fetchMock = vi.fn(async (_input: RequestInfo | URL, _init?: RequestInit) =>
      respond([], 200, { 'X-Scan-Generation': '7' }),
    );
    vi.stubGlobal('fetch', fetchMock);

    const scan = await fetchScan();

    expect(scan.generation).toBe(7);
    const init = fetchMock.mock.calls[0]?.[1];
    expect(new Headers(init?.headers).get('X-Device-Key')).toBe('ABCD2345');
  });

  it('refuses a malformed hello', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => respond({ name: 1 })));

    await expect(hello()).rejects.toThrow();
  });
});

describe('the device state stream', () => {
  class FakeSocket {
    static readonly CONNECTING = 0;
    static readonly OPEN = 1;
    static readonly CLOSING = 2;
    static readonly CLOSED = 3;
    readonly sent: string[] = [];
    readyState = FakeSocket.CONNECTING;
    binaryType = '';
    onopen: (() => void) | null = null;
    onmessage: ((event: { data: string }) => void) | null = null;
    onclose: ((event: { code: number }) => void) | null = null;
    onerror: (() => void) | null = null;

    constructor(readonly url: string) {}

    send(data: string | Uint8Array) {
      this.sent.push(typeof data === 'string' ? data : 'binary');
    }

    open() {
      this.readyState = FakeSocket.OPEN;
      this.onopen?.();
    }

    close() {
      this.readyState = FakeSocket.CLOSED;
    }
  }

  const sentTypes = (socket: FakeSocket) => socket.sent.map((line) => JSON.parse(line) as Record<string, unknown>);

  it('remembers a subscription made before the socket opens and resends it after reconnect', () => {
    vi.useFakeTimers();
    const sockets: FakeSocket[] = [];
    vi.stubGlobal(
      'WebSocket',
      class extends FakeSocket {
        constructor(url: string) {
          super(url);
          sockets.push(this);
        }
      },
    );
    const stream = new DeviceStream('ABCD2345', () => {}, () => {}, () => {}, () => {});
    stream.connect();
    const first = sockets[0]!;
    expect(stream.subscribe('roles,backed')).toBe(false);
    first.open();
    expect(sentTypes(first)).toEqual([
      { t: 'hello', key: 'ABCD2345' },
      { t: 'sub', fields: 'roles,backed' },
    ]);

    first.onclose?.({ code: 1006 });
    vi.advanceTimersByTime(400);
    const second = sockets[1]!;
    second.open();
    expect(sentTypes(second)).toEqual([
      { t: 'hello', key: 'ABCD2345' },
      { t: 'sub', fields: 'roles,backed' },
    ]);

    expect(stream.subscribe(null)).toBe(true);
    expect(sentTypes(second).at(-1)).toEqual({ t: 'sub' });
    stream.close();
    vi.useRealTimers();
  });
});
