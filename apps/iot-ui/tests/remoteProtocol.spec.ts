import { describe, expect, it } from 'vitest';
import {
  CAP_JPEG,
  CAP_MIRROR_CONFIG,
  CAP_RAW565,
  CAP_SCENE,
  CAP_SCENE_TILES,
  RESOURCE_KIND_RGB565_TILE,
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
  decodeResourceChunk,
  decodeSnapshotChunk,
  encodeAck,
  encodeButton,
  encodeCapabilityPayload,
  encodeCaps,
  encodeConfig,
  encodeDetach,
  encodeError,
  encodeFrame,
  encodeHeader,
  encodeHello,
  encodePointer,
  encodePointerPayload,
  encodeReady,
  parseAck,
  parseButton,
  parseConfig,
  parseDetach,
  parseError,
  parseHello,
  parseReady,
  parseServerMessage,
  remoteWsEndpoint,
  clampMirrorConfig,
  rgb565ToRgba,
  rgbaToRgb565,
  type Generations,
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
      2, 7, 2, 7, 0x34, 0x12, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 5, 0, 0, 0, 6, 0, 0, 0,
    ]);
    expect(decodeHeader(bytes)).toEqual(header);
    const framed = encodeFrame(header, new Uint8Array([9, 8, 7]));
    expect(Array.from(decodeFrame(framed)!.payload)).toEqual([9, 8, 7]);
    const badVersion = bytes.slice();
    badVersion[0] = 3;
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
      version: 2,
      screen_id: 2,
      key: 'ABCD2345',
      caps: 3,
    });
    expect(parseHello(hello)).toEqual({
      screen_id: gens.screen_id,
      key: 'ABCD2345',
      capabilities: CAP_RAW565 | CAP_JPEG,
    });
    expect(
      parseHello(JSON.stringify({ t: 'hello', version: 2, screen_id: 2, key: 'ABCD2345', caps: 3 })),
    ).not.toBeNull();
    expect(parseHello(JSON.stringify({ t: 'hello', screen_id: 2, caps: 3 }))).toBeNull();
    expect(parseHello(hello.replace('"version":2', '"version":1'))).toBeNull();
    expect(parseHello(hello.replace('"hello"', '"other"'))).toBeNull();

    const ready = encodeReady({
      screen_id: 2,
      generations: gens,
      capabilities: CAP_SCENE,
      session: 42,
      buttons: [{ id: 0, label: 'Boot' }],
    });
    expect(JSON.parse(ready)).toMatchObject({
      t: 'ready',
      version: 2,
      buttons: [{ id: 0, label: 'Boot' }],
    });
    expect(parseReady(ready)).toEqual({
      screen_id: 2,
      generations: gens,
      capabilities: CAP_SCENE,
      session: 42,
      buttons: [{ id: 0, label: 'Boot' }],
    });
    expect(parseServerMessage(ready)).toEqual({ t: 'ready', ...parseReady(ready)! });
    expect(parseReady(ready.replace('"version":2', '"version":1'))).toBeNull();
    expect(parseReady(JSON.stringify({ ...JSON.parse(ready), buttons: 'bad' }))).toBeNull();
    expect(
      parseReady(JSON.stringify({ ...JSON.parse(ready), buttons: [{ id: 256, label: 'x' }] })),
    ).toBeNull();
    expect(parseReady(JSON.stringify({ ...JSON.parse(ready), buttons: undefined }))).toEqual({
      screen_id: 2,
      generations: gens,
      capabilities: CAP_SCENE,
      session: 42,
      buttons: [],
    });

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

  it('round-trips mirror configuration in hello/ready/config and clamps bounds', () => {
    const mirror = { quality: 70, max_fps: 12 };
    const hello = encodeHello({
      screen_id: 2,
      key: 'ABCD2345',
      capabilities: CAP_RAW565 | CAP_JPEG | CAP_MIRROR_CONFIG,
      mirror,
    });
    expect(JSON.parse(hello)).toMatchObject({ mirror_quality: 70, mirror_fps: 12 });
    expect(parseHello(hello)).toEqual({
      screen_id: 2,
      key: 'ABCD2345',
      capabilities: CAP_RAW565 | CAP_JPEG | CAP_MIRROR_CONFIG,
      mirror,
    });
    const legacyHello = JSON.parse(
      encodeHello({ screen_id: 2, key: 'ABCD2345', capabilities: CAP_RAW565 | CAP_JPEG }),
    );
    expect(legacyHello).not.toHaveProperty('mirror_quality');
    expect(parseHello(JSON.stringify(legacyHello))?.mirror).toBeUndefined();
    expect(
      parseHello(JSON.stringify({ ...JSON.parse(hello), mirror_fps: undefined })),
    ).toBeNull();
    expect(parseHello(JSON.stringify({ ...JSON.parse(hello), mirror_quality: 300 }))).toBeNull();

    const ready = encodeReady({
      screen_id: 2,
      generations: gens,
      capabilities: CAP_JPEG | CAP_MIRROR_CONFIG,
      session: 5,
      buttons: [],
      mirror: { quality: 60, max_fps: 15 },
    });
    expect(JSON.parse(ready)).toMatchObject({ mirror_quality: 60, mirror_fps: 15 });
    expect(parseReady(ready)).toMatchObject({ mirror: { quality: 60, max_fps: 15 } });
    const legacyReady = encodeReady({
      screen_id: 2,
      generations: gens,
      capabilities: CAP_JPEG,
      session: 5,
      buttons: [],
    });
    expect(parseReady(legacyReady)?.mirror).toBeUndefined();

    const config = encodeConfig(mirror);
    expect(JSON.parse(config)).toEqual({ t: 'config', quality: 70, max_fps: 12 });
    expect(parseConfig(config)).toEqual(mirror);
    expect(parseServerMessage(config)).toEqual({ t: 'config', ...mirror });
    expect(parseConfig(JSON.stringify({ t: 'config', quality: 70 }))).toBeNull();
    expect(parseConfig(JSON.stringify({ t: 'config', quality: -1, max_fps: 12 }))).toBeNull();
    expect(parseConfig(JSON.stringify({ t: 'other', quality: 70, max_fps: 12 }))).toBeNull();
    expect(clampMirrorConfig({ quality: 0, max_fps: 99 })).toEqual({ quality: 20, max_fps: 30 });
    expect(clampMirrorConfig({ quality: 200, max_fps: 0 })).toEqual({ quality: 95, max_fps: 1 });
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
    const caps = CAP_SCENE | CAP_SCENE_TILES | CAP_MIRROR_CONFIG;
    expect(JSON.parse(encodeCaps(caps))).toEqual({ t: 'caps', caps });
  });

  it('round-trips physical-button edge messages with shared generations and sequence', () => {
    const down = encodeButton({ id: 0, seq: 11, phase: 'down', generations: gens });
    expect(JSON.parse(down)).toEqual({
      t: 'button',
      screen_id: 2,
      topology_gen: 3,
      viewport_gen: 4,
      layout_gen: 5,
      state_epoch: 6,
      id: 0,
      seq: 11,
      phase: 'down',
    });
    expect(parseButton(down)).toEqual({
      id: 0,
      seq: 11,
      phase: 'down',
      generations: gens,
    });
    expect(parseButton(JSON.stringify({ ...JSON.parse(down), phase: 'click' }))).toBeNull();
    expect(parseButton(JSON.stringify({ ...JSON.parse(down), id: 300 }))).toBeNull();
  });

  it('round-trips binary pointer/capability payloads', () => {
    const caps = CAP_SCENE;
    expect(Array.from(encodeCapabilityPayload(caps))).toEqual([4, 0, 0, 0]);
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

describe('scene snapshot and resource chunk decoders', () => {
  it('decodes snapshot chunks and rejects out-of-range headers', () => {
    const w = writer();
    w.u16(1);
    w.u16(3);
    w.raw(new Uint8Array([7, 8, 9]));
    const bytes = w.bytes();
    expect(decodeSnapshotChunk(bytes)).toEqual({
      index: 1,
      count: 3,
      bytes: new Uint8Array([7, 8, 9]),
    });
    expect(decodeSnapshotChunk(new Uint8Array([0, 0, 1]))).toBeNull();
    expect(decodeSnapshotChunk(new Uint8Array([0, 0, 0, 0]))).toBeNull();
    expect(decodeSnapshotChunk(new Uint8Array([3, 0, 3, 0]))).toBeNull();
  });

  it('decodes resource chunks with geometry and payload slices', () => {
    const w = writer();
    w.u32(0x1234_5678);
    w.u8(2);
    w.u16(64);
    w.u16(32);
    w.u16(1);
    w.u16(2);
    w.raw(new Uint8Array([0xaa, 0xbb]));
    expect(decodeResourceChunk(w.bytes())).toEqual({
      hash: 0x1234_5678,
      kind: 2,
      width: 64,
      height: 32,
      index: 1,
      count: 2,
      bytes: new Uint8Array([0xaa, 0xbb]),
    });
    expect(decodeResourceChunk(new Uint8Array(12))).toBeNull();
    const zeroWidth = w.bytes();
    zeroWidth[5] = 0;
    zeroWidth[6] = 0;
    expect(decodeResourceChunk(zeroWidth)).toBeNull();
    const badIndex = w.bytes();
    badIndex[9] = 2;
    expect(decodeResourceChunk(badIndex)).toBeNull();
  });

  it('decodes bounded RGB565 tile chunks and rejects bad tile geometry', () => {
    const pixels = new Uint8Array(2 * 3 * 2).map((_, index) => index);
    const w = writer();
    w.u32(0x0bad_cafe);
    w.u8(RESOURCE_KIND_RGB565_TILE);
    w.u16(8);
    w.u16(6);
    w.u16(0);
    w.u16(1);
    w.u16(2);
    w.u16(1);
    w.u16(2);
    w.u16(3);
    w.raw(pixels);
    const bytes = w.bytes();
    expect(decodeResourceChunk(bytes)).toEqual({
      hash: 0x0bad_cafe,
      kind: RESOURCE_KIND_RGB565_TILE,
      width: 8,
      height: 6,
      index: 0,
      count: 1,
      tile: { x: 2, y: 1, w: 2, h: 3 },
      bytes: pixels,
    });
    expect(decodeResourceChunk(bytes.slice(0, 20))).toBeNull();
    expect(decodeResourceChunk(bytes.slice(0, -1))).toBeNull();
    const outOfBounds = bytes.slice();
    outOfBounds[13] = 7;
    outOfBounds[14] = 0;
    expect(decodeResourceChunk(outOfBounds)).toBeNull();
    const zeroWidth = bytes.slice();
    zeroWidth[17] = 0;
    zeroWidth[18] = 0;
    expect(decodeResourceChunk(zeroWidth)).toBeNull();
    const generic = bytes.slice();
    generic[4] = 3;
    const decoded = decodeResourceChunk(generic);
    expect(decoded).not.toBeNull();
    expect(decoded!.tile).toBeUndefined();
  });
});
