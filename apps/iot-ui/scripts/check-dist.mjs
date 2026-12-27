import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, relative } from 'node:path';

const root = new URL('../dist/', import.meta.url).pathname;
const source = new URL('../src/', import.meta.url).pathname;
const budget = Number(process.env.IOT_WEB_BUDGET ?? 512 * 1024);
const wasmBudget = Number(process.env.IOT_WASM_BUDGET ?? 512 * 1024);
const firstBudget = Number(process.env.IOT_WEB_FIRST_BUDGET ?? 320 * 1024);

const files = [];
function walk(dir, into = files, suffix) {
  for (const entry of readdirSync(dir)) {
    const path = join(dir, entry);
    if (statSync(path).isDirectory()) {
      walk(path, into, suffix);
      continue;
    }
    if (!suffix || path.endsWith(suffix)) into.push(path);
  }
}
walk(root);

const fail = (message) => {
  console.error(`iot-ui: ${message}`);
  process.exit(1);
};

const index = readFileSync(join(root, 'index.html'), 'utf8');
const setup = readFileSync(join(root, 'setup.html'), 'utf8');
const hashed = /\/assets\/[A-Za-z0-9_-]+-[A-Za-z0-9_-]+\.(js|css)\b/g;

function references(html, label) {
  const names = [...html.matchAll(hashed)].map((match) => match[0]);
  if (html.includes('crossorigin')) fail(`${label} carries crossorigin, which needs CORS`);
  for (const name of names) {
    if (!files.some((path) => path.endsWith(name.slice(1)))) fail(`${label} names ${name}, which is missing`);
  }
  return names;
}

const named = references(index, 'index.html');
if (!named.some((name) => name.endsWith('.js'))) fail('index.html loads no hashed bundle');
if (!named.some((name) => name.endsWith('.css'))) fail('index.html loads no hashed stylesheet');

