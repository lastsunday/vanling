import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const uiRoot = join(here, '..');
const iotRoot = join(uiRoot, '..', 'iot');
const wasmPath = join(uiRoot, 'src', 'generated', 'iot_ui_core.wasm');
const dir = mkdtempSync(join(tmpdir(), 'vanling-scene-parity-'));
const fixturePath = join(dir, 'parity.bin');

try {
  const run = spawnSync(
    'cargo',
    [
      'test',
      '-p',
      'iot-ui-core',
      '--features',
      'localpage',
      'render::tests::scene_parity_fixture_matches_native_render',
      '--',
      '--exact',
    ],
    {
      cwd: iotRoot,
      env: { ...process.env, IOT_PARITY_OUT: fixturePath },
      stdio: 'inherit',
    },
  );
  if (run.status !== 0) {
    process.exit(run.status ?? 1);
  }

  const module = await WebAssembly.compile(readFileSync(wasmPath));
  const instance = await WebAssembly.instantiate(module, {});
  const ex = instance.exports;
  const fixture = readFileSync(fixturePath);
  const view = new DataView(fixture.buffer, fixture.byteOffset, fixture.byteLength);
  let at = 0;
  const u8 = () => fixture[at++];
  const u16 = () => {
    const value = view.getUint16(at, true);
    at += 2;
    return value;
  };
  const u32 = () => {
    const value = view.getUint32(at, true);
    at += 4;
    return value;
  };
  const bytes = (len) => {
    const out = fixture.subarray(at, at + len);
    at += len;
    return out;
  };
  const copyIn = (data) => {
    const len = Math.max(1, data.length);
    const ptr = ex.scene_alloc(len);
    if (!ptr) throw new Error('scene_alloc failed');
    if (data.length) {
      new Uint8Array(ex.memory.buffer, ptr, data.length).set(data);
    }
    return { ptr, len };
  };

  const count = u32();
  let compared = 0;
  for (let scene = 0; scene < count; scene += 1) {
    const width = u16();
    const height = u16();
    const update = bytes(u32());
    const hasResource = u8() !== 0;
    const resource = hasResource
      ? {
          hash: u32(),
          kind: u8(),
          width: u16(),
          height: u16(),
          bytes: bytes(u32()),
        }
      : null;
    const expected = bytes(u32());

    const handle = ex.scene_new(width, height);
    if (!handle) throw new Error(`scene ${scene}: scene_new failed`);
    const input = copyIn(update);
    if (!ex.scene_apply(handle, input.ptr, input.len)) {
      throw new Error(`scene ${scene}: scene_apply failed`);
    }
    ex.scene_dealloc(input.ptr, input.len);
    if (resource) {
      const pixels = copyIn(resource.bytes);
      const ok = ex.scene_resource(
        handle,
        resource.hash,
        resource.kind,
        resource.width,
        resource.height,
        pixels.ptr,
        pixels.len,
      );
      ex.scene_dealloc(pixels.ptr, pixels.len);
      if (!ok) throw new Error(`scene ${scene}: scene_resource failed`);
    }
    const outPtr = ex.scene_render(handle);
    if (!outPtr) throw new Error(`scene ${scene}: scene_render failed`);
    if (ex.scene_pixel_width() !== width || ex.scene_pixel_height() !== height) {
      throw new Error(`scene ${scene}: rendered size mismatch`);
    }
    const actual = new Uint8Array(ex.memory.buffer, outPtr, expected.length).slice();
    ex.scene_free(handle);
    if (actual.length !== expected.length) {
      throw new Error(`scene ${scene}: pixel length ${actual.length} != ${expected.length}`);
    }
    for (let index = 0; index < expected.length; index += 1) {
      if (actual[index] !== expected[index]) {
        throw new Error(
          `scene ${scene}: pixel byte ${index} ${actual[index]} != ${expected[index]}`,
        );
      }
    }
    compared += 1;
  }
  if (at !== fixture.length) {
    throw new Error(`fixture trailing bytes: ${fixture.length - at}`);
  }
  console.log(`iot-ui: ${compared} scenes match native/WASM pixels byte-for-byte`);
} finally {
  rmSync(dir, { recursive: true, force: true });
}
