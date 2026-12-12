import { afterEach, expect, it, vi } from 'vitest';
import { screen } from '@testing-library/react';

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
      if (path.endsWith('/api/v1/scan')) return json([row], { 'X-Scan-Generation': '3' });
      return new Response('', { status: 404 });
    }),
  );

  await import('../src/setup/main');

  expect(await screen.findByText('home')).toBeTruthy();
  expect(await screen.findByRole('button', { name: 'Scan again' })).toBeTruthy();
});
