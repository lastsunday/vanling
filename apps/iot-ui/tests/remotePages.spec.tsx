import { StrictMode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import {
  RemoteMirrorPage,
  remoteMirrorConfigStorageKey,
} from '../src/pages/RemoteMirrorPage';
import { RemoteSemanticPage } from '../src/pages/RemoteSemanticPage';
import { RemoteScenePage } from '../src/pages/RemoteScenePage';
import {
  CAP_JPEG,
  CAP_MIRROR_CONFIG,
  CAP_RAW565,
  CAP_SCENE,
  CAP_SCENE_TILES,
  CAP_SEMANTIC,
  CAP_SEMANTIC_DELTA,
  generationsOf,
  type Generations,
} from '../src/remoteProtocol';
import type { RealtimeFrame, RemoteChannelOptions } from '../src/remoteChannel';
import type { RemoteChannel } from '../src/remoteChannel';
import { remoteViewportStorageKey } from '../src/components/RemoteViewport';
import { makeEntry } from './fixtures';

const host = vi.hoisted(() => ({
  options: null as RemoteChannelOptions | null,
  channel: null as RemoteChannel | null,
}));

const images = vi.hoisted(() => ({
  decodeJpegImage: vi.fn(),
  imageDataToCanvas: vi.fn(),
}));

const sceneWasm = vi.hoisted(() => ({
  created: 0,
  destroyed: 0,
  applied: [] as Uint8Array[],
  resources: [] as Array<{
    hash: number;
    kind: number;
    width: number;
    height: number;
    bytes: Uint8Array;
  }>,
  tiles: [] as Array<{
    hash: number;
    width: number;
    height: number;
    x: number;
    y: number;
    w: number;
    h: number;
    bytes: Uint8Array;
  }>,
  renderCount: 0,
  applyResult: true,
  resourceResult: true,
  tileResult: true,
  frame: null as { width: number; height: number; pixels: Uint8ClampedArray } | null,
}));

vi.mock('../src/remoteChannel', () => ({
  useRemoteChannel: (options: RemoteChannelOptions) => {
    host.options = options;
    return host.channel;
  },
}));

vi.mock('../src/remoteImage', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../src/remoteImage')>();
  return {
    ...actual,
    decodeJpegImage: images.decodeJpegImage,
    imageDataToCanvas: images.imageDataToCanvas,
  };
});

vi.mock('../src/sceneWasm', () => {
  class SceneRenderer {
    static async create() {
      sceneWasm.created += 1;
      return new SceneRenderer();
    }
    apply(bytes: Uint8Array) {
      sceneWasm.applied.push(bytes.slice());
      return sceneWasm.applyResult;
    }
    setResource(hash: number, kind: number, width: number, height: number, bytes: Uint8Array) {
      sceneWasm.resources.push({ hash, kind, width, height, bytes: bytes.slice() });
      return sceneWasm.resourceResult;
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
    ) {
      sceneWasm.tiles.push({ hash, width, height, x, y, w, h, bytes: bytes.slice() });
      return sceneWasm.tileResult;
    }
    render() {
      sceneWasm.renderCount += 1;
      return sceneWasm.frame;
    }
    destroy() {
      sceneWasm.destroyed += 1;
    }
  }
  return { SceneRenderer };
});

const gens: Generations = generationsOf(0, 2, 3, 4, 5);

class FakeImageData {
  readonly data: Uint8ClampedArray;
  readonly width: number;
  readonly height: number;
  constructor(data: Uint8ClampedArray, width: number, height: number) {
    this.data = data;
    this.width = width;
    this.height = height;
  }
}

interface FakeContext {
  fillStyle: string;
  strokeStyle: string;
  lineWidth: number;
  font: string;
  textBaseline: string;
  save: ReturnType<typeof vi.fn>;
  restore: ReturnType<typeof vi.fn>;
  fillRect: ReturnType<typeof vi.fn>;
  strokeRect: ReturnType<typeof vi.fn>;
  beginPath: ReturnType<typeof vi.fn>;
  rect: ReturnType<typeof vi.fn>;
  clip: ReturnType<typeof vi.fn>;
  clearRect: ReturnType<typeof vi.fn>;
  putImageData: ReturnType<typeof vi.fn>;
  drawImage: ReturnType<typeof vi.fn>;
  fillText: ReturnType<typeof vi.fn>;
}

let context: FakeContext;

function fakeContext(): FakeContext {
  return {
    fillStyle: '',
    strokeStyle: '',
    lineWidth: 1,
    font: '',
    textBaseline: '',
    save: vi.fn(),
    restore: vi.fn(),
    fillRect: vi.fn(),
    strokeRect: vi.fn(),
    beginPath: vi.fn(),
    rect: vi.fn(),
    clip: vi.fn(),
    clearRect: vi.fn(),
    putImageData: vi.fn(),
    drawImage: vi.fn(),
    fillText: vi.fn(),
  };
}

function makeChannel(caps: number): RemoteChannel {
  return {
    status: 'live',
    error: null,
    generations: gens,
    caps,
    session: 1,
    buttons: [],
    mirrorConfig: null,
    reconnect: vi.fn(),
    detach: vi.fn(),
    sendPointer: vi.fn(() => true),
    sendButton: vi.fn(() => true),
    sendFocus: vi.fn(() => true),
    sendIme: vi.fn(() => true),
    sendSemanticOp: vi.fn(() => true),
    sendCaps: vi.fn(() => true),
  };
}

const entry = makeEntry({ addresses: ['http://192.168.1.20'] });

function page(node: React.ReactNode) {
  return render(<MantineProvider env="test">{node}</MantineProvider>);
}

function frame(type: RealtimeFrame['type'], payload: Uint8Array): RealtimeFrame {
  return {
    type,
    seq: 1,
    payload,
    header: {
      version: 2,
      kind: 6,
      screen_id: 0,
      flags: 0,
      seq: 1,
      generations: gens,
    },
  } as RealtimeFrame;
}

async function deliver(type: RealtimeFrame['type'], payload: Uint8Array) {
  await act(async () => {
    await host.options?.onFrame?.(frame(type, payload));
  });
}

function writer() {
  const out: number[] = [];
  const push = (bytes: Uint8Array) => {
    for (const byte of bytes) out.push(byte);
  };
  const fixed = (size: number, write: (view: DataView) => void) => {
    const bytes = new Uint8Array(size);
    write(new DataView(bytes.buffer));
    push(bytes);
  };
  return {
    bytes: () => new Uint8Array(out),
    u8: (value: number) => out.push(value & 0xff),
    u16: (value: number) => fixed(2, (view) => view.setUint16(0, value, true)),
    i16: (value: number) => fixed(2, (view) => view.setInt16(0, value, true)),
    u32: (value: number) => fixed(4, (view) => view.setUint32(0, value >>> 0, true)),
    i32: (value: number) => fixed(4, (view) => view.setInt32(0, value, true)),
    u64: (value: bigint) => fixed(8, (view) => view.setBigUint64(0, value, true)),
    raw: (value: Uint8Array | string) => {
      if (typeof value === 'string') {
        for (let i = 0; i < value.length; i += 1) out.push(value.charCodeAt(i));
      } else {
        push(value);
      }
    },
  };
}

