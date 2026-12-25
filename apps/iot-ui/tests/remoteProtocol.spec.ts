import { describe, expect, it } from 'vitest';
import {
  CAP_BITMAP_FALLBACK,
  CAP_GLYPH_REF,
  CAP_JPEG,
  CAP_RAW565,
  CAP_SCENE,
  CAP_SEMANTIC,
  FrameKind,
  HEADER_BYTES,
  PROTOCOL_VERSION,
  applyRawPatch,
  decodeCapabilityPayload,
  decodeFrame,
  decodeHeader,
  decodeJpegKeyframe,
  decodePointerPayload,
  decodeRawPatch,
  decodeScenePatch,
  decodeSemanticSnapshot,
  encodeAck,
  encodeCapabilityPayload,
  encodeCaps,
  encodeDetach,
  encodeError,
  encodeFocus,
  encodeFrame,
  encodeHeader,
  encodeHello,
  encodeIme,
  encodePointer,
  encodePointerPayload,
  encodeReady,
  parseAck,
  parseDetach,
  parseError,
  parseHello,
  parseReady,
  parseServerMessage,
  remoteWsEndpoint,
  rgb565ToRgba,
  rgbaToRgb565,
  type DrawOp,
  type Generations,
  type SceneNode,
  type ScenePatch,
  type SceneResource,
  type SemanticNode,
} from '../src/remoteProtocol';

function writer() {
  const out: number[] = [];
  const push = (bytes: ArrayLike<number>) => {
    for (let i = 0; i < bytes.length; i += 1) out.push(bytes[i]!);
  };
  return {
    bytes: () => new Uint8Array(out),
    u8: (value: number) => out.push(value & 0xff),
    u16: (value: number) => {
      const b = new Uint8Array(2);
      new DataView(b.buffer).setUint16(0, value, true);
      push(b);
    },
    i16: (value: number) => {
      const b = new Uint8Array(2);
      new DataView(b.buffer).setInt16(0, value, true);
      push(b);
    },
    u32: (value: number) => {
      const b = new Uint8Array(4);
      new DataView(b.buffer).setUint32(0, value >>> 0, true);
      push(b);
    },
    i32: (value: number) => {
      const b = new Uint8Array(4);
      new DataView(b.buffer).setInt32(0, value, true);
      push(b);
    },
    u64: (value: bigint) => {
      const b = new Uint8Array(8);
      new DataView(b.buffer).setBigUint64(0, value, true);
      push(b);
    },
    raw: (value: Uint8Array | string) => {
      if (typeof value === 'string') {
        for (let i = 0; i < value.length; i += 1) out.push(value.charCodeAt(i));
      } else {
        push(value);
      }
    },
  };
}

const gens: Generations = {
  screen_id: 2,
  topology_gen: 3,
  viewport_gen: 4,
  layout_gen: 5,
  state_epoch: 6,
};

function encodeVsm1(
  width: number,
  height: number,
  focus: number,
  snapshotGens: Generations,
  nodes: SemanticNode[],
): Uint8Array {
  const w = writer();
  w.raw('VSM1');
  w.u16(1);
  w.u16(width);
  w.u16(height);
  w.u16(focus);
  w.u16(nodes.length);
  w.u8(snapshotGens.screen_id);
  w.u32(snapshotGens.topology_gen);
  w.u32(snapshotGens.viewport_gen);
  w.u32(snapshotGens.layout_gen);
  w.u32(snapshotGens.state_epoch);
  for (const node of nodes) {
    w.u64(node.key);
    w.u64(node.parent ?? 0xffff_ffff_ffff_ffffn);
    w.i32(node.rect.x);
    w.i32(node.rect.y);
    w.i32(node.rect.w);
    w.i32(node.rect.h);
    w.u8(node.role);
    w.u16(node.tag);
    w.u8(node.flags);
    w.u16(node.text.length);
    w.raw(node.text);
  }
  return w.bytes();
}

function encodeRun(w: ReturnType<typeof writer>, run: {
  font: number;
  color: number;
  size_px: number;
  bytes: Uint8Array;
  glyphs: { atlas: number; glyph: number; x: number; y: number; advance: number }[];
}) {
  w.u32(run.font);
  w.u32(run.color);
  w.u16(run.size_px);
  w.u16(run.bytes.length);
  w.raw(run.bytes);
  w.u16(run.glyphs.length);
  for (const glyph of run.glyphs) {
    w.u32(glyph.atlas);
    w.u16(glyph.glyph);
    w.i16(glyph.x);
    w.i16(glyph.y);
    w.u8(glyph.advance);
  }
}

