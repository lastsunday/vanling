import { afterEach, describe, expect, it, vi } from 'vitest';
import { fetchScan, fetchState, hello, Unauthorized, Unavailable } from '../src/api';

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
