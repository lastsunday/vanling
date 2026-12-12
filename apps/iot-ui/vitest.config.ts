import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  test: {
    watch: false,
    globals: true,
    environment: 'jsdom',
    include: ['{src,tests}/**/*.{test,spec}.{ts,tsx}'],
    setupFiles: [fileURLToPath(new URL('./tests/setup.ts', import.meta.url))],
  },
});