function encodeRect(w: ReturnType<typeof writer>, rect: { x: number; y: number; w: number; h: number }) {
  w.i32(rect.x);
  w.i32(rect.y);
  w.i32(rect.w);
  w.i32(rect.h);
}

function encodeVsc1(patch: ScenePatch): Uint8Array {
  const w = writer();
  w.raw('VSC1');
  w.u8(patch.full ? 1 : 0);
  w.u16(patch.nodes.length);
  w.u16(patch.removed.length);
  w.u16(patch.resources.length);
  for (const node of patch.nodes) {
    w.u32(node.id);
    w.u64(node.key);
    encodeRect(w, node.rect);
    switch (node.kind.kind) {
      case 'group':
        w.u8(0);
        w.u16(node.kind.children.length);
        for (const child of node.kind.children) w.u32(child);
        break;
      case 'displayList':
        w.u8(1);
        w.u16(node.kind.ops.length);
        for (const op of node.kind.ops) {
          switch (op.op) {
            case 'fillRect':
              w.u8(0);
              encodeRect(w, op.rect);
              w.u32(op.color);
              break;
            case 'strokeRect':
              w.u8(1);
              encodeRect(w, op.rect);
              w.u32(op.color);
              w.u8(op.width);
              break;
            case 'clip':
              w.u8(2);
              encodeRect(w, op.rect);
              break;
            case 'resetClip':
              w.u8(3);
              break;
            case 'image':
              w.u8(4);
              encodeRect(w, op.rect);
              w.u32(op.resource);
              break;
            case 'text':
              w.u8(5);
              encodeRect(w, op.rect);
              encodeRun(w, op.run);
              break;
          }
        }
        break;
      case 'text':
        w.u8(2);
        encodeRun(w, node.kind.run);
        break;
      case 'image':
        w.u8(3);
        w.u32(node.kind.resource);
        break;
      case 'bitmap':
        w.u8(4);
        w.u32(node.kind.resource);
        w.u16(node.kind.width);
        w.u16(node.kind.height);
        break;
    }
  }
  for (const id of patch.removed) w.u32(id);
  for (const resource of patch.resources) {
    w.u32(resource.hash);
    w.u8(resource.kind);
    w.u32(resource.len);
    w.u16(resource.width);
    w.u16(resource.height);
  }
  return w.bytes();
}

const run = {
  font: 0x01020304,
  color: 0xffff_ffff,
  size_px: 12,
  bytes: new Uint8Array([108, 97, 109, 112]),
  glyphs: [{ atlas: 7, glyph: 65, x: -2, y: 3, advance: 6 }],
};