interface TestRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

function writeRect(w: ReturnType<typeof writer>, rect: TestRect) {
  w.i32(rect.x);
  w.i32(rect.y);
  w.i32(rect.w);
  w.i32(rect.h);
}

function snapshotChunk(index: number, count: number, bytes: Uint8Array): Uint8Array {
  const out = new Uint8Array(4 + bytes.length);
  const view = new DataView(out.buffer);
  view.setUint16(0, index, true);
  view.setUint16(2, count, true);
  out.set(bytes, 4);
  return out;
}

function resourceChunk(options: {
  hash: number;
  kind?: number;
  width: number;
  height: number;
  index: number;
  count: number;
  bytes: Uint8Array;
  tile?: { x: number; y: number; w: number; h: number };
}): Uint8Array {
  const header = options.tile ? 21 : 13;
  const out = new Uint8Array(header + options.bytes.length);
  const view = new DataView(out.buffer);
  view.setUint32(0, options.hash, true);
  out[4] = options.kind ?? 2;
  view.setUint16(5, options.width, true);
  view.setUint16(7, options.height, true);
  view.setUint16(9, options.index, true);
  view.setUint16(11, options.count, true);
  if (options.tile) {
    view.setUint16(13, options.tile.x, true);
    view.setUint16(15, options.tile.y, true);
    view.setUint16(17, options.tile.w, true);
    view.setUint16(19, options.tile.h, true);
  }
  out.set(options.bytes, header);
  return out;
}

function rawPatch(rects: Array<{ x: number; y: number; w: number; h: number; pixels: Uint8Array }>) {
  const w = writer();
  w.raw('MRW1');
  w.u8(rects.length);
  for (const rect of rects) {
    w.u16(rect.x);
    w.u16(rect.y);
    w.u16(rect.w);
    w.u16(rect.h);
    w.raw(rect.pixels);
  }
  return w.bytes();
}

interface TestSemanticNode {
  key: bigint;
  parent?: bigint;
  rect: TestRect;
  clip?: TestRect;
  role: 0 | 1 | 2 | 3;
  kind?: number;
  tag: number;
  flags?: number;
  number?: number;
  text: string;
  value?: string;
}

function writeSemanticNode(w: ReturnType<typeof writer>, node: TestSemanticNode) {
  w.u64(node.key);
  w.u64(node.parent ?? 0xffff_ffff_ffff_ffffn);
  writeRect(w, node.rect);
  writeRect(w, node.clip ?? node.rect);
  const kind = node.kind ?? (node.role === 1 ? 1 : node.role === 2 ? 2 : node.role === 3 ? 13 : 0);
  w.u8(node.role);
  w.u8(kind);
  w.u16(node.tag);
  w.u8(node.flags ?? 0);
  w.i32(node.number ?? 0);
  const text = new TextEncoder().encode(node.text);
  w.u16(text.length);
  w.raw(text);
  const value = new TextEncoder().encode(node.value ?? '');
  w.u16(value.length);
  w.raw(value);
}

function encodeSemantic(options: {
  version?: number;
  width?: number;
  height?: number;
  focus?: number;
  generations?: Generations;
  nodes?: TestSemanticNode[];
}): Uint8Array {
  const w = writer();
  const generations = options.generations ?? gens;
  const nodes = options.nodes ?? [];
  w.raw('VSM2');
  w.u16(options.version ?? 2);
  w.u16(options.width ?? 200);
  w.u16(options.height ?? 100);
  w.u16(options.focus ?? 7);
  w.u16(nodes.length);
  w.u8(generations.screen_id);
  w.u32(generations.topology_gen);
  w.u32(generations.viewport_gen);
  w.u32(generations.layout_gen);
  w.u32(generations.state_epoch);
  for (const node of nodes) {
    writeSemanticNode(w, node);
  }
  return w.bytes();
}

function encodeSemanticDelta(options: {
  width?: number;
  height?: number;
  focus?: number;
  generations?: Generations;
  changed?: TestSemanticNode[];
  removed?: bigint[];
  deltaVersion?: number;
  version?: number;
}): Uint8Array {
  const w = writer();
  const generations = options.generations ?? gens;
  const changed = options.changed ?? [];
  const removed = options.removed ?? [];
  w.raw('VSMD');
  w.u16(options.deltaVersion ?? 1);
  w.u16(options.version ?? 2);
  w.u16(options.width ?? 200);
  w.u16(options.height ?? 100);
  w.u16(options.focus ?? 7);
  w.u8(generations.screen_id);
  w.u32(generations.topology_gen);
  w.u32(generations.viewport_gen);
  w.u32(generations.layout_gen);
  w.u32(generations.state_epoch);
  w.u16(changed.length);
  w.u16(removed.length);
  for (const node of changed) {
    writeSemanticNode(w, node);
  }
  for (const key of removed) {
    w.u64(key);
  }
  return w.bytes();
}

beforeEach(async () => {
  await import('../src/i18n');
  localStorage.setItem('vanling.lang', 'en');
  context = fakeContext();
  vi.stubGlobal('ImageData', FakeImageData);
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(
    () => context as unknown as CanvasRenderingContext2D,
  );
  images.decodeJpegImage.mockReset();
  sceneWasm.created = 0;
  sceneWasm.destroyed = 0;
  sceneWasm.applied = [];
  sceneWasm.resources = [];
  sceneWasm.tiles = [];
  sceneWasm.renderCount = 0;
  sceneWasm.applyResult = true;
  sceneWasm.resourceResult = true;
  sceneWasm.tileResult = true;
  sceneWasm.frame = {
    width: 2,
    height: 2,
    pixels: new Uint8ClampedArray([255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255]),
  };
  images.imageDataToCanvas.mockReset();
  images.decodeJpegImage.mockResolvedValue({
    width: 2,
    height: 2,
    data: new Uint8ClampedArray([255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255]),
  });
  images.imageDataToCanvas.mockReturnValue({ decodedCanvas: true });
});

