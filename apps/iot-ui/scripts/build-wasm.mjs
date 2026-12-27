import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const uiRoot = join(here, '..');
const iotRoot = join(uiRoot, '..', 'iot');
const target = 'wasm32-unknown-unknown';
const toolchainFile = join(uiRoot, '..', '..', 'rust-toolchain.toml');

function libdir(rustc) {
  const result = spawnSync(rustc, ['--print', 'target-libdir', '--target', target], {
    encoding: 'utf8',
  });
  if (result.status !== 0) return null;
  return result.stdout.trim();
}

function hasStd(rustc) {
  const dir = libdir(rustc);
  if (!dir || !existsSync(dir)) return false;
  return readdirSync(dir).some((name) => /^libcore-.*\.rlib$/.test(name));
}

function toolchainChannel() {
  try {
    const text = readFileSync(toolchainFile, 'utf8');
    const match = text.match(/^channel\s*=\s*"([^"]+)"/m);
    return match?.[1] ?? null;
  } catch {
    return null;
  }
}

function findRustc() {
  const current = process.env.RUSTC || 'rustc';
  if (hasStd(current)) return current;
  const channel = toolchainChannel();
  if (channel) {
    const which = spawnSync('rustup', ['which', 'rustc', '--toolchain', channel], {
      encoding: 'utf8',
    });
    if (which.status === 0) {
      const candidate = which.stdout.trim();
      if (candidate && hasStd(candidate)) return candidate;
    }
  }
  const list = spawnSync('rustup', ['toolchain', 'list'], { encoding: 'utf8' });
  if (list.status === 0) {
    for (const line of list.stdout.split('\n')) {
      const name = line.trim().split(/\s+/)[0];
      if (!name) continue;
      const which = spawnSync('rustup', ['which', 'rustc', '--toolchain', name], {
        encoding: 'utf8',
      });
      if (which.status === 0 && hasStd(which.stdout.trim())) return which.stdout.trim();
    }
  }
  return null;
}

const rustc = findRustc();
if (!rustc) {
  console.error(`iot-ui: no rustc with ${target} std found; install the target from rust-toolchain.toml`);
  process.exit(1);
}

const build = spawnSync(
  'cargo',
  [
    'rustc',
    '-p',
    'iot-ui-core',
    '--features',
    'localpage',
    '--release',
    '--target',
    target,
    '--crate-type',
    'cdylib',
  ],
  {
    cwd: iotRoot,
    env: {
      ...process.env,
      RUSTC: rustc,
      CARGO_PROFILE_RELEASE_OPT_LEVEL: 'z',
      CARGO_PROFILE_RELEASE_LTO: 'true',
      CARGO_PROFILE_RELEASE_CODEGEN_UNITS: '1',
      CARGO_PROFILE_RELEASE_PANIC: 'abort',
      CARGO_PROFILE_RELEASE_STRIP: 'symbols',
    },
    stdio: 'inherit',
  },
);
if (build.status !== 0) process.exit(build.status ?? 1);

const built = join(iotRoot, 'target', target, 'release', 'iot_ui_core.wasm');
const destination = join(uiRoot, 'src', 'generated', 'iot_ui_core.wasm');
const next = readFileSync(built);
if (!existsSync(destination) || !readFileSync(destination).equals(next)) {
  mkdirSync(dirname(destination), { recursive: true });
  writeFileSync(destination, next);
}
console.log(`iot-ui: wasm ${next.length} B`);