describe('remote frame header and JSON handshake', () => {
  it('round-trips the exact 24-byte header layout and rejects bad versions/kinds', () => {
    const header = {
      version: PROTOCOL_VERSION,
      kind: FrameKind.Patch,
      screen_id: gens.screen_id,
      flags: 7,
      seq: 0x1234,
      generations: gens,
    };
    const bytes = encodeHeader(header);
    expect(bytes.length).toBe(HEADER_BYTES);
    expect(Array.from(bytes)).toEqual([
      1, 7, 2, 7, 0x34, 0x12, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 5, 0, 0, 0, 6, 0, 0, 0,
    ]);
    expect(decodeHeader(bytes)).toEqual(header);
    const framed = encodeFrame(header, new Uint8Array([9, 8, 7]));
    expect(Array.from(decodeFrame(framed)!.payload)).toEqual([9, 8, 7]);
    const badVersion = bytes.slice();
    badVersion[0] = 2;
    expect(decodeHeader(badVersion)).toBeNull();
    const badKind = bytes.slice();
    badKind[1] = 15;
    expect(decodeHeader(badKind)).toBeNull();
    expect(decodeHeader(bytes.slice(0, 23))).toBeNull();
  });

  it('round-trips hello/ready/ack/error/detach text messages', () => {
    const hello = encodeHello({
      screen_id: gens.screen_id,
      key: 'ABCD2345',
      capabilities: CAP_RAW565 | CAP_JPEG,
    });
    expect(JSON.parse(hello)).toEqual({
      t: 'hello',
      screen_id: 2,
      key: 'ABCD2345',
      caps: 3,
    });
    expect(parseHello(hello)).toEqual({
      screen_id: gens.screen_id,
      key: 'ABCD2345',
      capabilities: CAP_RAW565 | CAP_JPEG,
    });
    expect(parseHello(JSON.stringify({ t: 'hello', screen_id: 2, caps: 3 }))).toBeNull();
    expect(parseHello(hello.replace('"hello"', '"other"'))).toBeNull();

    const ready = encodeReady({
      screen_id: 2,
      generations: gens,
      capabilities: CAP_SEMANTIC,
      session: 42,
    });
    expect(parseReady(ready)).toEqual({
      screen_id: 2,
      generations: gens,
      capabilities: CAP_SEMANTIC,
      session: 42,
    });
    expect(parseServerMessage(ready)).toEqual({ t: 'ready', ...parseReady(ready)! });

    const ack = encodeAck(0xfe12, gens);
    expect(parseAck(ack)).toEqual({ seq: 0xfe12, generations: gens });
    expect(parseServerMessage(ack)).toMatchObject({ t: 'ack', seq: 0xfe12 });

    const error = encodeError('stale', gens);
    expect(parseError(error)).toEqual({ code: 'stale', generations: gens });
    expect(parseServerMessage(error)).toMatchObject({ t: 'err', code: 'stale' });

    const detach = encodeDetach({ screen_id: 3, topology_gen: 12, reason: 'removed' });
    expect(parseDetach(detach)).toEqual({ screen_id: 3, topology_gen: 12, reason: 'removed' });
    expect(parseServerMessage(detach)).toMatchObject({ t: 'detach', reason: 'removed' });
    expect(parseServerMessage('not json')).toBeNull();
  });

  it('encodes pointer, focus, IME and capability messages with generations', () => {
    const pointer = encodePointer({
      id: 5,
      seq: 9,
      x: -4,
      y: 120,
      phase: 'down',
      generations: gens,
    });
    expect(JSON.parse(pointer)).toEqual({
      t: 'pointer',
      screen_id: 2,
      topology_gen: 3,
      viewport_gen: 4,
      layout_gen: 5,
      state_epoch: 6,
      id: 5,
      seq: 9,
      x: -4,
      y: 120,
      phase: 'down',
    });
    expect(JSON.parse(encodeFocus(17, gens))).toMatchObject({
      t: 'focus',
      tag: 17,
      screen_id: 2,
      state_epoch: 6,
    });
    expect(JSON.parse(encodeIme('灯', gens))).toMatchObject({
      t: 'ime',
      text: '灯',
      layout_gen: 5,
    });
    expect(JSON.parse(encodeCaps(CAP_SCENE | CAP_BITMAP_FALLBACK))).toEqual({
      t: 'caps',
      caps: CAP_SCENE | CAP_BITMAP_FALLBACK,
    });
  });

  it('round-trips binary pointer/capability payloads', () => {
    const caps = CAP_SCENE | CAP_GLYPH_REF | CAP_BITMAP_FALLBACK;
    expect(Array.from(encodeCapabilityPayload(caps))).toEqual([28, 0, 0, 0]);
    expect(decodeCapabilityPayload(encodeCapabilityPayload(caps))).toBe(caps);
    expect(decodeCapabilityPayload(new Uint8Array([1, 2, 3]))).toBeNull();

    const payload = encodePointerPayload({
      id: 7,
      seq: 0x11223344,
      x: -12,
      y: 300,
      phase: 'cancel',
      generations: gens,
    });
    expect(payload.length).toBe(10);
    expect(decodePointerPayload(payload)).toEqual({
      id: 7,
      seq: 0x11223344,
      x: -12,
      y: 300,
      phase: 'cancel',
    });
    expect(decodePointerPayload(payload.slice(0, 9))).toBeNull();
    const unknownPhase = payload.slice();
    unknownPhase[9] = 9;
    expect(decodePointerPayload(unknownPhase)?.phase).toBe('cancel');
  });

  it('builds device-local channel URLs without query strings', () => {
    expect(remoteWsEndpoint('https://vanling.local/', 'mirror')).toBe(
      'wss://vanling.local/ws/mirror',
    );
    expect(remoteWsEndpoint('192.168.1.20', 'scene')).toBe('ws://192.168.1.20/ws/scene');
    expect(remoteWsEndpoint('192.168.1.20', 'semantic')).toBe(
      'ws://192.168.1.20/ws/semantic',
    );
  });
});

