/** Wire codecs for the three independent remote-screen channels, kept pure and DOM-free. */
import { wsEndpoint } from './endpoint';

export const PROTOCOL_VERSION = 1;
export const HEADER_BYTES = 24;

export const CAP_RAW565 = 1;
export const CAP_JPEG = 2;
export const CAP_SCENE = 4;
export const CAP_BITMAP_FALLBACK = 8;
export const CAP_GLYPH_REF = 16;
export const CAP_SEMANTIC = 32;

export const FrameKind = {
  Hello: 1,
  Ready: 2,
  Ack: 3,
  Error: 4,
  Detach: 5,
  Baseline: 6,
  Patch: 7,
  Input: 8,
  Focus: 9,
  Ime: 10,
  Resource: 11,
  Keyframe: 12,
  PatchRaw: 13,
  Capability: 14,
} as const;
export type FrameKind = (typeof FrameKind)[keyof typeof FrameKind];

export type RemoteForm = 'mirror' | 'semantic' | 'scene';

export interface Generations {
  screen_id: number;
  topology_gen: number;
  viewport_gen: number;
  layout_gen: number;
  state_epoch: number;
}

export function generationsOf(
  screen_id: number,
  topology_gen = 1,
  viewport_gen = 1,
  layout_gen = 1,
  state_epoch = 1,
): Generations {
  return { screen_id, topology_gen, viewport_gen, layout_gen, state_epoch };
}

export interface Header {
  version: number;
  kind: FrameKind;
  screen_id: number;
  flags: number;
  seq: number;
  generations: Generations;
}

export interface DecodedFrame {
  header: Header;
  payload: Uint8Array;
}

export function toBytes(input: ArrayBuffer | ArrayBufferView | Uint8Array): Uint8Array {
  if (input instanceof Uint8Array) {
    return input;
  }
  if (ArrayBuffer.isView(input)) {
    return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  }
  return new Uint8Array(input);
}

function isFrameKind(value: number): value is FrameKind {
  return Number.isInteger(value) && value >= FrameKind.Hello && value <= FrameKind.Capability;
}

export function encodeHeader(header: Header): Uint8Array {
  const out = new Uint8Array(HEADER_BYTES);
  const view = new DataView(out.buffer);
  out[0] = PROTOCOL_VERSION;
  out[1] = header.kind;
  out[2] = header.generations.screen_id & 0xff;
  out[3] = header.flags & 0xff;
  view.setUint16(4, header.seq & 0xffff, true);
  view.setUint32(8, header.generations.topology_gen >>> 0, true);
  view.setUint32(12, header.generations.viewport_gen >>> 0, true);
  view.setUint32(16, header.generations.layout_gen >>> 0, true);
  view.setUint32(20, header.generations.state_epoch >>> 0, true);
  return out;
}