afterEach(() => {
  cleanup();
  host.options = null;
  host.channel = null;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function setupPointerRect(element: Element, rect = { left: 100, top: 50, width: 400, height: 200 }) {
  element.getBoundingClientRect = () =>
    ({
      ...rect,
      right: rect.left + rect.width,
      bottom: rect.top + rect.height,
      x: rect.left,
      y: rect.top,
      toJSON: () => ({}),
    }) as DOMRect;
}

describe('remote mirror page', () => {
  it('decodes keyframes and RGB565 patches, applies pointer mapping and resets on reconnect', async () => {
    const channel = makeChannel(CAP_RAW565 | CAP_JPEG);
    host.channel = channel;
    page(<RemoteMirrorPage entry={entry} />);
    expect(host.options?.form).toBe('mirror');
    expect(host.options?.capabilities).toBe(CAP_RAW565 | CAP_JPEG | CAP_MIRROR_CONFIG);
    const canvas = screen.getByTestId('remote-mirror-canvas') as HTMLCanvasElement;

    await deliver('keyframe', new Uint8Array([0xff, 0xd8, 0x01, 0xff, 0xd9]));
    expect(canvas.width).toBe(2);
    expect(canvas.height).toBe(2);
    expect(images.decodeJpegImage).toHaveBeenCalledTimes(1);
    expect(context.putImageData).toHaveBeenLastCalledWith(expect.objectContaining({ width: 2 }), 0, 0);

    context.putImageData.mockClear();
    await deliver(
      'raw',
      rawPatch([{ x: 1, y: 0, w: 1, h: 1, pixels: new Uint8Array([0x00, 0x1f]) }]),
    );
    expect(context.putImageData).toHaveBeenCalledTimes(1);
    const patched = context.putImageData.mock.calls[0]![0] as FakeImageData;
    expect(Array.from(patched.data.slice(4, 8))).toEqual([0, 0, 255, 255]);
    expect(Array.from(patched.data.slice(0, 4))).toEqual([255, 0, 0, 255]);

    setupPointerRect(canvas, { left: 100, top: 50, width: 40, height: 20 });
    fireEvent.pointerDown(canvas, { pointerId: 3, clientX: 120, clientY: 60 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(1, 1, 'down', 3);
    fireEvent.pointerMove(canvas, { pointerId: 4, clientX: 100, clientY: 50 });
    expect(channel.sendPointer).toHaveBeenCalledTimes(1);
    fireEvent.pointerMove(canvas, { pointerId: 3, clientX: 100, clientY: 50 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(0, 0, 'move', 3);
    fireEvent.pointerUp(canvas, { pointerId: 3, clientX: 139, clientY: 69 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(1, 1, 'up', 3);

    await deliver('keyframe', new Uint8Array([0xff, 0xd8, 0xff, 0xd9]));
    expect(canvas.width).toBe(2);
    act(() => host.options?.onReady?.({ screen_id: 0, generations: gens, capabilities: 3, session: 1, buttons: [] }));
    expect(canvas.width).toBe(320);
    expect(canvas.height).toBe(240);
    fireEvent.pointerMove(canvas, { pointerId: 3, clientX: 120, clientY: 60 });
    expect(channel.sendPointer).toHaveBeenCalledTimes(3);
  });

  it('drops a held press when device generations advance after a page switch', async () => {
    const channel = makeChannel(CAP_RAW565 | CAP_JPEG);
    host.channel = channel;
    const view = page(<RemoteMirrorPage entry={entry} />);
    const canvas = screen.getByTestId('remote-mirror-canvas') as HTMLCanvasElement;
    setupPointerRect(canvas, { left: 100, top: 50, width: 40, height: 20 });
    fireEvent.pointerDown(canvas, { pointerId: 3, clientX: 120, clientY: 60 });
    expect(channel.sendPointer).toHaveBeenCalledTimes(1);
    const moved: Generations = generationsOf(0, 2, 3, 5, 6);
    host.channel = { ...channel, generations: moved };
    view.rerender(
      <MantineProvider env="test">
        <RemoteMirrorPage entry={entry} />
      </MantineProvider>,
    );
    fireEvent.pointerMove(canvas, { pointerId: 3, clientX: 120, clientY: 60 });
    fireEvent.pointerUp(canvas, { pointerId: 3, clientX: 120, clientY: 60 });
    expect(channel.sendPointer).toHaveBeenCalledTimes(1);
  });

  it('reports invalid keyframes and raw patches then clears the error', async () => {
    host.channel = makeChannel(CAP_RAW565 | CAP_JPEG);
    page(<RemoteMirrorPage entry={entry} />);

    await deliver('keyframe', new Uint8Array([0, 1, 2, 3]));
    expect(images.decodeJpegImage).not.toHaveBeenCalled();
    expect(screen.getByText('Invalid JPEG keyframe')).toBeTruthy();

    await deliver('raw', new Uint8Array([1, 2, 3]));
    expect(screen.getByText('Invalid RAW patch')).toBeTruthy();

    await deliver('keyframe', new Uint8Array([0xff, 0xd8, 0x11, 0xff, 0xd9]));
    expect(screen.queryByText('Invalid JPEG keyframe')).toBeNull();
    expect(screen.queryByText('Invalid RAW patch')).toBeNull();

    await deliver(
      'raw',
      rawPatch([{ x: 2, y: 0, w: 1, h: 1, pixels: new Uint8Array([0x00, 0x1f]) }]),
    );
    expect(screen.getByText('Invalid RAW patch')).toBeTruthy();

    images.decodeJpegImage.mockResolvedValueOnce(null);
    await deliver('keyframe', new Uint8Array([0xff, 0xd8, 0x11, 0xff, 0xd9]));
    expect(screen.getByText('Invalid JPEG keyframe')).toBeTruthy();
  });
});

describe('remote mirror quality and frame-rate controls', () => {
  const configKey = () => remoteMirrorConfigStorageKey(entry.id);

  beforeEach(() => {
    localStorage.removeItem(configKey());
  });

  it('loads persisted settings, exposes effective config and frame readouts', async () => {
    localStorage.setItem(configKey(), JSON.stringify({ quality: 80, max_fps: 12 }));
    const channel: RemoteChannel = {
      ...makeChannel(CAP_RAW565 | CAP_JPEG | CAP_MIRROR_CONFIG),
      mirrorConfig: { quality: 70, max_fps: 20 },
    };
    host.channel = channel;
    page(<RemoteMirrorPage entry={entry} />);
    expect(host.options?.capabilities).toBe(CAP_RAW565 | CAP_JPEG | CAP_MIRROR_CONFIG);
    expect(host.options?.mirrorConfig).toEqual({ quality: 80, max_fps: 12 });
    const quality = screen.getByTestId('remote-mirror-quality') as HTMLInputElement;
    const fps = screen.getByTestId('remote-mirror-max-fps') as HTMLInputElement;
    expect(quality.value).toBe('80');
    expect(fps.value).toBe('12');
    expect(screen.getByTestId('remote-mirror-effective').textContent).toContain(
      'quality 70 · 20 fps',
    );

    fireEvent.change(quality, { target: { value: '75' } });
    fireEvent.change(fps, { target: { value: '9' } });
    expect(JSON.parse(localStorage.getItem(configKey())!)).toEqual({ quality: 75, max_fps: 9 });
    expect(host.options?.mirrorConfig).toEqual({ quality: 75, max_fps: 9 });

    await deliver('keyframe', new Uint8Array([0xff, 0xd8, 0x01, 0xff, 0xd9]));
    await deliver(
      'raw',
      rawPatch([{ x: 0, y: 0, w: 1, h: 1, pixels: new Uint8Array([0x00, 0x1f]) }]),
    );
    const stats = screen.getByTestId('remote-mirror-stats').textContent ?? '';
    expect(stats).toContain('frame 15 B');
    expect(stats).toContain('total 20 B');
  });

  it('disables controls and reports pending config when the device cannot negotiate it', () => {
    host.channel = makeChannel(CAP_RAW565 | CAP_JPEG);
    page(<RemoteMirrorPage entry={entry} />);
    const quality = screen.getByTestId('remote-mirror-quality') as HTMLInputElement;
    const fps = screen.getByTestId('remote-mirror-max-fps') as HTMLInputElement;
    expect(quality.disabled).toBe(true);
    expect(fps.disabled).toBe(true);
    expect(screen.getByTestId('remote-mirror-effective').textContent).toContain(
      'Waiting for effective device config',
    );
  });
});

function semanticNodes(): TestSemanticNode[] {
  return [
    { key: 1n, rect: { x: 0, y: 0, w: 200, h: 100 }, role: 0, tag: 0, text: '' },
    {
      key: 2n,
      rect: { x: 10, y: 20, w: 40, h: 20 },
      role: 2,
      kind: 2,
      tag: 9,
      flags: 1 | 4,
      text: 'OK',
    },
    {
      key: 3n,
      rect: { x: 60, y: 20, w: 40, h: 20 },
      role: 2,
      kind: 2,
      tag: 10,
      flags: 1 | 2 | 4,
      text: 'Off',
    },
    { key: 4n, rect: { x: 10, y: 50, w: 80, h: 16 }, role: 1, tag: 0, text: 'hello' },
  ];
}

describe('remote semantic page', () => {
  it('renders native controls in device geometry, sends focus, IME and mapped pointers', async () => {
    const channel = makeChannel(CAP_SEMANTIC);
    host.channel = channel;
    page(<RemoteSemanticPage entry={entry} />);
    expect(host.options?.form).toBe('semantic');
    expect(host.options?.capabilities).toBe(CAP_SEMANTIC | CAP_SEMANTIC_DELTA);

    await deliver('baseline', encodeSemantic({ nodes: semanticNodes() }));
    const button = screen.getByRole('button', { name: 'OK' });
    const disabled = screen.getByRole('button', { name: 'Off' }) as HTMLButtonElement;
    expect(disabled.disabled).toBe(true);
    expect(disabled.className).toContain('disabled');
    expect(button.className).toContain('focused');
    expect((button as HTMLElement).style.left).toBe('10px');
    expect((button as HTMLElement).style.top).toBe('20px');
    expect((button as HTMLElement).style.width).toBe('40px');
    expect((button as HTMLElement).style.height).toBe('20px');
    expect(screen.getByText('hello')).toBeTruthy();
    expect(screen.getByText('Focus tag 7')).toBeTruthy();

    fireEvent.pointerDown(button);
    expect(channel.sendFocus).toHaveBeenLastCalledWith(9);
    fireEvent.focus(button);
    expect(channel.sendFocus).toHaveBeenCalledTimes(2);
    fireEvent.pointerDown(disabled);
    fireEvent.focus(disabled);
    expect(channel.sendFocus).toHaveBeenCalledTimes(2);

    const input = screen.getByLabelText('IME text') as HTMLInputElement;
    fireEvent.change(input, { target: { value: 'x'.repeat(600) } });
    expect(input.value).toHaveLength(512);
    expect(channel.sendIme).toHaveBeenLastCalledWith('x'.repeat(512));
    fireEvent.change(input, { target: { value: 'héllo' } });
    expect(channel.sendIme).toHaveBeenLastCalledWith('héllo');

    const surface = screen.getByTestId('remote-semantic-surface');
    setupPointerRect(surface, { left: 100, top: 50, width: 400, height: 200 });
    fireEvent.pointerDown(surface, { pointerId: 5, clientX: 300, clientY: 100 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(100, 25, 'down', 5);
    fireEvent.pointerMove(surface, { pointerId: 5, clientX: 100, clientY: 50 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(0, 0, 'move', 5);
    fireEvent.pointerUp(surface, { pointerId: 5, clientX: 300, clientY: 100 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(100, 25, 'up', 5);
  });

  it('rejects invalid snapshots and clears state on reconnect', async () => {
    host.channel = makeChannel(CAP_SEMANTIC);
    page(<RemoteSemanticPage entry={entry} />);

    await deliver('baseline', new Uint8Array([1, 2, 3]));
    expect(screen.getByText('Invalid semantic snapshot')).toBeTruthy();
    await deliver('baseline', encodeSemantic({ version: 3, nodes: semanticNodes() }));
    expect(screen.getByText('Invalid semantic snapshot')).toBeTruthy();

    await deliver('baseline', encodeSemantic({ nodes: semanticNodes() }));
    expect(screen.queryByText('Invalid semantic snapshot')).toBeNull();
    expect(screen.getByRole('button', { name: 'OK' })).toBeTruthy();

    const input = screen.getByLabelText('IME text') as HTMLInputElement;
    fireEvent.change(input, { target: { value: 'draft' } });
    act(() => host.options?.onReady?.({ screen_id: 0, generations: gens, capabilities: 32, session: 1, buttons: [] }));
    expect(screen.queryByRole('button', { name: 'OK' })).toBeNull();
    expect(screen.getByText('Waiting for the first frame…')).toBeTruthy();
    expect((screen.getByLabelText('IME text') as HTMLInputElement).value).toBe('');

    await deliver('baseline', encodeSemantic({ nodes: semanticNodes() }));
    expect(screen.getByRole('button', { name: 'OK' })).toBeTruthy();
  });

  it('renders a nested clipped semantic tree with native controls and device-validated ops', async () => {
    const channel = makeChannel(CAP_SEMANTIC);
    host.channel = channel;
    page(<RemoteSemanticPage entry={entry} />);
    await deliver(
      'baseline',
      encodeSemantic({
        nodes: [
          { key: 1n, rect: { x: 0, y: 0, w: 200, h: 100 }, role: 0, tag: 0, text: '' },
          {
            key: 2n,
            parent: 1n,
            rect: { x: 5, y: 5, w: 180, h: 80 },
            clip: { x: 5, y: 5, w: 180, h: 80 },
            role: 0,
            tag: 0,
            flags: 32,
            text: '',
          },
          {
            key: 3n,
            parent: 2n,
            rect: { x: 10, y: 10, w: 60, h: 20 },
            role: 2,
            kind: 2,
            tag: 30,
            flags: 1,
            text: 'OK',
          },
          {
            key: 4n,
            parent: 3n,
            rect: { x: 10, y: 10, w: 60, h: 20 },
            role: 1,
            tag: 0,
            text: 'OK',
          },
          {
            key: 5n,
            parent: 2n,
            rect: { x: 10, y: 40, w: 30, h: 20 },
            role: 2,
            kind: 3,
            tag: 31,
            flags: 1 | 8,
            number: 1,
            text: 'Lamp',
          },
          {
            key: 6n,
            parent: 2n,
            rect: { x: 50, y: 40, w: 60, h: 20 },
            role: 2,
            kind: 6,
            tag: 32,
            flags: 1,
            number: 60,
            text: 'Speed',
          },
          {
            key: 7n,
            parent: 2n,
            rect: { x: 10, y: 65, w: 100, h: 20 },
            role: 2,
            kind: 7,
            tag: 33,
            flags: 1,
            text: 'Name',
            value: 'draft',
          },
          {
            key: 8n,
            parent: 2n,
            rect: { x: 120, y: 65, w: 60, h: 20 },
            role: 2,
            kind: 8,
            tag: 34,
            flags: 1,
            number: 1,
            text: 'Two',
            value: 'Two',
          },
        ],
      }),
    );

    const surface = screen.getByTestId('remote-semantic-surface');
    const clipped = surface.querySelector('[data-clipped="true"]') as HTMLElement;
    expect(clipped.style.overflow).toBe('hidden');
    expect(clipped.style.left).toBe('5px');
    expect(screen.getAllByText('OK')).toHaveLength(1);
    const button = screen.getByRole('button', { name: 'OK' });
    expect(button.style.left).toBe('5px');
    expect(button.style.top).toBe('5px');

    fireEvent.click(button);
    expect(channel.sendSemanticOp).toHaveBeenLastCalledWith(30, { op: 'activate' });

    const toggle = screen.getByRole('switch', { name: 'Lamp' }) as HTMLInputElement;
    expect(toggle.checked).toBe(true);
    fireEvent.click(toggle);
    expect(channel.sendSemanticOp).toHaveBeenLastCalledWith(31, { op: 'set-value', value: 0 });

    const slider = screen.getByRole('slider', { name: 'Speed' }) as HTMLInputElement;
    fireEvent.change(slider, { target: { value: '75' } });
    expect(channel.sendSemanticOp).toHaveBeenLastCalledWith(32, { op: 'set-value', value: 75 });

    const name = screen.getByRole('textbox', { name: 'Name' }) as HTMLInputElement;
    expect(name.value).toBe('draft');
    fireEvent.focus(name);
    expect(channel.sendFocus).toHaveBeenLastCalledWith(33);
    fireEvent.change(name, { target: { value: 'next' } });
    fireEvent.blur(name);
    expect(channel.sendSemanticOp).toHaveBeenLastCalledWith(33, {
      op: 'text-commit',
      text: 'next',
    });

    const select = screen.getByRole('combobox', { name: 'Two' }) as HTMLSelectElement;
    fireEvent.change(select, { target: { value: '0' } });
    expect(channel.sendSemanticOp).toHaveBeenLastCalledWith(34, { op: 'set-value', value: 0 });
  });

  it('applies node-level semantic deltas against the acknowledged baseline', async () => {
    const channel = makeChannel(CAP_SEMANTIC | CAP_SEMANTIC_DELTA);
    host.channel = channel;
    page(<RemoteSemanticPage entry={entry} />);
    const nodes = semanticNodes();
    await deliver('baseline', encodeSemantic({ nodes }));
    expect(screen.getByRole('button', { name: 'OK' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Off' })).toBeTruthy();

    await deliver(
      'patch',
      encodeSemanticDelta({
        changed: [
          { ...nodes[1]!, flags: 1, text: 'Updated' },
          {
            key: 5n,
            rect: { x: 120, y: 20, w: 50, h: 20 },
            role: 2,
            kind: 2,
            tag: 11,
            flags: 1,
            text: 'Added',
          },
        ],
        removed: [3n],
      }),
    );
    expect(screen.getByRole('button', { name: 'Updated' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Added' })).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Off' })).toBeNull();

    await deliver('patch', encodeSemanticDelta({ changed: [] }));
    expect(screen.queryByText('Invalid semantic snapshot')).toBeNull();

    act(() =>
      host.options?.onReady?.({
        screen_id: 0,
        generations: gens,
        capabilities: CAP_SEMANTIC | CAP_SEMANTIC_DELTA,
        session: 2,
        buttons: [],
      }),
    );
    await deliver(
      'patch',
      encodeSemanticDelta({
        changed: [{ ...nodes[1]!, text: 'Orphan' }],
      }),
    );
    expect(screen.getByText('Invalid semantic snapshot')).toBeTruthy();
  });
});

describe('remote scene page', () => {
  it('keeps the renderer alive after StrictMode setup-cleanup-setup', async () => {
    host.channel = makeChannel(CAP_SCENE);
    page(
      <StrictMode>
        <RemoteScenePage entry={entry} />
      </StrictMode>,
    );
    await deliver('baseline', snapshotChunk(0, 1, new Uint8Array([1, 2, 3])));
    expect(sceneWasm.created).toBe(1);
    expect(sceneWasm.destroyed).toBe(0);
    expect(sceneWasm.applied).toHaveLength(1);
    expect(context.putImageData).toHaveBeenCalledTimes(1);
    expect(screen.queryByText('Scene renderer unavailable')).toBeNull();
  });

  it('reassembles snapshot chunks and presents canonical WASM pixels without Canvas drawing', async () => {
    const channel = makeChannel(CAP_SCENE);
    host.channel = channel;
    page(<RemoteScenePage entry={entry} />);
    expect(host.options?.form).toBe('scene');
    expect(host.options?.capabilities).toBe(CAP_SCENE | CAP_SCENE_TILES);

    const baseline = new Uint8Array([1, 2, 3, 4, 5, 6]);
    await deliver('baseline', snapshotChunk(0, 3, baseline.subarray(0, 2)));
    await deliver('baseline', snapshotChunk(1, 3, baseline.subarray(2, 4)));
    expect(sceneWasm.applied).toHaveLength(0);
    expect(sceneWasm.destroyed).toBe(0);
    await deliver('baseline', snapshotChunk(2, 3, baseline.subarray(4)));

    expect(sceneWasm.created).toBe(1);
    expect(sceneWasm.applied).toHaveLength(1);
    expect(Array.from(sceneWasm.applied[0]!)).toEqual(Array.from(baseline));
    expect(sceneWasm.renderCount).toBe(1);
    const canvas = screen.getByTestId('remote-scene-canvas') as HTMLCanvasElement;
    expect(canvas.width).toBe(2);
    expect(canvas.height).toBe(2);
    expect(context.putImageData).toHaveBeenCalledTimes(1);
    const presented = context.putImageData.mock.calls[0]![0] as FakeImageData;
    expect(presented.width).toBe(2);
    expect(presented.height).toBe(2);
    expect(Array.from(presented.data)).toEqual([255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255]);
    expect(context.fillText).not.toHaveBeenCalled();
    expect(context.fillRect).not.toHaveBeenCalled();
    expect(context.strokeRect).not.toHaveBeenCalled();
    expect(context.drawImage).not.toHaveBeenCalled();
    expect(context.clearRect).not.toHaveBeenCalled();

    sceneWasm.frame = { width: 40, height: 30, pixels: new Uint8ClampedArray(40 * 30 * 4) };
    const delta = new Uint8Array([9, 8, 7]);
    await deliver('patch', snapshotChunk(0, 1, delta));
    expect(sceneWasm.applied).toHaveLength(2);
    expect(Array.from(sceneWasm.applied[1]!)).toEqual(Array.from(delta));
    expect(context.putImageData).toHaveBeenCalledTimes(2);
    expect(canvas.width).toBe(40);
    expect(canvas.height).toBe(30);
    expect(context.fillText).not.toHaveBeenCalled();
    expect(context.fillRect).not.toHaveBeenCalled();
  });

  it('reassembles real image resource chunks and renders through the shared runtime', async () => {
    host.channel = makeChannel(CAP_SCENE);
    page(<RemoteScenePage entry={entry} />);
    sceneWasm.frame = null;

    const rgb565 = new Uint8Array([0xf8, 0x00, 0x00, 0x1f, 0xf8, 0x00, 0x00, 0x1f]);
    await deliver(
      'resource',
      resourceChunk({ hash: 42, width: 2, height: 2, index: 0, count: 2, bytes: rgb565.subarray(0, 4) }),
    );
    expect(sceneWasm.resources).toHaveLength(0);
    await deliver(
      'resource',
      resourceChunk({ hash: 42, width: 2, height: 2, index: 1, count: 2, bytes: rgb565.subarray(4) }),
    );
    expect(sceneWasm.resources).toHaveLength(1);
    expect(sceneWasm.resources[0]).toEqual({
      hash: 42,
      kind: 2,
      width: 2,
      height: 2,
      bytes: rgb565,
    });
    expect(context.putImageData).not.toHaveBeenCalled();

    sceneWasm.frame = {
      width: 64,
      height: 32,
      pixels: new Uint8ClampedArray(64 * 32 * 4),
    };
    await deliver('baseline', snapshotChunk(0, 1, new Uint8Array([1, 2, 3])));
    expect(context.putImageData).toHaveBeenCalledTimes(1);
    const canvas = screen.getByTestId('remote-scene-canvas') as HTMLCanvasElement;
    expect(canvas.width).toBe(64);
    expect(canvas.height).toBe(32);
  });

  it('patches bounded RGB565 resource tiles and presents after tile chunks', async () => {
    host.channel = makeChannel(CAP_SCENE | CAP_SCENE_TILES);
    page(<RemoteScenePage entry={entry} />);
    sceneWasm.frame = {
      width: 8,
      height: 8,
      pixels: new Uint8ClampedArray(8 * 8 * 4),
    };

    const rgb565 = new Uint8Array(8);
    await deliver(
      'resource',
      resourceChunk({ hash: 42, width: 2, height: 2, index: 0, count: 1, bytes: rgb565 }),
    );
    expect(sceneWasm.resources).toHaveLength(1);
    expect(context.putImageData).toHaveBeenCalledTimes(1);
    context.putImageData.mockClear();

    const tile = new Uint8Array([0xf8, 0x00]);
    await deliver(
      'resource',
      resourceChunk({
        hash: 42,
        kind: 4,
        width: 2,
        height: 2,
        index: 0,
        count: 1,
        tile: { x: 1, y: 0, w: 1, h: 1 },
        bytes: tile,
      }),
    );
    expect(sceneWasm.tiles).toEqual([
      {
        hash: 42,
        width: 2,
        height: 2,
        x: 1,
        y: 0,
        w: 1,
        h: 1,
        bytes: tile,
      },
    ]);
    expect(context.putImageData).toHaveBeenCalledTimes(1);

    sceneWasm.tileResult = false;
    await deliver(
      'resource',
      resourceChunk({
        hash: 42,
        kind: 4,
        width: 2,
        height: 2,
        index: 0,
        count: 1,
        tile: { x: 0, y: 0, w: 1, h: 1 },
        bytes: tile,
      }),
    );
    expect(screen.getByText('Invalid scene resource')).toBeTruthy();
    expect(context.putImageData).toHaveBeenCalledTimes(1);
    sceneWasm.tileResult = true;
  });

  it('reports invalid chunks and renderer failures and recovers', async () => {
    host.channel = makeChannel(CAP_SCENE);
    page(<RemoteScenePage entry={entry} />);

    await deliver('baseline', new Uint8Array([1, 2, 3]));
    expect(screen.getByText('Invalid scene chunk')).toBeTruthy();
    await deliver('baseline', snapshotChunk(1, 2, new Uint8Array([1])));
    await deliver('baseline', snapshotChunk(1, 3, new Uint8Array([1])));
    expect(screen.getByText('Inconsistent scene chunks')).toBeTruthy();
    await deliver('resource', new Uint8Array([1, 2]));
    expect(screen.getByText('Invalid scene resource')).toBeTruthy();

    sceneWasm.applyResult = false;
    await deliver('baseline', snapshotChunk(0, 1, new Uint8Array([1, 2, 3])));
    expect(screen.getByText('Invalid scene snapshot')).toBeTruthy();
    sceneWasm.applyResult = true;
    sceneWasm.frame = { width: 10, height: 10, pixels: new Uint8ClampedArray(400) };
    await deliver('baseline', snapshotChunk(0, 1, new Uint8Array([1, 2, 3])));
    expect(screen.queryByText('Invalid scene snapshot')).toBeNull();
    expect(context.putImageData).toHaveBeenCalledTimes(1);

    sceneWasm.resourceResult = false;
    await deliver(
      'resource',
      resourceChunk({ hash: 44, width: 2, height: 2, index: 0, count: 1, bytes: new Uint8Array(8) }),
    );
    expect(screen.getByText('Invalid scene resource')).toBeTruthy();
    sceneWasm.resourceResult = true;
    await deliver(
      'resource',
      resourceChunk({ hash: 44, width: 2, height: 2, index: 0, count: 1, bytes: new Uint8Array(8) }),
    );
    expect(screen.queryByText('Invalid scene resource')).toBeNull();
  });

  it('maps scene pointers in device pixels and resets renderer state on reconnect', async () => {
    const channel = makeChannel(CAP_SCENE);
    host.channel = channel;
    page(<RemoteScenePage entry={entry} />);
    sceneWasm.frame = { width: 320, height: 240, pixels: new Uint8ClampedArray(320 * 240 * 4) };

    await deliver('baseline', snapshotChunk(0, 1, new Uint8Array([1, 2, 3])));
    const canvas = screen.getByTestId('remote-scene-canvas') as HTMLCanvasElement;
    setupPointerRect(canvas, { left: 100, top: 50, width: 640, height: 480 });
    fireEvent.pointerDown(canvas, { pointerId: 7, clientX: 420, clientY: 290 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(160, 120, 'down', 7);
    fireEvent.pointerMove(canvas, { pointerId: 7, clientX: 741, clientY: 531 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(319, 239, 'move', 7);
    fireEvent.pointerUp(canvas, { pointerId: 7, clientX: 100, clientY: 50 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(0, 0, 'up', 7);

    context.putImageData.mockClear();
    await act(async () => {
      host.options?.onReady?.({ screen_id: 0, generations: gens, capabilities: CAP_SCENE, session: 1, buttons: [] });
      await Promise.resolve();
    });
    expect(sceneWasm.destroyed).toBe(1);
    expect(sceneWasm.created).toBe(2);
    expect(canvas.width).toBe(320);
    expect(canvas.height).toBe(240);
    expect(context.clearRect).not.toHaveBeenCalled();
    expect(context.putImageData).not.toHaveBeenCalled();

    sceneWasm.frame = { width: 50, height: 20, pixels: new Uint8ClampedArray(50 * 20 * 4) };
    await deliver('baseline', snapshotChunk(0, 1, new Uint8Array([4, 5, 6])));
    expect(context.putImageData).toHaveBeenCalledTimes(1);
    expect(canvas.width).toBe(50);
    expect(canvas.height).toBe(20);
    const before = (channel.sendPointer as ReturnType<typeof vi.fn>).mock.calls.length;
    fireEvent.pointerMove(canvas, { pointerId: 7, clientX: 420, clientY: 290 });
    expect((channel.sendPointer as ReturnType<typeof vi.fn>).mock.calls.length).toBe(before);
  });
});


describe('remote shared scrollable local viewport', () => {
  const viewportKey = (form: 'mirror' | 'semantic' | 'scene') =>
    remoteViewportStorageKey(entry.id, form);

  beforeEach(() => {
    localStorage.removeItem(viewportKey('mirror'));
    localStorage.removeItem(viewportKey('semantic'));
    localStorage.removeItem(viewportKey('scene'));
  });

  it('resizes the mirror display locally while keeping device coordinates and scroll mode', async () => {
    const channel = makeChannel(CAP_RAW565 | CAP_JPEG);
    host.channel = channel;
    const view = page(<RemoteMirrorPage entry={entry} />);
    const scroll = screen.getByTestId('remote-viewport-mirror');
    expect(scroll.className).toContain('remote-viewport-scroll');
    expect(scroll.tabIndex).toBe(0);
    const stage = screen.getByTestId('remote-stage-mirror');
    expect(stage.style.width).toBe('320px');
    expect(stage.style.height).toBe('240px');

    fireEvent.change(screen.getByTestId('remote-size-mirror-width'), {
      target: { value: '640' },
    });
    fireEvent.change(screen.getByTestId('remote-size-mirror-height'), {
      target: { value: '480' },
    });
    expect(stage.style.width).toBe('640px');
    expect(stage.style.height).toBe('480px');
    expect(JSON.parse(localStorage.getItem(viewportKey('mirror'))!)).toEqual({
      width: 640,
      height: 480,
    });

    const canvas = screen.getByTestId('remote-mirror-canvas') as HTMLCanvasElement;
    expect(canvas.width).toBe(320);
    expect(canvas.height).toBe(240);
    setupPointerRect(canvas, { left: 0, top: 0, width: 640, height: 480 });
    fireEvent.pointerDown(canvas, { pointerId: 9, clientX: 320, clientY: 240 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(160, 120, 'down', 9);
    fireEvent.pointerUp(canvas, { pointerId: 9, clientX: 639, clientY: 479 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(319, 239, 'up', 9);

    fireEvent.click(screen.getByRole('button', { name: 'Touch scroll' }));
    expect(scroll.className).toContain('scroll-touch');
    const calls = (channel.sendPointer as ReturnType<typeof vi.fn>).mock.calls.length;
    fireEvent.pointerDown(canvas, { pointerId: 10, clientX: 320, clientY: 240 });
    fireEvent.pointerMove(canvas, { pointerId: 10, clientX: 400, clientY: 300 });
    fireEvent.pointerUp(canvas, { pointerId: 10, clientX: 400, clientY: 300 });
    expect((channel.sendPointer as ReturnType<typeof vi.fn>).mock.calls.length).toBe(calls);

    fireEvent.click(screen.getByRole('button', { name: 'Touch scroll' }));
    fireEvent.pointerDown(canvas, { pointerId: 11, clientX: 320, clientY: 240 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(160, 120, 'down', 11);

    view.unmount();
    page(<RemoteMirrorPage entry={entry} />);
    expect(screen.getByTestId('remote-stage-mirror').style.width).toBe('640px');
    expect(screen.getByTestId('remote-stage-mirror').style.height).toBe('480px');
  });

  it('scales and scrolls semantic controls locally without changing device geometry', async () => {
    const channel = makeChannel(CAP_SEMANTIC);
    host.channel = channel;
    page(<RemoteSemanticPage entry={entry} />);
    await deliver('baseline', encodeSemantic({ nodes: semanticNodes() }));
    const stage = screen.getByTestId('remote-stage-semantic');
    expect(stage.style.width).toBe('200px');
    expect(stage.style.height).toBe('100px');

    fireEvent.change(screen.getByTestId('remote-size-semantic-width'), {
      target: { value: '400' },
    });
    fireEvent.change(screen.getByTestId('remote-size-semantic-height'), {
      target: { value: '300' },
    });
    expect(stage.style.width).toBe('400px');
    expect(stage.style.height).toBe('300px');
    expect(JSON.parse(localStorage.getItem(viewportKey('semantic'))!)).toEqual({
      width: 400,
      height: 300,
    });

    const surface = screen.getByTestId('remote-semantic-surface');
    expect((surface as HTMLElement).style.width).toBe('200px');
    expect((surface as HTMLElement).style.height).toBe('100px');
    expect((surface as HTMLElement).style.transform).toBe('scale(2, 3)');
    setupPointerRect(surface, { left: 0, top: 0, width: 400, height: 300 });
    fireEvent.pointerDown(surface, { pointerId: 21, clientX: 200, clientY: 150 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(100, 50, 'down', 21);
    fireEvent.pointerUp(surface, { pointerId: 21, clientX: 400, clientY: 300 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(199, 99, 'up', 21);

    fireEvent.click(screen.getByRole('button', { name: 'Touch scroll' }));
    expect(screen.getByTestId('remote-viewport-semantic').className).toContain('scroll-touch');
    const calls = (channel.sendPointer as ReturnType<typeof vi.fn>).mock.calls.length;
    fireEvent.pointerDown(surface, { pointerId: 22, clientX: 200, clientY: 150 });
    fireEvent.pointerMove(surface, { pointerId: 22, clientX: 210, clientY: 160 });
    fireEvent.pointerUp(surface, { pointerId: 22, clientX: 210, clientY: 160 });
    expect((channel.sendPointer as ReturnType<typeof vi.fn>).mock.calls.length).toBe(calls);
  });

  it('resizes and scrolls the scene display without changing canonical frame pixels or mapping', async () => {
    const channel = makeChannel(CAP_SCENE);
    host.channel = channel;
    page(<RemoteScenePage entry={entry} />);
    sceneWasm.frame = { width: 320, height: 240, pixels: new Uint8ClampedArray(320 * 240 * 4) };
    await deliver('baseline', snapshotChunk(0, 1, new Uint8Array([1, 2, 3])));
    const stage = screen.getByTestId('remote-stage-scene');
    expect(stage.style.width).toBe('320px');
    expect(stage.style.height).toBe('240px');

    fireEvent.change(screen.getByTestId('remote-size-scene-width'), {
      target: { value: '640' },
    });
    fireEvent.change(screen.getByTestId('remote-size-scene-height'), {
      target: { value: '480' },
    });
    expect(stage.style.width).toBe('640px');
    expect(stage.style.height).toBe('480px');
    expect(JSON.parse(localStorage.getItem(viewportKey('scene'))!)).toEqual({
      width: 640,
      height: 480,
    });

    const canvas = screen.getByTestId('remote-scene-canvas') as HTMLCanvasElement;
    expect(canvas.width).toBe(320);
    expect(canvas.height).toBe(240);
    setupPointerRect(canvas, { left: 100, top: 50, width: 640, height: 480 });
    fireEvent.pointerDown(canvas, { pointerId: 31, clientX: 420, clientY: 290 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(160, 120, 'down', 31);
    fireEvent.pointerUp(canvas, { pointerId: 31, clientX: 740, clientY: 530 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(319, 239, 'up', 31);

    fireEvent.click(screen.getByRole('button', { name: 'Touch scroll' }));
    expect(screen.getByTestId('remote-viewport-scene').className).toContain('scroll-touch');
    const calls = (channel.sendPointer as ReturnType<typeof vi.fn>).mock.calls.length;
    fireEvent.pointerDown(canvas, { pointerId: 32, clientX: 420, clientY: 290 });
    fireEvent.pointerMove(canvas, { pointerId: 32, clientX: 430, clientY: 300 });
    fireEvent.pointerUp(canvas, { pointerId: 32, clientX: 430, clientY: 300 });
    expect((channel.sendPointer as ReturnType<typeof vi.fn>).mock.calls.length).toBe(calls);
  });
});

describe('remote physical-button replicas', () => {
  it('hides the replica when the device reports no buttons', () => {
    host.channel = makeChannel(CAP_RAW565 | CAP_JPEG);
    page(<RemoteMirrorPage entry={entry} />);
    expect(screen.queryByRole('group', { name: 'Physical buttons' })).toBeNull();
    expect(screen.queryByTestId('remote-button-0')).toBeNull();
  });

  it('renders reported buttons and sends only raw down/up edges', () => {
    const channel = {
      ...makeChannel(CAP_RAW565 | CAP_JPEG),
      buttons: [
        { id: 0, label: 'Boot' },
        { id: 2, label: 'Key B' },
      ],
    };
    host.channel = channel;
    page(<RemoteMirrorPage entry={entry} />);
    expect(screen.getByRole('group', { name: 'Physical buttons' })).toBeTruthy();
    const boot = screen.getByTestId('remote-button-0');
    expect(boot.getAttribute('aria-label')).toBe('Press or release Boot');
    fireEvent.pointerDown(boot, { pointerId: 1 });
    expect(channel.sendButton).toHaveBeenLastCalledWith(0, 'down');
    expect(boot.getAttribute('aria-pressed')).toBe('true');
    fireEvent.pointerUp(boot, { pointerId: 1 });
    expect(channel.sendButton).toHaveBeenLastCalledWith(0, 'up');
    expect(boot.getAttribute('aria-pressed')).toBe('false');
    expect((channel.sendButton as ReturnType<typeof vi.fn>).mock.calls).toEqual([
      [0, 'down'],
      [0, 'up'],
    ]);

    fireEvent.keyDown(boot, { key: ' ' });
    expect(channel.sendButton).toHaveBeenLastCalledWith(0, 'down');
    fireEvent.blur(boot);
    expect(channel.sendButton).toHaveBeenLastCalledWith(0, 'up');
  });

  it('releases the held visual on disconnect and generation changes without a stale up', () => {
    const channel = {
      ...makeChannel(CAP_RAW565 | CAP_JPEG),
      buttons: [{ id: 0, label: 'Boot' }],
    };
    host.channel = channel;
    const view = page(<RemoteMirrorPage entry={entry} />);
    const boot = screen.getByTestId('remote-button-0');
    fireEvent.pointerDown(boot, { pointerId: 1 });
    expect(boot.getAttribute('aria-pressed')).toBe('true');

    host.channel = { ...channel, status: 'closed' };
    view.rerender(
      <MantineProvider env="test">
        <RemoteMirrorPage entry={entry} />
      </MantineProvider>,
    );
    expect(screen.getByTestId('remote-button-0').getAttribute('aria-pressed')).toBe('false');
    expect((screen.getByTestId('remote-button-0') as HTMLButtonElement).disabled).toBe(true);
    expect(channel.sendButton).toHaveBeenCalledTimes(1);

    host.channel = { ...channel, generations: { ...gens, state_epoch: 9 } };
    view.rerender(
      <MantineProvider env="test">
        <RemoteMirrorPage entry={entry} />
      </MantineProvider>,
    );
    fireEvent.pointerDown(screen.getByTestId('remote-button-0'), { pointerId: 2 });
    const before = (channel.sendButton as ReturnType<typeof vi.fn>).mock.calls.length;
    host.channel = { ...channel, generations: { ...gens, state_epoch: 10 } };
    view.rerender(
      <MantineProvider env="test">
        <RemoteMirrorPage entry={entry} />
      </MantineProvider>,
    );
    expect(screen.getByTestId('remote-button-0').getAttribute('aria-pressed')).toBe('false');
    expect((channel.sendButton as ReturnType<typeof vi.fn>).mock.calls.length).toBe(before);

    fireEvent.pointerDown(screen.getByTestId('remote-button-0'), { pointerId: 3 });
    view.unmount();
    expect(channel.sendButton).toHaveBeenLastCalledWith(0, 'up');
  });
});