describe('mirror binary decoders', () => {
  it('decodes MRW1 patches and applies them to an RGB565 buffer', () => {
    const width = 4;
    const height = 2;
    const frame = new Uint8Array(width * height * 2);
    for (let i = 0; i < frame.length; i += 1) frame[i] = i;
    const rect = { x: 1, y: 1, w: 2, h: 1 };
    const row = frame.slice((1 * width + 1) * 2, (1 * width + 1) * 2 + 4);
    const payload = writer();
    payload.raw('MRW1');
    payload.u8(1);
    payload.u16(rect.x);
    payload.u16(rect.y);
    payload.u16(rect.w);
    payload.u16(rect.h);
    payload.raw(row);
    const decoded = decodeRawPatch(payload.bytes());
    expect(decoded).toEqual({ rects: [{ ...rect, pixels: row }] });
    const target = new Uint8Array(width * height * 2);
    expect(applyRawPatch(target, width, height, decoded!)).toBe(true);
    expect(Array.from(target.slice((1 * width + 1) * 2, (1 * width + 1) * 2 + 4))).toEqual(
      Array.from(row),
    );
    expect(applyRawPatch(target, 2, 2, decoded!)).toBe(false);
    expect(decodeRawPatch(payload.bytes().slice(0, -1))).toBeNull();
    const trailing = new Uint8Array(payload.bytes().length + 1);
    trailing.set(payload.bytes());
    expect(decodeRawPatch(trailing)).toBeNull();
  });

  it('recognizes JPEG keyframes and converts RGB565 high-byte-first', () => {
    const jpeg = new Uint8Array([0xff, 0xd8, 0xff, 0xe0, 1, 2, 0xff, 0xd9]);
    expect(decodeJpegKeyframe(jpeg)).toEqual(jpeg);
    expect(decodeJpegKeyframe(new Uint8Array([0xff, 0xd8, 0xff]))).toBeNull();
    expect(decodeJpegKeyframe(new Uint8Array([0, 0, 0, 0]))).toBeNull();

    const rgba = rgb565ToRgba(new Uint8Array([0xf8, 0x00, 0x07, 0xe0]), 2, 1);
    expect(Array.from(rgba)).toEqual([255, 0, 0, 255, 0, 255, 0, 255]);
    expect(Array.from(rgbaToRgb565(rgba))).toEqual([0xf8, 0x00, 0x07, 0xe0]);
  });
});

describe('semantic VSM1 decoder', () => {
  it('decodes geometry, generations, text and focus flags exactly', () => {
    const nodes: SemanticNode[] = [
      {
        key: 0x0102030405060708n,
        parent: null,
        rect: { x: 1, y: 2, w: 200, h: 120 },
        role: 0,
        tag: 0,
        flags: 0,
        text: new Uint8Array(),
        focusable: false,
        disabled: false,
        focused: false,
      },
      {
        key: 2n,
        parent: 0x0102030405060708n,
        rect: { x: 10, y: 20, w: 60, h: 30 },
        role: 2,
        tag: 7,
        flags: 1 | 2 | 4,
        text: new TextEncoder().encode('lamp'),
        focusable: true,
        disabled: true,
        focused: true,
      },
    ];
    const bytes = encodeVsm1(200, 120, 7, gens, nodes);
    const decoded = decodeSemanticSnapshot(bytes);
    expect(decoded).not.toBeNull();
    expect(decoded!.version).toBe(1);
    expect(decoded!.width).toBe(200);
    expect(decoded!.height).toBe(120);
    expect(decoded!.focus).toBe(7);
    expect(decoded!.generations).toEqual(gens);
    expect(decoded!.nodes).toHaveLength(2);
    expect(decoded!.nodes[0]!.key).toBe(0x0102030405060708n);
    expect(decoded!.nodes[0]!.parent).toBeNull();
    expect(decoded!.nodes[1]!).toMatchObject({
      key: 2n,
      parent: 0x0102030405060708n,
      rect: { x: 10, y: 20, w: 60, h: 30 },
      role: 2,
      tag: 7,
      flags: 7,
      focusable: true,
      disabled: true,
      focused: true,
    });
    expect(new TextDecoder().decode(decoded!.nodes[1]!.text)).toBe('lamp');
    expect(decodeSemanticSnapshot(bytes.slice(0, -1))).toBeNull();
    expect(decodeSemanticSnapshot(new Uint8Array())).toBeNull();
    expect(decodeSemanticSnapshot(new TextEncoder().encode('VSM1'))).toBeNull();
    const badRole = bytes.slice();
    badRole[4 + 2 + 2 + 2 + 2 + 2 + 1 + 16 + 8 + 8 + 16] = 9;
    expect(decodeSemanticSnapshot(badRole)).toBeNull();
    const trailing = new Uint8Array(bytes.length + 1);
    trailing.set(bytes);
    expect(decodeSemanticSnapshot(trailing)).toBeNull();
    const newerVersion = bytes.slice();
    newerVersion[4] = 2;
    expect(decodeSemanticSnapshot(newerVersion)).toBeNull();
  });
});