export function decodeHeader(input: ArrayBuffer | ArrayBufferView | Uint8Array): Header | null {
  const bytes = toBytes(input);
  if (bytes.length < HEADER_BYTES || bytes[0] !== PROTOCOL_VERSION) {
    return null;
  }
  const kind = bytes[1]!;
  if (!isFrameKind(kind)) {
    return null;
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  return {
    version: bytes[0]!,
    kind,
    flags: bytes[3]!,
    seq: view.getUint16(4, true),
    screen_id: bytes[2]!,
    generations: {
      screen_id: bytes[2]!,
      topology_gen: view.getUint32(8, true),
      viewport_gen: view.getUint32(12, true),
      layout_gen: view.getUint32(16, true),
      state_epoch: view.getUint32(20, true),
    },
  };
}

export function encodeFrame(header: Header, payload: Uint8Array = new Uint8Array()): Uint8Array {
  const head = encodeHeader(header);
  const out = new Uint8Array(HEADER_BYTES + payload.length);
  out.set(head, 0);
  out.set(payload, HEADER_BYTES);
  return out;
}

export function decodeFrame(input: ArrayBuffer | ArrayBufferView | Uint8Array): DecodedFrame | null {
  const bytes = toBytes(input);
  const header = decodeHeader(bytes);
  if (!header) {
    return null;
  }
  return { header, payload: bytes.subarray(HEADER_BYTES) };
}

export function encodeCapabilityPayload(caps: number): Uint8Array {
  const out = new Uint8Array(4);
  new DataView(out.buffer).setUint32(0, caps >>> 0, true);
  return out;
}

export function decodeCapabilityPayload(
  input: ArrayBuffer | ArrayBufferView | Uint8Array,
): number | null {
  const bytes = toBytes(input);
  if (bytes.length < 4) {
    return null;
  }
  return new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(0, true);
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function intIn(value: unknown, min: number, max: number): number | null {
  return typeof value === 'number' &&
    Number.isInteger(value) &&
    value >= min &&
    value <= max
    ? value
    : null;
}

function parseJsonObject(value: string | Record<string, unknown>): Record<string, unknown> | null {
  if (typeof value !== 'string') {
    return isRecord(value) ? value : null;
  }
  try {
    const parsed: unknown = JSON.parse(value);
    return isRecord(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

function generationsFields(generations: Generations): Record<string, number> {
  return {
    screen_id: generations.screen_id,
    topology_gen: generations.topology_gen,
    viewport_gen: generations.viewport_gen,
    layout_gen: generations.layout_gen,
    state_epoch: generations.state_epoch,
  };
}

function parseGenerations(object: Record<string, unknown>): Generations | null {
  const screen_id = intIn(object.screen_id, 0, 255);
  const topology_gen = intIn(object.topology_gen, 0, 0xffff_ffff);
  const viewport_gen = intIn(object.viewport_gen, 0, 0xffff_ffff);
  const layout_gen = intIn(object.layout_gen, 0, 0xffff_ffff);
  const state_epoch = intIn(object.state_epoch, 0, 0xffff_ffff);
  if (
    screen_id === null ||
    topology_gen === null ||
    viewport_gen === null ||
    layout_gen === null ||
    state_epoch === null
  ) {
    return null;
  }
  return { screen_id, topology_gen, viewport_gen, layout_gen, state_epoch };
}

export interface Hello {
  screen_id: number;
  key: string;
  capabilities: number;
}

export function encodeHello(hello: Hello): string {
  return JSON.stringify({
    t: 'hello',
    screen_id: hello.screen_id,
    key: hello.key,
    caps: hello.capabilities >>> 0,
  });
}

export function parseHello(text: string): Hello | null {
  const object = parseJsonObject(text);
  if (!object || object.t !== 'hello') {
    return null;
  }
  const screen_id = intIn(object.screen_id, 0, 255);
  const capabilities = intIn(object.caps, 0, 0xffff_ffff);
  if (screen_id === null || typeof object.key !== 'string' || capabilities === null) {
    return null;
  }
  return { screen_id, key: object.key, capabilities };
}

export interface Ready {
  screen_id: number;
  generations: Generations;
  capabilities: number;
  session: number;
}

export function encodeReady(ready: Ready): string {
  return JSON.stringify({
    t: 'ready',
    screen_id: ready.screen_id,
    ...generationsFields(ready.generations),
    caps: ready.capabilities >>> 0,
    session: ready.session >>> 0,
  });
}

export function parseReady(text: string): Ready | null {
  const object = parseJsonObject(text);
  if (!object || object.t !== 'ready') {
    return null;
  }
  const generations = parseGenerations(object);
  const capabilities = intIn(object.caps, 0, 0xffff_ffff);
  const session = intIn(object.session, 0, 0xffff_ffff);
  if (!generations || capabilities === null || session === null) {
    return null;
  }
  return {
    screen_id: generations.screen_id,
    generations,
    capabilities,
    session,
  };
}

export function encodeAck(seq: number, generations: Generations): string {
  return JSON.stringify({
    t: 'ack',
    seq: seq & 0xffff,
    ...generationsFields(generations),
  });
}

export function parseAck(text: string): { seq: number; generations: Generations } | null {
  const object = parseJsonObject(text);
  if (!object || object.t !== 'ack') {
    return null;
  }
  const seq = intIn(object.seq, 0, 0xffff);
  const generations = parseGenerations(object);
  return seq === null || !generations ? null : { seq, generations };
}

export type ErrorCode =
  | 'bad-request'
  | 'unauthorized'
  | 'stale'
  | 'unsupported'
  | 'detached';

export function encodeError(code: ErrorCode, generations: Generations): string {
  return JSON.stringify({ t: 'err', code, ...generationsFields(generations) });
}

export function parseError(
  text: string,
): { code: ErrorCode | string; generations: Generations } | null {
  const object = parseJsonObject(text);
  if (!object || object.t !== 'err' || typeof object.code !== 'string') {
    return null;
  }
  const generations = parseGenerations(object);
  if (!generations) {
    return null;
  }
  return { code: object.code, generations };
}

export interface Detach {
  screen_id: number;
  topology_gen: number;
  reason: string;
}

export function encodeDetach(detach: Detach): string {
  return JSON.stringify({
    t: 'detach',
    screen_id: detach.screen_id,
    topology_gen: detach.topology_gen >>> 0,
    reason: detach.reason,
  });
}

export function parseDetach(text: string): Detach | null {
  const object = parseJsonObject(text);
  if (!object || object.t !== 'detach') {
    return null;
  }
  const screen_id = intIn(object.screen_id, 0, 255);
  const topology_gen = intIn(object.topology_gen, 0, 0xffff_ffff);
  if (screen_id === null || topology_gen === null || typeof object.reason !== 'string') {
    return null;
  }
  return { screen_id, topology_gen, reason: object.reason };
}

export type PointerPhase = 'down' | 'move' | 'up' | 'cancel';

export interface PointerInput {
  id: number;
  seq: number;
  x: number;
  y: number;
  phase: PointerPhase;
  generations: Generations;
}

export function encodePointer(input: PointerInput): string {
  return JSON.stringify({
    t: 'pointer',
    ...generationsFields(input.generations),
    id: input.id & 0xff,
    seq: input.seq >>> 0,
    x: Math.max(-32768, Math.min(32767, Math.round(input.x))),
    y: Math.max(-32768, Math.min(32767, Math.round(input.y))),
    phase: input.phase,
  });
}

export function parsePointer(text: string): PointerInput | null {
  const object = parseJsonObject(text);
  if (!object || object.t !== 'pointer') {
    return null;
  }
  const generations = parseGenerations(object);
  const id = intIn(object.id, 0, 255);
  const seq = intIn(object.seq, 0, 0xffff_ffff);
  const x = intIn(object.x, -32768, 32767);
  const y = intIn(object.y, -32768, 32767);
  const phase = object.phase;
  if (
    !generations ||
    id === null ||
    seq === null ||
    x === null ||
    y === null ||
    (phase !== 'down' && phase !== 'move' && phase !== 'up' && phase !== 'cancel')
  ) {
    return null;
  }
  return { id, seq, x, y, phase, generations };
}

export function encodePointerPayload(input: PointerInput): Uint8Array {
  const out = new Uint8Array(10);
  const view = new DataView(out.buffer);
  out[0] = input.id & 0xff;
  view.setUint32(1, input.seq >>> 0, true);
  view.setInt16(5, Math.max(-32768, Math.min(32767, Math.round(input.x))), true);
  view.setInt16(7, Math.max(-32768, Math.min(32767, Math.round(input.y))), true);
  out[9] = { down: 0, move: 1, up: 2, cancel: 3 }[input.phase];
  return out;
}

export function decodePointerPayload(
  input: ArrayBuffer | ArrayBufferView | Uint8Array,
): Omit<PointerInput, 'generations'> | null {
  const bytes = toBytes(input);
  if (bytes.length < 10) {
    return null;
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const phases: PointerPhase[] = ['down', 'move', 'up', 'cancel'];
  return {
    id: bytes[0]!,
    seq: view.getUint32(1, true),
    x: view.getInt16(5, true),
    y: view.getInt16(7, true),
    phase: phases[bytes[9]! > 3 ? 3 : bytes[9]!]!,
  };
}

export function encodeFocus(tag: number, generations: Generations): string {
  return JSON.stringify({
    t: 'focus',
    ...generationsFields(generations),
    tag: tag & 0xffff,
  });
}

export function parseFocus(text: string): { tag: number; generations: Generations } | null {
  const object = parseJsonObject(text);
  if (!object || object.t !== 'focus') {
    return null;
  }
  const tag = intIn(object.tag, 0, 0xffff);
  const generations = parseGenerations(object);
  return tag === null || !generations ? null : { tag, generations };
}

export const MAX_IME_BYTES = 512;

/** Clips text to a UTF-8 byte budget without splitting a code point. */
export function clipUtf8(text: string, maxBytes = MAX_IME_BYTES): string {
  if (maxBytes <= 0) {
    return '';
  }
  const encoder = new TextEncoder();
  const bytes = encoder.encode(text);
  if (bytes.length <= maxBytes) {
    return text;
  }
  let used = 0;
  let kept = '';
  for (const char of text) {
    const size = encoder.encode(char).length;
    if (used + size > maxBytes) {
      break;
    }
    used += size;
    kept += char;
  }
  return kept;
}

export function encodeIme(text: string, generations: Generations): string {
  return JSON.stringify({
    t: 'ime',
    ...generationsFields(generations),
    text: clipUtf8(text),
  });
}

export function parseIme(text: string): { text: string; generations: Generations } | null {
  const object = parseJsonObject(text);
  if (!object || object.t !== 'ime' || typeof object.text !== 'string') {
    return null;
  }
  const generations = parseGenerations(object);
  return generations ? { text: object.text, generations } : null;
}

export function encodeCaps(caps: number): string {
  return JSON.stringify({ t: 'caps', caps: caps >>> 0 });
}

export function parseCaps(text: string): number | null {
  const object = parseJsonObject(text);
  return object && object.t === 'caps' ? intIn(object.caps, 0, 0xffff_ffff) : null;
}

export function encodeClientDetach(): string {
  return JSON.stringify({ t: 'detach' });
}

export type ServerMessage =
  | ({ t: 'ready' } & Ready)
  | ({ t: 'ack' } & { seq: number; generations: Generations })
  | ({ t: 'err' } & { code: string; generations: Generations })
  | ({ t: 'detach' } & Detach)
  | { t: 'caps'; caps: number };

export function parseServerMessage(text: string): ServerMessage | null {
  let object: Record<string, unknown> | null;
  try {
    const parsed: unknown = JSON.parse(text);
    object = isRecord(parsed) ? parsed : null;
  } catch {
    return null;
  }
  if (!object || typeof object.t !== 'string') {
    return null;
  }
  switch (object.t) {
    case 'ready': {
      const ready = parseReady(text);
      return ready ? { t: 'ready', ...ready } : null;
    }
    case 'ack': {
      const ack = parseAck(text);
      return ack ? { t: 'ack', ...ack } : null;
    }
    case 'err': {
      const err = parseError(text);
      return err ? { t: 'err', ...err } : null;
    }
    case 'detach': {
      const detach = parseDetach(text);
      return detach ? { t: 'detach', ...detach } : null;
    }
    case 'caps': {
      const caps = parseCaps(text);
      return caps === null ? null : { t: 'caps', caps };
    }
    default:
      return null;
  }
}

export function remoteWsEndpoint(address: string, form: RemoteForm): string {
  const base = wsEndpoint(address, 'control').replace(/\/ws$/, '');
  return `${base}/ws/${form}`;
}

export interface RawPatchRect {
  x: number;
  y: number;
  w: number;
  h: number;
  pixels: Uint8Array;
}

export interface RawPatch {
  rects: RawPatchRect[];
}

export function decodeRawPatch(input: ArrayBuffer | ArrayBufferView | Uint8Array): RawPatch | null {
  const bytes = toBytes(input);
  if (bytes.length < 5) {
    return null;
  }
  if (bytes[0] !== 0x4d || bytes[1] !== 0x52 || bytes[2] !== 0x57 || bytes[3] !== 0x31) {
    return null;
  }
  const count = bytes[4]!;
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const rects: RawPatchRect[] = [];
  let at = 5;
  for (let index = 0; index < count; index += 1) {
    if (at + 8 > bytes.length) {
      return null;
    }
    const x = view.getUint16(at, true);
    const y = view.getUint16(at + 2, true);
    const w = view.getUint16(at + 4, true);
    const h = view.getUint16(at + 6, true);
    at += 8;
    const size = w * h * 2;
    if (at + size > bytes.length) {
      return null;
    }
    rects.push({ x, y, w, h, pixels: bytes.slice(at, at + size) });
    at += size;
  }
  return at === bytes.length ? { rects } : null;
}

export function applyRawPatch(
  target: Uint8Array,
  width: number,
  height: number,
  patch: RawPatch,
): boolean {
  if (width <= 0 || height <= 0 || target.length < width * height * 2) {
    return false;
  }
  const stride = width * 2;
  // A patch is rejected as a whole before any bytes are written.
  for (const rect of patch.rects) {
    if (rect.x + rect.w > width || rect.y + rect.h > height) {
      return false;
    }
  }
  for (const rect of patch.rects) {
    const rowBytes = rect.w * 2;
    for (let row = 0; row < rect.h; row += 1) {
      const src = row * rowBytes;
      const dst = (rect.y + row) * stride + rect.x * 2;
      target.set(rect.pixels.subarray(src, src + rowBytes), dst);
    }
  }
  return true;
}

export function decodeJpegKeyframe(
  input: ArrayBuffer | ArrayBufferView | Uint8Array,
): Uint8Array | null {
  const bytes = toBytes(input);
  if (
    bytes.length < 4 ||
    bytes[0] !== 0xff ||
    bytes[1] !== 0xd8 ||
    bytes[bytes.length - 2] !== 0xff ||
    bytes[bytes.length - 1] !== 0xd9
  ) {
    return null;
  }
  return bytes.slice();
}

/** RGB565 travels high byte first on both sides of the remote channels. */
export function rgb565ToRgba(
  source: Uint8Array,
  width: number,
  height: number,
): Uint8ClampedArray<ArrayBuffer> {
  const pixels = Math.max(0, width * height);
  const out = new Uint8ClampedArray(pixels * 4);
  for (let index = 0; index < pixels; index += 1) {
    const at = index * 2;
    const value = ((source[at] ?? 0) << 8) | (source[at + 1] ?? 0);
    const r = (value >> 11) & 0x1f;
    const g = (value >> 5) & 0x3f;
    const b = value & 0x1f;
    out[index * 4] = (r << 3) | (r >> 2);
    out[index * 4 + 1] = (g << 2) | (g >> 4);
    out[index * 4 + 2] = (b << 3) | (b >> 2);
    out[index * 4 + 3] = 255;
  }
  return out;
}

export function rgbaToRgb565(rgba: Uint8ClampedArray): Uint8Array {
  const pixels = Math.floor(rgba.length / 4);
  const out = new Uint8Array(pixels * 2);
  for (let index = 0; index < pixels; index += 1) {
    const at = index * 4;
    const value =
      (((rgba[at] ?? 0) >> 3) << 11) |
      (((rgba[at + 1] ?? 0) >> 2) << 5) |
      ((rgba[at + 2] ?? 0) >> 3);
    out[index * 2] = value >> 8;
    out[index * 2 + 1] = value & 0xff;
  }
  return out;
}

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface SemanticNode {
  key: bigint;
  parent: bigint | null;
  rect: Rect;
  role: 0 | 1 | 2 | 3;
  tag: number;
  flags: number;
  text: Uint8Array;
  focusable: boolean;
  disabled: boolean;
  focused: boolean;
}

export interface SemanticSnapshot {
  version: number;
  width: number;
  height: number;
  focus: number;
  generations: Generations;
  nodes: SemanticNode[];
}

export function decodeSemanticSnapshot(
  input: ArrayBuffer | ArrayBufferView | Uint8Array,
): SemanticSnapshot | null {
  const bytes = toBytes(input);
  if (bytes.length < 30) {
    return null;
  }
  if (bytes[0] !== 0x56 || bytes[1] !== 0x53 || bytes[2] !== 0x4d || bytes[3] !== 0x31) {
    return null;
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 4;
  const u16 = () => {
    if (at + 2 > bytes.length) {
      return null;
    }
    const value = view.getUint16(at, true);
    at += 2;
    return value;
  };
  const u32 = () => {
    if (at + 4 > bytes.length) {
      return null;
    }
    const value = view.getUint32(at, true);
    at += 4;
    return value;
  };
  const i32 = () => {
    if (at + 4 > bytes.length) {
      return null;
    }
    const value = view.getInt32(at, true);
    at += 4;
    return value;
  };
  const u64 = () => {
    if (at + 8 > bytes.length) {
      return null;
    }
    const value = view.getBigUint64(at, true);
    at += 8;
    return value;
  };
  const version = u16();
  const width = u16();
  const height = u16();
  const focus = u16();
  const count = u16();
  if (
    version !== 1 ||
    version === null ||
    width === null ||
    height === null ||
    focus === null ||
    count === null ||
    at + 1 + 16 > bytes.length
  ) {
    return null;
  }
  const screen_id = bytes[at]!;
  at += 1;
  const topology_gen = u32();
  const viewport_gen = u32();
  const layout_gen = u32();
  const state_epoch = u32();
  if (
    topology_gen === null ||
    viewport_gen === null ||
    layout_gen === null ||
    state_epoch === null
  ) {
    return null;
  }
  const nodes: SemanticNode[] = [];
  for (let index = 0; index < count; index += 1) {
    const key = u64();
    const parentRaw = u64();
    const x = i32();
    const y = i32();
    const w = i32();
    const h = i32();
    if (
      key === null ||
      parentRaw === null ||
      x === null ||
      y === null ||
      w === null ||
      h === null ||
      at >= bytes.length
    ) {
      return null;
    }
    const role = bytes[at]!;
    at += 1;
    if (role > 3) {
      return null;
    }
    const tag = u16();
    if (tag === null || at >= bytes.length) {
      return null;
    }
    const flags = bytes[at]!;
    at += 1;
    const textLen = u16();
    if (textLen === null || at + textLen > bytes.length) {
      return null;
    }
    const text = bytes.slice(at, at + textLen);
    at += textLen;
    nodes.push({
      key,
      parent: parentRaw === 0xffff_ffff_ffff_ffffn ? null : parentRaw,
      rect: { x, y, w, h },
      role: role as 0 | 1 | 2 | 3,
      tag,
      flags,
      text,
      focusable: (flags & 1) !== 0,
      disabled: (flags & 2) !== 0,
      focused: (flags & 4) !== 0,
    });
  }
  if (at !== bytes.length) {
    return null;
  }
  return {
    version,
    width,
    height,
    focus,
    generations: { screen_id, topology_gen, viewport_gen, layout_gen, state_epoch },
    nodes,
  };
}

export interface GlyphRef {
  atlas: number;
  glyph: number;
  x: number;
  y: number;
  advance: number;
}

export interface TextRun {
  font: number;
  color: number;
  size_px: number;
  bytes: Uint8Array;
  glyphs: GlyphRef[];
}

export type DrawOp =
  | { op: 'fillRect'; rect: Rect; color: number }
  | { op: 'strokeRect'; rect: Rect; color: number; width: number }
  | { op: 'clip'; rect: Rect }
  | { op: 'resetClip' }
  | { op: 'image'; rect: Rect; resource: number }
  | { op: 'text'; rect: Rect; run: TextRun };

export type SceneNodeKind =
  | { kind: 'group'; children: number[] }
  | { kind: 'displayList'; ops: DrawOp[] }
  | { kind: 'text'; run: TextRun }
  | { kind: 'image'; resource: number }
  | { kind: 'bitmap'; resource: number; width: number; height: number };

export interface SceneNode {
  id: number;
  key: bigint;
  rect: Rect;
  kind: SceneNodeKind;
}

export interface SceneResource {
  hash: number;
  kind: 0 | 1 | 2 | 3;
  len: number;
  width: number;
  height: number;
}

export interface ScenePatch {
  full: boolean;
  nodes: SceneNode[];
  removed: number[];
  resources: SceneResource[];
}

export function decodeScenePatch(
  input: ArrayBuffer | ArrayBufferView | Uint8Array,
): ScenePatch | null {
  const bytes = toBytes(input);
  if (bytes.length < 11) {
    return null;
  }
  if (bytes[0] !== 0x56 || bytes[1] !== 0x53 || bytes[2] !== 0x43 || bytes[3] !== 0x31) {
    return null;
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 4;
  const take = (len: number): Uint8Array | null => {
    if (len < 0 || at + len > bytes.length) {
      return null;
    }
    const slice = bytes.subarray(at, at + len);
    at += len;
    return slice;
  };
  const u8 = () => take(1)?.[0] ?? null;
  const u16 = () => {
    const slice = take(2);
    return slice ? view.getUint16(slice.byteOffset - bytes.byteOffset, true) : null;
  };
  const u32 = () => {
    const slice = take(4);
    return slice ? view.getUint32(slice.byteOffset - bytes.byteOffset, true) : null;
  };
  const i16 = () => {
    const slice = take(2);
    return slice ? view.getInt16(slice.byteOffset - bytes.byteOffset, true) : null;
  };
  const i32 = () => {
    const slice = take(4);
    return slice ? view.getInt32(slice.byteOffset - bytes.byteOffset, true) : null;
  };
  const u64 = () => {
    const slice = take(8);
    return slice ? view.getBigUint64(slice.byteOffset - bytes.byteOffset, true) : null;
  };
  const rect = (): Rect | null => {
    const x = i32();
    const y = i32();
    const w = i32();
    const h = i32();
    return x === null || y === null || w === null || h === null ? null : { x, y, w, h };
  };
  const run = (): TextRun | null => {
    const font = u32();
    const color = u32();
    const size_px = u16();
    const textLen = u16();
    if (font === null || color === null || size_px === null || textLen === null) {
      return null;
    }
    const text = take(textLen);
    const glyphCount = u16();
    if (!text || glyphCount === null) {
      return null;
    }
    const glyphs: GlyphRef[] = [];
    for (let index = 0; index < glyphCount; index += 1) {
      const atlas = u32();
      const glyph = u16();
      const x = i16();
      const y = i16();
      const advance = u8();
      if (
        atlas === null ||
        glyph === null ||
        x === null ||
        y === null ||
        advance === null
      ) {
        return null;
      }
      glyphs.push({ atlas, glyph, x, y, advance });
    }
    return { font, color, size_px, bytes: text.slice(), glyphs };
  };

  const fullByte = u8();
  const nodeCount = u16();
  const removedCount = u16();
  const resourceCount = u16();
  if (
    fullByte === null ||
    nodeCount === null ||
    removedCount === null ||
    resourceCount === null
  ) {
    return null;
  }
  const nodes: SceneNode[] = [];
  for (let index = 0; index < nodeCount; index += 1) {
    const id = u32();
    const key = u64();
    const nodeRect = rect();
    const tag = u8();
    if (id === null || key === null || !nodeRect || tag === null) {
      return null;
    }
    let kind: SceneNodeKind;
    switch (tag) {
      case 0: {
        const count = u16();
        if (count === null) {
          return null;
        }
        const children: number[] = [];
        for (let child = 0; child < count; child += 1) {
          const childId = u32();
          if (childId === null) {
            return null;
          }
          children.push(childId);
        }
        kind = { kind: 'group', children };
        break;
      }
      case 1: {
        const count = u16();
        if (count === null) {
          return null;
        }
        const ops: DrawOp[] = [];
        for (let opIndex = 0; opIndex < count; opIndex += 1) {
          const opTag = u8();
          if (opTag === null) {
            return null;
          }
          switch (opTag) {
            case 0: {
              const opRect = rect();
              const color = u32();
              if (!opRect || color === null) {
                return null;
              }
              ops.push({ op: 'fillRect', rect: opRect, color });
              break;
            }
            case 1: {
              const opRect = rect();
              const color = u32();
              const width = u8();
              if (!opRect || color === null || width === null) {
                return null;
              }
              ops.push({ op: 'strokeRect', rect: opRect, color, width });
              break;
            }
            case 2: {
              const opRect = rect();
              if (!opRect) {
                return null;
              }
              ops.push({ op: 'clip', rect: opRect });
              break;
            }
            case 3:
              ops.push({ op: 'resetClip' });
              break;
            case 4: {
              const opRect = rect();
              const resource = u32();
              if (!opRect || resource === null) {
                return null;
              }
              ops.push({ op: 'image', rect: opRect, resource });
              break;
            }
            case 5: {
              const opRect = rect();
              if (!opRect) {
                return null;
              }
              const textRun = run();
              if (!textRun) {
                return null;
              }
              ops.push({ op: 'text', rect: opRect, run: textRun });
              break;
            }
            default:
              return null;
          }
        }
        kind = { kind: 'displayList', ops };
        break;
      }
      case 2: {
        const textRun = run();
        if (!textRun) {
          return null;
        }
        kind = { kind: 'text', run: textRun };
        break;
      }
      case 3: {
        const resource = u32();
        if (resource === null) {
          return null;
        }
        kind = { kind: 'image', resource };
        break;
      }
      case 4: {
        const resource = u32();
        const width = u16();
        const height = u16();
        if (resource === null || width === null || height === null) {
          return null;
        }
        kind = { kind: 'bitmap', resource, width, height };
        break;
      }
      default:
        return null;
    }
    nodes.push({ id, key, rect: nodeRect, kind });
  }
  const removed: number[] = [];
  for (let index = 0; index < removedCount; index += 1) {
    const id = u32();
    if (id === null) {
      return null;
    }
    removed.push(id);
  }
  const resources: SceneResource[] = [];
  for (let index = 0; index < resourceCount; index += 1) {
    const hash = u32();
    const kind = u8();
    const len = u32();
    const width = u16();
    const height = u16();
    if (
      hash === null ||
      kind === null ||
      kind > 3 ||
      len === null ||
      width === null ||
      height === null
    ) {
      return null;
    }
    resources.push({ hash, kind: kind as 0 | 1 | 2 | 3, len, width, height });
  }
  if (at !== bytes.length) {
    return null;
  }
  return { full: fullByte !== 0, nodes, removed, resources };
}

export interface ResourceBlob {
  hash: number;
  bytes: Uint8Array;
}

/** Resource bytes ride their own lane as `[hash u32 LE][bytes]`. */
export function decodeResourceFrame(
  input: ArrayBuffer | ArrayBufferView | Uint8Array,
): ResourceBlob | null {
  const bytes = toBytes(input);
  if (bytes.length < 4) {
    return null;
  }
  const hash = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(0, true);
  return { hash, bytes: bytes.slice(4) };
}

export function argbToCss(color: number): string {
  const value = color >>> 0;
  const alpha = ((value >>> 24) & 0xff) / 255;
  const red = (value >>> 16) & 0xff;
  const green = (value >>> 8) & 0xff;
  const blue = value & 0xff;
  return `rgba(${red}, ${green}, ${blue}, ${alpha.toFixed(3)})`;
}

export function decodeUtf8(bytes: Uint8Array): string {
  try {
    return new TextDecoder().decode(bytes);
  } catch {
    return '';
  }
}
