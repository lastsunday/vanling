/** Browser bridge to the shared Rust renderer compiled to `wasm32-unknown-unknown`.
 * Canvas presentation is done by the page; this module only moves snapshot/resource bytes
 * in and copies the canonical RGBA pixels out.
 */
import wasmUrl from './generated/iot_ui_core.wasm?url';

interface Exports {
  memory: WebAssembly.Memory;
  scene_new: (width: number, height: number) => number;
  scene_free: (renderer: number) => void;
  scene_apply: (renderer: number, bytes: number, len: number) => number;
  scene_resource: (
    renderer: number,
    hash: number,
    kind: number,
    width: number,
    height: number,
    bytes: number,
    len: number,
  ) => number;
  scene_resource_tile: (
    renderer: number,
    hash: number,
    width: number,
    height: number,
    x: number,
    y: number,
    w: number,
    h: number,
    bytes: number,
    len: number,
  ) => number;
  scene_render: (renderer: number) => number;
  scene_pixel_width: () => number;
  scene_pixel_height: () => number;
  scene_alloc: (len: number) => number;
  scene_dealloc: (ptr: number, len: number) => void;
}

export interface RenderedFrame {
  width: number;
  height: number;
  pixels: Uint8ClampedArray<ArrayBuffer>;
}

let modulePromise: Promise<WebAssembly.Module> | null = null;

function loadModule(): Promise<WebAssembly.Module> {
  if (!modulePromise) {
    modulePromise = (async () => {
      const response = await fetch(wasmUrl);
      if (!response.ok) {
        throw new Error(`scene wasm unavailable (${response.status})`);
      }
      const bytes = await response.arrayBuffer();
      return WebAssembly.compile(bytes);
    })();
    modulePromise.catch(() => {
      modulePromise = null;
    });
  }
  return modulePromise;
}

export class SceneRenderer {
  private handle: number;

  private constructor(
    private readonly exports: Exports,
    handle: number,
  ) {
    this.handle = handle;
  }

  static async create(width = 320, height = 240): Promise<SceneRenderer> {
    const module = await loadModule();
    const instance = await WebAssembly.instantiate(module, {});
    const exports = instance.exports as unknown as Exports;
    const handle = exports.scene_new(width, height);
    if (!handle) {
      throw new Error('scene renderer allocation failed');
    }
    return new SceneRenderer(exports, handle);
  }

  private withBytes(
    bytes: Uint8Array,
    call: (ptr: number, len: number) => number,
  ): boolean {
    const len = bytes.length;
    const ptr = this.exports.scene_alloc(Math.max(1, len));
    if (!ptr) {
      return false;
    }
    try {
      if (len > 0) {
        new Uint8Array(this.exports.memory.buffer, ptr, len).set(bytes);
      }
      return call(ptr, len) !== 0;
    } finally {
      this.exports.scene_dealloc(ptr, Math.max(1, len));
    }
  }

  apply(update: Uint8Array): boolean {
    if (!this.handle) {
      return false;
    }
    return this.withBytes(update, (ptr, len) =>
      this.exports.scene_apply(this.handle, ptr, len),
    );
  }

  setResource(
    hash: number,
    kind: number,
    width: number,
    height: number,
    bytes: Uint8Array,
  ): boolean {
    if (!this.handle) {
      return false;
    }
    return this.withBytes(bytes, (ptr, len) =>
      this.exports.scene_resource(this.handle, hash, kind, width, height, ptr, len),
    );
  }

  setResourceTile(
    hash: number,
    width: number,
    height: number,
    x: number,
    y: number,
    w: number,
    h: number,
    bytes: Uint8Array,
  ): boolean {
    if (!this.handle) {
      return false;
    }
    return this.withBytes(bytes, (ptr, len) =>
      this.exports.scene_resource_tile(
        this.handle,
        hash,
        width,
        height,
        x,
        y,
        w,
        h,
        ptr,
        len,
      ),
    );
  }

  render(): RenderedFrame | null {
    if (!this.handle) {
      return null;
    }
    const ptr = this.exports.scene_render(this.handle);
    if (!ptr) {
      return null;
    }
    const width = this.exports.scene_pixel_width();
    const height = this.exports.scene_pixel_height();
    if (width <= 0 || height <= 0) {
      return null;
    }
    const len = width * height * 4;
    const source = new Uint8Array(this.exports.memory.buffer, ptr, len);
    const pixels = new Uint8ClampedArray(len);
    pixels.set(source);
    return { width, height, pixels };
  }

  destroy(): void {
    if (this.handle) {
      this.exports.scene_free(this.handle);
      this.handle = 0;
    }
  }
}
