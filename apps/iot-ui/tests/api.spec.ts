import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  fetchCert,
  fetchScan,
  fetchState,
  fetchWeb,
  hello,
  openSession,
  saveWeb,
  Unauthorized,
  Unavailable,
} from '../src/api';

const respond = (body: unknown, status = 200, headers: Record<string, string> = {}) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json', ...headers },
  });

afterEach(() => {
  vi.unstubAllGlobals();
  localStorage.clear();
});

describe('the local device api', () => {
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

  it('reads the certificate with an explicit key for another device', async () => {
    const fetchMock = vi.fn(async (_input: RequestInfo | URL, _init?: RequestInit) =>
      respond({ fingerprint: 'AA', names: ['vanling.local'] }),
    );
    vi.stubGlobal('fetch', fetchMock);

    const cert = await fetchCert('WXYZ2345');

    expect(cert.fingerprint).toBe('AA');
    const init = fetchMock.mock.calls[0]?.[1];
    expect(new Headers(init?.headers).get('X-Device-Key')).toBe('WXYZ2345');
  });

  it('reads and saves the station web configuration with the stored key', async () => {
    localStorage.setItem('vanling.device-key', 'ABCD2345');
    const fetchMock = vi.fn(async (_input: RequestInfo | URL, _init?: RequestInit) =>
      respond({ http: true, https: false, redirect: false, tls: false }),
    );
    vi.stubGlobal('fetch', fetchMock);

    const web = await fetchWeb();
    expect(web).toEqual({ http: true, https: false, redirect: false, tls: false });
    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/v1/web');
    expect(new Headers(fetchMock.mock.calls[0]?.[1]?.headers).get('X-Device-Key')).toBe(
      'ABCD2345',
    );

    await saveWeb({ http: true, https: true, redirect: true });
    const init = fetchMock.mock.calls[1]?.[1];
    expect(init?.method).toBe('POST');
    expect(JSON.parse(String(init?.body))).toEqual({
      http: true,
      https: true,
      redirect: true,
    });
  });

  it('opens a local setup session without authentication', async () => {
    const fetchMock = vi.fn(async (_input: RequestInfo | URL, _init?: RequestInit) =>
      respond({ key: 'ABCD2345' }),
    );
    vi.stubGlobal('fetch', fetchMock);

    expect(await openSession()).toBe('ABCD2345');
    const init = fetchMock.mock.calls[0]?.[1];
    expect(new Headers(init?.headers).get('X-Device-Key')).toBeNull();
  });
});
