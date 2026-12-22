import { defineConfig } from 'vite';
import type { Plugin } from 'vite';
import react from '@vitejs/plugin-react-oxc';

const simulator = 'http://127.0.0.1:8099';

const stripCrossorigin = {
  name: 'strip-crossorigin',
  transformIndexHtml: {
    order: 'post' as const,
    handler: (html: string) => html.replaceAll(' crossorigin', ''),
  },
};

// The access point's page has to arrive as one request: its entry script goes into the HTML,
// so a connection lost between the document and the script cannot leave a blank page.
const inlineSetup = (): Plugin => ({
  name: 'inline-setup',
  enforce: 'post',
  generateBundle(_options, bundle) {
    const html = bundle['setup.html'];
    if (!html || html.type !== 'asset') {
      throw new Error('setup.html is missing from the bundle');
    }
    const script = Object.values(bundle).find(
      (item) => item.type === 'chunk' && item.fileName.startsWith('assets/setup-'),
    );
    if (!script || script.type !== 'chunk') {
      throw new Error('the setup chunk is missing from the bundle');
    }
    // The closing tag would end the element early and leave half a script on the page.
    if (script.code.includes('</script')) {
      throw new Error('the setup chunk cannot be inlined: it contains </script');
    }
    const tag = `<script type="module" src="/${script.fileName}"></script>`;
    const source = String(html.source);
    if (!source.includes(tag)) {
      throw new Error(`setup.html does not carry ${tag}`);
    }
    html.source = source.replace(tag, `<script type="module">${script.code}</script>`);
    delete bundle[script.fileName];
  },
});

export default defineConfig({
  root: import.meta.dirname,
  cacheDir: '../../node_modules/.vite/apps/iot-ui',
  server: {
    port: 4201,
    host: 'localhost',
    proxy: {
      // The console skips same-origin `/api` in dev unless VITE_WEB_SIM=1; real devices use `/ws`.
      '/api': simulator,
    },
  },
  preview: {
    port: 4301,
    host: 'localhost',
  },
  plugins: [react(), stripCrossorigin, inlineSetup()],
  build: {
    outDir: './dist',
    emptyOutDir: true,
    target: 'es2020',
    // The setup entry inlines its own styles and must not pick up the console's stylesheet.
    cssCodeSplit: true,
    // Neither entry imports at runtime, so the polyfill would only add a third request.
    modulePreload: { polyfill: false },
    reportCompressedSize: true,
    chunkSizeWarningLimit: 600,
    rolldownOptions: {
      input: {
        app: 'index.html',
        setup: 'setup.html',
      },
      output: {
        // The firmware serves everything under /assets/ as immutable, so every name there
        // carries a content hash: a new bundle must get a new name.
        entryFileNames: 'assets/[name]-[hash].js',
        chunkFileNames: 'assets/[name]-[hash].js',
        assetFileNames: 'assets/[name]-[hash][extname]',
        // Group third-party modules so lazy panels share chunks instead of splitting
        // Mantine and its React internals into one file per component.
        codeSplitting: {
          groups: [
            { name: 'mantine', test: /node_modules[\\/]@mantine[\\/]/, priority: 30 },
            { name: 'vendor', test: /node_modules[\\/]/, priority: 25 },
            // Modules the main entry uses stay together so lazy groups below cannot pull
            // shared controls and stores onto the first screen.
            {
              name: 'initial',
              test: (id) =>
                /[\\/]src[\\/]/.test(id) &&
                !/[\\/]src[\\/](main\.(ts|tsx)|setup[\\/])/.test(id),
              tags: ['$initial'],
              priority: 18,
            },
            // Panels and shared device views load behind lazy routes and overlays; keep each
            // family in one chunk so the browser does not fetch a dozen tiny files on open.
            {
              name: 'workspace',
              test: /src[\\/]components[\\/]workspace[\\/]/,
              priority: 16,
            },
            {
              name: 'devices',
              test: /src[\\/]components[\\/](DeviceCard|DeviceCardSections|DeviceList|DeviceFeatureModal|DeviceWorkspace|DeviceControls|DeviceTaskStatus|DeviceTaskIndicator|LocalAccessNotice)/,
              priority: 15,
            },
          ],
        },
      },
    },
  },
});
