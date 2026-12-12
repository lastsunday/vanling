import { expect, test } from '@playwright/test';

const hello = (setup: boolean) => ({
  name: 'vanling',
  mac: 'AA:BB:CC:DD:EE:FF',
  setup,
  key: true,
  heap: 1_024,
  heapTotal: 2_048,
  chip: 'esp32c6',
  fw: 'test',
});

const network = {
  ssid: 'home',
  bssid: 'AA:BB:CC:DD:EE:FF',
  rssi: -40,
  bars: 4,
  secured: true,
  saved: false,
};

test('the console boots to the key gate', async ({ page }) => {
  const errors: Error[] = [];
  page.on('pageerror', (error) => errors.push(error));
  await page.route('**/api/v1/hello', (route) => route.fulfill({ json: hello(false) }));

  await page.goto('/');

  await expect(page.getByRole('heading', { name: 'Device key' })).toBeVisible();
  expect(errors).toEqual([]);
});

test('the setup page boots to the scan list', async ({ page }) => {
  const errors: Error[] = [];
  page.on('pageerror', (error) => errors.push(error));
  await page.route('**/api/v1/hello', (route) => route.fulfill({ json: hello(true) }));
  await page.route('**/api/v1/session', (route) => route.fulfill({ json: { key: 'ABCD2345' } }));
  await page.route('**/api/v1/key', (route) => route.fulfill({ status: 204 }));
  await page.route('**/api/v1/scan', (route) =>
    route.fulfill({ json: [network], headers: { 'X-Scan-Generation': '3' } }),
  );

  await page.goto('/setup.html');

  await expect(page.getByText('home')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Scan again' })).toBeVisible();
  expect(errors).toEqual([]);
});