// The access point loads this entry over a weak link: everything in one document, no CSS file,
// no second request that a lost connection could leave behind as a blank page.
const setupNamed = references(setup, 'setup.html');
if (setupNamed.length !== 0) fail(`setup.html still names ${setupNamed.join(', ')}`);
if (!setup.includes('<script type="module">')) fail('setup.html carries no inline script');
const inline = setup.match(/<script type="module">([\s\S]*?)<\/script>/);
if (!inline) fail('the inline setup script is not one block');
if (/(^|[;\n])import\s*[{"'*]/.test(inline[1])) fail('the inline setup script imports another file');

// The console is one entry plus lazily loaded page chunks; each must be hashed, gzipped and
// referenced from the entry graph rather than dangling in the output.
const scripts = files.filter((path) => path.endsWith('.js'));
const entry = named.find((name) => name.endsWith('.js')).slice(1);
if (!scripts.some((path) => path.endsWith(`/${entry}`))) fail(`the named entry ${entry} is missing`);
if (scripts.some((path) => path.includes('setup-'))) fail('the setup chunk must stay inlined in setup.html');
if (scripts.length > 20) fail(`too many script chunks (${scripts.length}); lazy chunks should stay grouped`);
if (files.some((path) => path.endsWith('.map'))) fail('source maps are shipped');
if (!files.some((path) => path.endsWith('.css.gz'))) fail('no gzip css');
for (const script of scripts) {
  if (!files.includes(`${script}.gz`)) fail(`no gzip for ${relative(root, script)}, run the gzip step first`);
}

const setupBudget = 8 * 1024;
const setupBytes = statSync(join(root, 'setup.html.gz')).size;
console.log(`iot-ui: setup entry ${setupBytes} B gzip (budget ${setupBudget} B)`);
if (setupBytes > setupBudget) fail(`setup entry exceeded its budget: ${setupBytes} > ${setupBudget}`);

const built = files.find((path) => path.endsWith('.css'));
const css = readFileSync(built, 'utf8');
if (!css.includes('--mantine-color-')) fail('the stylesheet carries no Mantine globals');

// A component imported without its stylesheet renders unstyled, and nothing else fails: the
// stylesheets are per component, so this is the only place the omission can be caught.
const styleRoot = join(dirname(createRequire(import.meta.url).resolve('@mantine/core')), '..', 'styles');
const own = readFileSync(join(source, 'mantine.css'), 'utf8');
const used = new Set();
for (const file of sourceFiles()) {
  const text = readFileSync(file, 'utf8');
  for (const [, names] of text.matchAll(/import\s*\{([^}]*)\}\s*from\s*'@mantine\/core'/g)) {
    for (const name of names.split(',').map((part) => part.trim().split(/\s+as\s+/)[0])) {
      if (name && name !== 'MantineProvider') used.add(name);
    }
  }
}
for (const name of used) {
  if (!existsSync(join(styleRoot, `${name}.css`))) continue;
  if (!own.includes(`styles/${name}.css`)) fail(`${name} is imported without its stylesheet`);
}

const wasm = files.filter((path) => path.endsWith('.wasm'));
for (const path of wasm) {
  if (!files.includes(`${path}.gz`)) fail(`no gzip for ${relative(root, path)}, run the gzip step first`);
}
const gzip = files.filter((path) => path.endsWith('.gz'));
const wasmGzip = gzip.filter((path) => path.endsWith('.wasm.gz'));
const wasmBytes = wasmGzip.reduce((sum, path) => sum + statSync(path).size, 0);
console.log(`iot-ui: wasm ${wasmBytes} B gzip (budget ${wasmBudget} B)`);
if (wasmBytes > wasmBudget) fail(`wasm budget exceeded: ${wasmBytes} > ${wasmBudget}`);
const total = gzip
  .filter((path) => !path.endsWith('.wasm.gz'))
  .reduce((sum, path) => sum + statSync(path).size, 0);
for (const path of gzip.sort()) {
  console.log(`  ${relative(root, path)} ${statSync(path).size}`);
}
console.log(`iot-ui: ${gzip.length} gzip files, ${total} B excluding wasm (budget ${budget} B)`);
if (total > budget) fail(`gzip budget exceeded: ${total} > ${budget}`);

// First paint is the document plus every stylesheet and JS module the browser fetches before
// the app runs: the named entry and every hashed modulepreload chunk, deduplicated. Lazy route
// and overlay chunks are excluded because they arrive only after a view or overlay is opened.
const preloaded = [...index.matchAll(/<link\b[^>]*>/g)]
  .filter(([tag]) => /\brel=["']modulepreload["']/.test(tag))
  .flatMap(([tag]) => [...tag.matchAll(/\bhref=["']([^"']+)["']/g)].map((match) => match[1]))
  .filter((href) => /^\/assets\/[A-Za-z0-9_-]+-[A-Za-z0-9_-]+\.js$/.test(href));
const firstNames = new Set([
  '/index.html.gz',
  ...named.filter((name) => name.endsWith('.css') || name === `/${entry}`),
  ...preloaded,
]);
const firstFiles = [...firstNames].map((name) =>
  name === '/index.html.gz' ? join(root, 'index.html.gz') : join(root, name.slice(1) + '.gz'),
);
for (const path of firstFiles) {
  if (!existsSync(path)) fail(`first screen references ${relative(root, path)}, which is missing`);
}
let first = 0;
for (const path of firstFiles) {
  const size = statSync(path).size;
  first += size;
  console.log(`  first ${relative(root, path)} ${size}`);
}
console.log(`iot-ui: first screen ${first} B gzip (budget ${firstBudget} B)`);
if (first > firstBudget) fail(`first screen budget exceeded: ${first} > ${firstBudget}`);

function sourceFiles() {
  const found = [];
  walk(source, found, '.ts');
  walk(source, found, '.tsx');
  return found;
}
