import { afterEach, expect, it, vi } from 'vitest';
import { fireEvent, screen, waitFor } from '@testing-library/react';

const row = {
  ssid: 'home',
  bssid: 'AA:BB:CC:DD:EE:FF',
  rssi: -40,
  bars: 4,
  secured: true,
  saved: false,
};

const json = (body: unknown, headers: Record<string, string> = {}) =>
  new Response(JSON.stringify(body), {
    status: 200,
    headers: { 'Content-Type': 'application/json', ...headers },
  });

afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetModules();
  document.body.innerHTML = '';
});

it('boots the setup entry to the scan list', async () => {
  document.body.innerHTML = '<main id="root"></main>';
  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL) => {
      const path = String(input);
      if (path.endsWith('/api/v1/hello')) {
        return json({ name: 'vanling', mac: 'AA:BB:CC:DD:EE:FF', setup: true });
      }
      if (path.endsWith('/api/v1/session')) return json({ key: 'ABCD2345' });
      if (path.endsWith('/api/v1/key')) return json({});
      if (path.endsWith('/api/v1/web')) {
        return json({ http: true, https: true, redirect: true, tls: true });
      }
      if (path.endsWith('/api/v1/scan')) return json([row], { 'X-Scan-Generation': '3' });
      return new Response('', { status: 404 });
    }),
  );

  await import('../src/setup/main');

  expect(await screen.findByText('home')).toBeTruthy();
  expect(await screen.findByRole('button', { name: 'Scan again' })).toBeTruthy();
  expect(screen.getByLabelText('Enable HTTPS (port 443)')).toBeTruthy();
});

it('edits and saves the station web configuration from the setup page', async () => {
  document.body.innerHTML = '<main id="root"></main>';
  const calls: Array<{ path: string; body?: unknown }> = [];
  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const path = String(input);
      if (path.endsWith('/api/v1/hello')) {
        return json({ name: 'vanling', mac: 'AA:BB:CC:DD:EE:FF', setup: true });
      }
      if (path.endsWith('/api/v1/session')) return json({ key: 'ABCD2345' });
      if (path.endsWith('/api/v1/key')) return json({});
      if (path.endsWith('/api/v1/web')) {
        if (init?.method === 'POST') {
          calls.push({ path, body: JSON.parse(String(init.body)) });
          return json({ ok: true });
        }
        return json({ http: true, https: true, redirect: true, tls: true });
      }
      if (path.endsWith('/api/v1/scan')) return json([], { 'X-Scan-Generation': '1' });
      return new Response('', { status: 404 });
    }),
  );

  await import('../src/setup/main');

  const redirect = await screen.findByLabelText('Redirect HTTP to HTTPS') as HTMLInputElement;
  expect(redirect.checked).toBe(true);
  fireEvent.click(redirect);
  fireEvent.click(screen.getByRole('button', { name: 'Save web access' }));

  await waitFor(() => expect(calls).toHaveLength(1));
  expect(calls[0]?.path).toBe('/api/v1/web');
  expect(calls[0]?.body).toEqual({ http: true, https: true, redirect: false });
  expect(await screen.findByText('Web access saved; it applies after the device joins Wi-Fi.')).toBeTruthy();
});