describe('scene VSC1 decoder', () => {
  it('decodes all node kinds, display-list ops, resources and removals', () => {
    const ops: DrawOp[] = [
      { op: 'fillRect', rect: { x: 1, y: 2, w: 30, h: 40 }, color: 0xff00_00ff },
      { op: 'strokeRect', rect: { x: 2, y: 3, w: 20, h: 10 }, color: 0x1122_3344, width: 2 },
      { op: 'clip', rect: { x: 1, y: 2, w: 30, h: 40 } },
      { op: 'resetClip' },
      {
        op: 'image',
        rect: { x: 1, y: 2, w: 30, h: 40 },
        resource: 7,
      },
      {
        op: 'text',
        rect: { x: 4, y: 5, w: 40, h: 12 },
        run,
      },
    ];
    const nodes: SceneNode[] = [
      {
        id: 1,
        key: 0x100000001n,
        rect: { x: 0, y: 0, w: 200, h: 120 },
        kind: { kind: 'group', children: [2, 3, 4, 5] },
      },
      {
        id: 2,
        key: 2n,
        rect: { x: 1, y: 2, w: 30, h: 40 },
        kind: { kind: 'displayList', ops },
      },
      {
        id: 3,
        key: 3n,
        rect: { x: 4, y: 5, w: 60, h: 12 },
        kind: { kind: 'text', run },
      },
      {
        id: 4,
        key: 4n,
        rect: { x: 10, y: 20, w: 30, h: 30 },
        kind: { kind: 'image', resource: 7 },
      },
      {
        id: 5,
        key: 5n,
        rect: { x: 20, y: 30, w: 16, h: 8 },
        kind: { kind: 'bitmap', resource: 8, width: 16, height: 8 },
      },
    ];
    const resources: SceneResource[] = [
      { hash: 1, kind: 0, len: 0, width: 0, height: 0 },
      { hash: 2, kind: 1, len: 0, width: 0, height: 0 },
      { hash: 7, kind: 2, len: 16, width: 4, height: 2 },
      { hash: 8, kind: 3, len: 32, width: 4, height: 4 },
    ];
    const patch: ScenePatch = {
      full: true,
      nodes,
      removed: [9, 10],
      resources,
    };
    const bytes = encodeVsc1(patch);
    expect(decodeScenePatch(bytes)).toEqual(patch);
    expect(decodeScenePatch(bytes.slice(0, -1))).toBeNull();
    const trailing = new Uint8Array(bytes.length + 1);
    trailing.set(bytes);
    expect(decodeScenePatch(trailing)).toBeNull();
    expect(decodeScenePatch(new TextEncoder().encode('VSC1'))).toBeNull();
    const badNodeTag = encodeVsc1({ ...patch, nodes: [] });
    // Re-encode with a corrupt node kind while keeping the magic readable.
    const corrupt = bytes.slice();
    corrupt[4 + 1 + 6 + 4 + 8 + 16] = 9;
    expect(decodeScenePatch(corrupt)).toBeNull();
    expect(decodeScenePatch(badNodeTag)).toEqual({ ...patch, nodes: [] });
  });
});
