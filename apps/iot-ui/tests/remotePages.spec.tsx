import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { RemoteMirrorPage } from '../src/pages/RemoteMirrorPage';
import { RemoteSemanticPage } from '../src/pages/RemoteSemanticPage';
import { RemoteScenePage } from '../src/pages/RemoteScenePage';
import {
  CAP_JPEG,
  CAP_RAW565,
  CAP_SCENE,
  CAP_SEMANTIC,
  generationsOf,
  type Generations,
} from '../src/remoteProtocol';
import type { RealtimeFrame, RemoteChannelOptions } from '../src/remoteChannel';
import type { RemoteChannel } from '../src/remoteChannel';
import { makeEntry } from './fixtures';

const host = vi.hoisted(() => ({
  options: null as RemoteChannelOptions | null,
  channel: null as RemoteChannel | null,
}));

const images = vi.hoisted(() => ({
  decodeJpegImage: vi.fn(),
  imageDataToCanvas: vi.fn(),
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
    reconnect: vi.fn(),
    detach: vi.fn(),
    sendPointer: vi.fn(() => true),
    sendFocus: vi.fn(() => true),
    sendIme: vi.fn(() => true),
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
      version: 1,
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

function writeRun(w: ReturnType<typeof writer>, text: string, color = 0xff00_0000, size = 12) {
  w.u32(1);
  w.u32(color);
  w.u16(size);
  const bytes = new TextEncoder().encode(text);
  w.u16(bytes.length);
  w.raw(bytes);
  w.u16(0);
}

function writeRect(w: ReturnType<typeof writer>, rect: TestRect) {
  w.i32(rect.x);
  w.i32(rect.y);
  w.i32(rect.w);
  w.i32(rect.h);
}

type TestSceneNode =
  | { id: number; key?: bigint; rect: TestRect; group: number[] }
  | {
      id: number;
      key?: bigint;
      rect: TestRect;
      ops: Array<
        | { op: 'fillRect'; rect: TestRect; color: number }
        | { op: 'image'; rect: TestRect; resource: number }
        | { op: 'text'; rect: TestRect; text: string }
      >;
    }
  | { id: number; key?: bigint; rect: TestRect; text: string }
  | { id: number; key?: bigint; rect: TestRect; image: number }
  | { id: number; key?: bigint; rect: TestRect; bitmap: number; width: number; height: number };

interface TestResource {
  hash: number;
  kind: 0 | 1 | 2 | 3;
  len?: number;
  width?: number;
  height?: number;
}

function encodeScenePatch(options: {
  full?: boolean;
  nodes?: TestSceneNode[];
  removed?: number[];
  resources?: TestResource[];
}): Uint8Array {
  const w = writer();
  w.raw('VSC1');
  w.u8(options.full === false ? 0 : 1);
  const nodes = options.nodes ?? [];
  const removed = options.removed ?? [];
  const resources = options.resources ?? [];
  w.u16(nodes.length);
  w.u16(removed.length);
  w.u16(resources.length);
  for (const node of nodes) {
    w.u32(node.id);
    w.u64(node.key ?? BigInt(node.id));
    writeRect(w, node.rect);
    if ('group' in node) {
      w.u8(0);
      w.u16(node.group.length);
      for (const child of node.group) w.u32(child);
    } else if ('ops' in node) {
      w.u8(1);
      w.u16(node.ops.length);
      for (const op of node.ops) {
        if (op.op === 'fillRect') {
          w.u8(0);
          writeRect(w, op.rect);
          w.u32(op.color);
        } else if (op.op === 'image') {
          w.u8(4);
          writeRect(w, op.rect);
          w.u32(op.resource);
        } else {
          w.u8(5);
          writeRect(w, op.rect);
          writeRun(w, op.text);
        }
      }
    } else if ('text' in node) {
      w.u8(2);
      writeRun(w, node.text);
    } else if ('image' in node) {
      w.u8(3);
      w.u32(node.image);
    } else {
      w.u8(4);
      w.u32(node.bitmap);
      w.u16(node.width);
      w.u16(node.height);
    }
  }
  for (const id of removed) w.u32(id);
  for (const resource of resources) {
    w.u32(resource.hash);
    w.u8(resource.kind);
    w.u32(resource.len ?? 0);
    w.u16(resource.width ?? 0);
    w.u16(resource.height ?? 0);
  }
  return w.bytes();
}

function resourceFrame(hash: number, bytes: Uint8Array): Uint8Array {
  const out = new Uint8Array(4 + bytes.length);
  new DataView(out.buffer).setUint32(0, hash, true);
  out.set(bytes, 4);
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
  role: 0 | 1 | 2 | 3;
  tag: number;
  flags?: number;
  text: string;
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
  w.raw('VSM1');
  w.u16(options.version ?? 1);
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
    w.u64(node.key);
    w.u64(node.parent ?? 0xffff_ffff_ffff_ffffn);
    writeRect(w, node.rect);
    w.u8(node.role);
    w.u16(node.tag);
    w.u8(node.flags ?? 0);
    const text = new TextEncoder().encode(node.text);
    w.u16(text.length);
    w.raw(text);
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
    expect(host.options?.capabilities).toBe(CAP_RAW565 | CAP_JPEG);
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
    act(() => host.options?.onReady?.({ screen_id: 0, generations: gens, capabilities: 3, session: 1 }));
    expect(canvas.width).toBe(320);
    expect(canvas.height).toBe(240);
    fireEvent.pointerMove(canvas, { pointerId: 3, clientX: 120, clientY: 60 });
    expect(channel.sendPointer).toHaveBeenCalledTimes(3);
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

function semanticNodes(): TestSemanticNode[] {
  return [
    { key: 1n, rect: { x: 0, y: 0, w: 200, h: 100 }, role: 0, tag: 0, text: '' },
    { key: 2n, rect: { x: 10, y: 20, w: 40, h: 20 }, role: 2, tag: 9, flags: 1 | 4, text: 'OK' },
    {
      key: 3n,
      rect: { x: 60, y: 20, w: 40, h: 20 },
      role: 2,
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
    expect(host.options?.capabilities).toBe(CAP_SEMANTIC);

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
    await deliver('baseline', encodeSemantic({ version: 2, nodes: semanticNodes() }));
    expect(screen.getByText('Invalid semantic snapshot')).toBeTruthy();

    await deliver('baseline', encodeSemantic({ nodes: semanticNodes() }));
    expect(screen.queryByText('Invalid semantic snapshot')).toBeNull();
    expect(screen.getByRole('button', { name: 'OK' })).toBeTruthy();

    const input = screen.getByLabelText('IME text') as HTMLInputElement;
    fireEvent.change(input, { target: { value: 'draft' } });
    act(() => host.options?.onReady?.({ screen_id: 0, generations: gens, capabilities: 32, session: 1 }));
    expect(screen.queryByRole('button', { name: 'OK' })).toBeNull();
    expect(screen.getByText('Waiting for the first frame…')).toBeTruthy();
    expect((screen.getByLabelText('IME text') as HTMLInputElement).value).toBe('');

    await deliver('baseline', encodeSemantic({ nodes: semanticNodes() }));
    expect(screen.getByRole('button', { name: 'OK' })).toBeTruthy();
  });
});

describe('remote scene page', () => {
  it('applies baselines, incremental patches, removals and full clears', async () => {
    const channel = makeChannel(CAP_SCENE);
    host.channel = channel;
    page(<RemoteScenePage entry={entry} />);
    expect(host.options?.form).toBe('scene');
    expect(host.options?.capabilities).toBe(CAP_SCENE | 24);

    await deliver(
      'baseline',
      encodeScenePatch({
        nodes: [
          { id: 1, rect: { x: 0, y: 0, w: 100, h: 60 }, group: [2] },
          {
            id: 2,
            rect: { x: 0, y: 0, w: 100, h: 60 },
            ops: [
              { op: 'fillRect', rect: { x: 0, y: 0, w: 100, h: 60 }, color: 0xffff_0000 },
              { op: 'text', rect: { x: 4, y: 4, w: 80, h: 12 }, text: 'old text' },
            ],
          },
        ],
      }),
    );
    expect(context.fillRect).toHaveBeenCalledTimes(1);
    expect(context.fillText).toHaveBeenCalledTimes(1);
    expect(context.fillText).toHaveBeenLastCalledWith('old text', 4, 4);
    const canvas = screen.getByTestId('remote-scene-canvas') as HTMLCanvasElement;
    expect(canvas.width).toBe(100);
    expect(canvas.height).toBe(60);

    context.fillRect.mockClear();
    context.fillText.mockClear();
    await deliver(
      'patch',
      encodeScenePatch({
        full: false,
        removed: [2],
        nodes: [{ id: 3, rect: { x: 0, y: 0, w: 100, h: 60 }, text: 'fresh' }],
      }),
    );
    expect(context.fillRect).not.toHaveBeenCalled();
    expect(context.fillText).toHaveBeenCalledTimes(1);
    expect(context.fillText).toHaveBeenLastCalledWith('fresh', 0, 0);

    context.fillRect.mockClear();
    context.fillText.mockClear();
    await deliver(
      'baseline',
      encodeScenePatch({
        nodes: [
          {
            id: 4,
            rect: { x: 0, y: 0, w: 80, h: 40 },
            ops: [{ op: 'fillRect', rect: { x: 0, y: 0, w: 80, h: 40 }, color: 0xff00_ff00 }],
          },
        ],
      }),
    );
    expect(context.clearRect).toHaveBeenCalled();
    expect(context.fillText).not.toHaveBeenCalled();
    expect(context.fillRect).toHaveBeenCalledTimes(1);
    expect(canvas.width).toBe(80);
    expect(canvas.height).toBe(40);

    context.fillRect.mockClear();
    context.fillText.mockClear();
    await deliver(
      'patch',
      encodeScenePatch({
        full: false,
        removed: [4],
        nodes: [{ id: 5, rect: { x: 0, y: 0, w: 20, h: 10 }, text: 'survivor' }],
      }),
    );
    expect(context.fillRect).not.toHaveBeenCalled();
    expect(context.fillText).toHaveBeenCalledTimes(1);
    expect(context.fillText).toHaveBeenLastCalledWith('survivor', 0, 0);
  });

  it('buffers resource bytes that arrive before metadata and decodes RGB565 and JPEG resources', async () => {
    host.channel = makeChannel(CAP_SCENE);
    page(<RemoteScenePage entry={entry} />);

    const rgb565 = new Uint8Array([0xf8, 0x00, 0x00, 0x1f, 0xf8, 0x00, 0x00, 0x1f]);
    await deliver('resource', resourceFrame(42, rgb565));
    expect(images.imageDataToCanvas).not.toHaveBeenCalled();
    await deliver(
      'baseline',
      encodeScenePatch({
        nodes: [
          {
            id: 10,
            rect: { x: 0, y: 0, w: 64, h: 32 },
            ops: [{ op: 'image', rect: { x: 0, y: 0, w: 64, h: 32 }, resource: 42 }],
          },
        ],
        resources: [{ hash: 42, kind: 2, len: rgb565.length, width: 2, height: 2 }],
      }),
    );
    expect(images.imageDataToCanvas).toHaveBeenCalledTimes(1);
    const decoded = images.imageDataToCanvas.mock.calls[0]![0] as FakeImageData;
    expect(decoded.width).toBe(2);
    expect(decoded.height).toBe(2);
    expect(Array.from(decoded.data.slice(0, 4))).toEqual([255, 0, 0, 255]);
    expect(Array.from(decoded.data.slice(4, 8))).toEqual([0, 0, 255, 255]);
    expect(context.drawImage).toHaveBeenCalledWith(
      { decodedCanvas: true },
      0,
      0,
      64,
      32,
    );

    context.drawImage.mockClear();
    context.strokeRect.mockClear();
    await deliver(
      'patch',
      encodeScenePatch({
        full: false,
        removed: [10],
        nodes: [{ id: 11, rect: { x: 0, y: 0, w: 32, h: 16 }, image: 43 }],
        resources: [{ hash: 43, kind: 3, len: 4, width: 1, height: 1 }],
      }),
    );
    expect(context.strokeRect).toHaveBeenCalled();
    expect(context.drawImage).not.toHaveBeenCalled();

    images.decodeJpegImage.mockResolvedValueOnce({
      width: 1,
      height: 1,
      data: new Uint8ClampedArray([9, 9, 9, 255]),
    });
    await deliver('resource', resourceFrame(43, new Uint8Array([0xff, 0xd8, 0x01, 0xff, 0xd9])));
    expect(images.decodeJpegImage).toHaveBeenCalledTimes(1);
    expect(context.drawImage).toHaveBeenCalledWith({ decodedCanvas: true }, 0, 0, 32, 16);
  });

  it('reports invalid scene patches and resources and recovers with valid frames', async () => {
    host.channel = makeChannel(CAP_SCENE);
    page(<RemoteScenePage entry={entry} />);

    await deliver('baseline', new Uint8Array([1, 2, 3]));
    expect(screen.getByText('Invalid scene patch')).toBeTruthy();
    await deliver('resource', new Uint8Array([1, 2]));
    expect(screen.getByText('Invalid scene resource')).toBeTruthy();

    await deliver(
      'baseline',
      encodeScenePatch({
        nodes: [{ id: 20, rect: { x: 0, y: 0, w: 10, h: 10 }, bitmap: 44, width: 2, height: 2 }],
        resources: [{ hash: 44, kind: 2, len: 8, width: 2, height: 2 }],
      }),
    );
    expect(screen.queryByText('Invalid scene patch')).toBeNull();

    await deliver('resource', resourceFrame(44, new Uint8Array([0xff])));
    expect(screen.getByText('Invalid scene resource')).toBeTruthy();

    images.imageDataToCanvas.mockClear();
    await deliver('resource', resourceFrame(44, new Uint8Array([0xf8, 0x00])));
    expect(screen.getByText('Invalid scene resource')).toBeTruthy();

    images.imageDataToCanvas.mockClear();
    await deliver(
      'resource',
      resourceFrame(44, new Uint8Array([0xf8, 0x00, 0x07, 0xe0, 0xf8, 0x00, 0x00, 0x1f])),
    );
    expect(screen.queryByText('Invalid scene resource')).toBeNull();
    expect(images.imageDataToCanvas).toHaveBeenCalledTimes(1);
  });

  it('maps scene pointers in device pixels and resets scene state on reconnect', async () => {
    const channel = makeChannel(CAP_SCENE);
    host.channel = channel;
    page(<RemoteScenePage entry={entry} />);

    await deliver(
      'baseline',
      encodeScenePatch({
        nodes: [{ id: 1, rect: { x: 0, y: 0, w: 320, h: 240 }, text: 'old' }],
      }),
    );
    const canvas = screen.getByTestId('remote-scene-canvas') as HTMLCanvasElement;
    setupPointerRect(canvas, { left: 100, top: 50, width: 640, height: 480 });
    fireEvent.pointerDown(canvas, { pointerId: 7, clientX: 420, clientY: 290 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(160, 120, 'down', 7);
    fireEvent.pointerMove(canvas, { pointerId: 7, clientX: 741, clientY: 531 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(319, 239, 'move', 7);
    fireEvent.pointerUp(canvas, { pointerId: 7, clientX: 100, clientY: 50 });
    expect(channel.sendPointer).toHaveBeenLastCalledWith(0, 0, 'up', 7);

    await deliver(
      'patch',
      encodeScenePatch({
        full: false,
        nodes: [{ id: 2, rect: { x: 0, y: 0, w: 40, h: 30 }, image: 50 }],
        resources: [{ hash: 50, kind: 2, len: 8, width: 2, height: 2 }],
      }),
    );
    await deliver('baseline', encodeScenePatch({ nodes: [] }));

    context.fillText.mockClear();
    context.clearRect.mockClear();
    act(() => host.options?.onReady?.({ screen_id: 0, generations: gens, capabilities: 4, session: 1 }));
    expect(context.clearRect).toHaveBeenCalled();
    context.fillText.mockClear();
    await deliver(
      'baseline',
      encodeScenePatch({
        nodes: [{ id: 3, rect: { x: 0, y: 0, w: 50, h: 20 }, text: 'fresh' }],
      }),
    );
    expect(context.fillText).toHaveBeenCalledTimes(1);
    expect(context.fillText).toHaveBeenLastCalledWith('fresh', 0, 0);
    expect(canvas.width).toBe(50);
    expect(canvas.height).toBe(20);
    fireEvent.pointerMove(canvas, { pointerId: 7, clientX: 420, clientY: 290 });
    expect(channel.sendPointer).toHaveBeenCalledTimes(3);
  });
});
