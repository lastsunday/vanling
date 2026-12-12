import path from 'node:path';
import { defineConfig, devices } from '@playwright/test';

export default defineConfig({
  testDir: './src',
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 2 : 0,
  workers: process.env.CI ? 1 : undefined,
  reporter: 'list',
  use: {
    baseURL: 'http://localhost:4301',
    trace: 'on-first-retry',
    locale: 'en-US',
  },
  webServer: {
    command: 'pnpm run preview',
    url: 'http://localhost:4301',
    reuseExistingServer: !process.env.CI,
    cwd: path.resolve(__dirname, '../iot-ui'),
  },
  projects: [
    {
      name: 'chromium',
      use: { ...devices['Desktop Chrome'] },
    },
  ],
});
