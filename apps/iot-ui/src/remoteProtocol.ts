/** Wire codecs for the three independent remote-screen channels, kept pure and DOM-free. */
import { wsEndpoint } from './endpoint';

export const PROTOCOL_VERSION = 2;
export const HEADER_BYTES = 24;

export const CAP_RAW565 = 1;
export const CAP_JPEG = 2;
export const CAP_SCENE = 4;
export const CAP_MIRROR_CONFIG = 8;
export const CAP_SCENE_TILES = 16;
export const CAP_SEMANTIC = 32;
export const CAP_SEMANTIC_DELTA = 64;

export const RESOURCE_KIND_RGB565 = 2;
export const RESOURCE_KIND_RGB565_TILE = 4;

export const MIRROR_MIN_QUALITY = 20;
export const MIRROR_MAX_QUALITY = 95;
export const MIRROR_DEFAULT_QUALITY = 65;
export const MIRROR_MIN_FPS = 1;
export const MIRROR_MAX_FPS = 30;
export const MIRROR_DEFAULT_FPS = 15;

export interface MirrorConfig {
  quality: number;
  max_fps: number;
}

export function clampMirrorConfig(config: MirrorConfig): MirrorConfig {
  return {
    quality: Math.max(
      MIRROR_MIN_QUALITY,
      Math.min(MIRROR_MAX_QUALITY, Math.round(config.quality)),
    ),
    max_fps: Math.max(MIRROR_MIN_FPS, Math.min(MIRROR_MAX_FPS, Math.round(config.max_fps))),
  };
}

export const DEFAULT_MIRROR_CONFIG: MirrorConfig = {
  quality: MIRROR_DEFAULT_QUALITY,
  max_fps: MIRROR_DEFAULT_FPS,
};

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

export function remoteGenerationKey(generations: Generations | null): string | null {
  return generations
    ? `${generations.topology_gen}:${generations.viewport_gen}:${generations.layout_gen}:${generations.state_epoch}`
    : null;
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

function parseMirrorFields(object: Record<string, unknown>): MirrorConfig | null | undefined {
  if (object.mirror_quality === undefined && object.mirror_fps === undefined) {
    return undefined;
  }
  const quality = intIn(object.mirror_quality, 0, 255);
  const max_fps = intIn(object.mirror_fps, 0, 255);
  if (quality === null || max_fps === null) {
    return null;
  }
  return { quality, max_fps };
}

function mirrorWireFields(mirror: MirrorConfig | undefined): Record<string, number> {
  return mirror
    ? { mirror_quality: mirror.quality & 0xff, mirror_fps: mirror.max_fps & 0xff }
    : {};
}

export interface Hello {
  screen_id: number;
  key: string;
  capabilities: number;
  mirror?: MirrorConfig;
}

export function encodeHello(hello: Hello): string {
  return JSON.stringify({
    t: 'hello',
    version: PROTOCOL_VERSION,
    screen_id: hello.screen_id,
    key: hello.key,
    caps: hello.capabilities >>> 0,
    ...mirrorWireFields(hello.mirror),
  });
}

export function parseHello(text: string): Hello | null {
  const object = parseJsonObject(text);
  if (!object || object.t !== 'hello' || object.version !== PROTOCOL_VERSION) {
    return null;
  }
  const screen_id = intIn(object.screen_id, 0, 255);
  const capabilities = intIn(object.caps, 0, 0xffff_ffff);
  const mirror = parseMirrorFields(object);
  if (
    screen_id === null ||
    typeof object.key !== 'string' ||
    capabilities === null ||
    mirror === null
  ) {
    return null;
  }
  return {
    screen_id,
    key: object.key,
    capabilities,
    ...(mirror ? { mirror } : {}),
  };
}

export interface RemoteButton {
  id: number;
  label: string;
}

function parseButtons(value: unknown): RemoteButton[] | null {
  if (value === undefined) {
    return [];
  }
  if (!Array.isArray(value)) {
    return null;
  }
  const buttons: RemoteButton[] = [];
  for (const item of value) {
    if (!isRecord(item) || typeof item.label !== 'string') {
      return null;
    }
    const id = intIn(item.id, 0, 255);
    if (id === null) {
      return null;
    }
    buttons.push({ id, label: item.label });
  }
  return buttons;
}

export interface Ready {
  screen_id: number;
  generations: Generations;
  capabilities: number;
  session: number;
  buttons: RemoteButton[];
  mirror?: MirrorConfig;
}

export function encodeReady(ready: Ready): string {
  return JSON.stringify({
    t: 'ready',
    version: PROTOCOL_VERSION,
    screen_id: ready.screen_id,
    ...generationsFields(ready.generations),
    caps: ready.capabilities >>> 0,
    session: ready.session >>> 0,
    buttons: ready.buttons.map((button) => ({ id: button.id & 0xff, label: button.label })),
    ...mirrorWireFields(ready.mirror),
  });
}

function parseReadyObject(object: Record<string, unknown>): Ready | null {
  if (object.t !== 'ready' || object.version !== PROTOCOL_VERSION) {
    return null;
  }
  const generations = parseGenerations(object);
  const capabilities = intIn(object.caps, 0, 0xffff_ffff);
  const session = intIn(object.session, 0, 0xffff_ffff);
  const buttons = parseButtons(object.buttons);
  const mirror = parseMirrorFields(object);
  if (!generations || capabilities === null || session === null || !buttons || mirror === null) {
    return null;
  }
  return {
    screen_id: generations.screen_id,
    generations,
    capabilities,
    session,
    buttons,
    ...(mirror ? { mirror } : {}),
  };
}

export function parseReady(text: string): Ready | null {
  const object = parseJsonObject(text);
  return object ? parseReadyObject(object) : null;
}

export function encodeAck(seq: number, generations: Generations): string {
  return JSON.stringify({
    t: 'ack',
    seq: seq & 0xffff,
    ...generationsFields(generations),
  });
}

function parseAckObject(
  object: Record<string, unknown>,
): { seq: number; generations: Generations } | null {
  if (object.t !== 'ack') {
    return null;
  }
  const seq = intIn(object.seq, 0, 0xffff);
  const generations = parseGenerations(object);
  return seq === null || !generations ? null : { seq, generations };
}

export function parseAck(text: string): { seq: number; generations: Generations } | null {
  const object = parseJsonObject(text);
  return object ? parseAckObject(object) : null;
}

export type ErrorCode =
  | 'bad-request'
  | 'unauthorized'
  | 'stale'
  | 'unsupported'
  | 'detached'
  | 'version'
  | 'capability';

export function encodeError(code: ErrorCode, generations: Generations): string {
  return JSON.stringify({ t: 'err', code, ...generationsFields(generations) });
}

function parseErrorObject(
  object: Record<string, unknown>,
): { code: ErrorCode | string; generations: Generations } | null {
  if (object.t !== 'err' || typeof object.code !== 'string') {
    return null;
  }
  const generations = parseGenerations(object);
  if (!generations) {
    return null;
  }
  return { code: object.code, generations };
}

export function parseError(
  text: string,
): { code: ErrorCode | string; generations: Generations } | null {
  const object = parseJsonObject(text);
  return object ? parseErrorObject(object) : null;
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

function parseDetachObject(object: Record<string, unknown>): Detach | null {
  if (object.t !== 'detach') {
    return null;
  }
  const screen_id = intIn(object.screen_id, 0, 255);
  const topology_gen = intIn(object.topology_gen, 0, 0xffff_ffff);
  if (screen_id === null || topology_gen === null || typeof object.reason !== 'string') {
    return null;
  }
  return { screen_id, topology_gen, reason: object.reason };
}

export function parseDetach(text: string): Detach | null {
  const object = parseJsonObject(text);
  return object ? parseDetachObject(object) : null;
}

export type PointerPhase = 'down' | 'move' | 'up' | 'cancel';

const POINTER_PHASES: readonly PointerPhase[] = ['down', 'move', 'up', 'cancel'];
const POINTER_PHASE_CODES: Record<PointerPhase, number> = {
  down: 0,
  move: 1,
  up: 2,
  cancel: 3,
};

function clampInt16(value: number): number {
  return Math.max(-32768, Math.min(32767, Math.round(value)));
}

function isPointerPhase(value: unknown): value is PointerPhase {
  return typeof value === 'string' && POINTER_PHASES.includes(value as PointerPhase);
}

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
    x: clampInt16(input.x),
    y: clampInt16(input.y),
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
    !isPointerPhase(phase)
  ) {
    return null;
  }
  return { id, seq, x, y, phase, generations };
}

export type ButtonPhase = 'down' | 'up';

export interface ButtonInput {
  id: number;
  seq: number;
  phase: ButtonPhase;
  generations: Generations;
}

export function encodeButton(input: ButtonInput): string {
  return JSON.stringify({
    t: 'button',
    ...generationsFields(input.generations),
    id: input.id & 0xff,
    seq: input.seq >>> 0,
    phase: input.phase,
  });
}

export function parseButton(text: string): ButtonInput | null {
  const object = parseJsonObject(text);
  if (!object || object.t !== 'button') {
    return null;
  }
  const generations = parseGenerations(object);
  const id = intIn(object.id, 0, 255);
  const seq = intIn(object.seq, 0, 0xffff_ffff);
  const phase = object.phase;
  if (
    !generations ||
    id === null ||
    seq === null ||
    (phase !== 'down' && phase !== 'up')
  ) {
    return null;
  }
  return { id, seq, phase, generations };
}

export function encodePointerPayload(input: PointerInput): Uint8Array {
  const out = new Uint8Array(10);
  const view = new DataView(out.buffer);
  out[0] = input.id & 0xff;
  view.setUint32(1, input.seq >>> 0, true);
  view.setInt16(5, clampInt16(input.x), true);
  view.setInt16(7, clampInt16(input.y), true);
  out[9] = POINTER_PHASE_CODES[input.phase];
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
  return {
    id: bytes[0]!,
    seq: view.getUint32(1, true),
    x: view.getInt16(5, true),
    y: view.getInt16(7, true),
    phase: POINTER_PHASES[bytes[9]! > 3 ? 3 : bytes[9]!]!,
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

export type SemanticOpAction =
  | { op: 'activate' }
  | { op: 'set-value'; value: number }
  | { op: 'text-commit'; text: string };

export function encodeSemanticOp(
  tag: number,
  seq: number,
  action: SemanticOpAction,
  generations: Generations,
): string {
  const base = {
    t: 'op',
    ...generationsFields(generations),
    tag: tag & 0xffff,
    seq: seq >>> 0,
    op: action.op,
  };
  if (action.op === 'set-value') {
    return JSON.stringify({ ...base, value: Math.round(action.value) });
  }
  if (action.op === 'text-commit') {
    return JSON.stringify({ ...base, text: clipUtf8(action.text, 64) });
  }
  return JSON.stringify(base);
}

export function encodeConfig(config: MirrorConfig): string {
  return JSON.stringify({
    t: 'config',
    quality: config.quality & 0xff,
    max_fps: config.max_fps & 0xff,
  });
}

function parseConfigObject(object: Record<string, unknown>): MirrorConfig | null {
  if (object.t !== 'config') {
    return null;
  }
  const quality = intIn(object.quality, 0, 255);
  const max_fps = intIn(object.max_fps, 0, 255);
  return quality === null || max_fps === null ? null : { quality, max_fps };
}

export function parseConfig(text: string): MirrorConfig | null {
  const object = parseJsonObject(text);
  return object ? parseConfigObject(object) : null;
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
  | { t: 'caps'; caps: number }
  | ({ t: 'config' } & MirrorConfig);

export function parseServerMessage(text: string): ServerMessage | null {
  const object = parseJsonObject(text);
  if (!object || typeof object.t !== 'string') {
    return null;
  }
  switch (object.t) {
    case 'ready': {
      const ready = parseReadyObject(object);
      return ready ? { t: 'ready', ...ready } : null;
    }
    case 'ack': {
      const ack = parseAckObject(object);
      return ack ? { t: 'ack', ...ack } : null;
    }
    case 'err': {
      const err = parseErrorObject(object);
      return err ? { t: 'err', ...err } : null;
    }
    case 'detach': {
      const detach = parseDetachObject(object);
      return detach ? { t: 'detach', ...detach } : null;
    }
    case 'caps': {
      const caps = intIn(object.caps, 0, 0xffff_ffff);
      return caps === null ? null : { t: 'caps', caps };
    }
    case 'config': {
      const config = parseConfigObject(object);
      return config === null ? null : { t: 'config', ...config };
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
  clip: Rect;
  role: 0 | 1 | 2 | 3;
  kind: number;
  tag: number;
  flags: number;
  number: number;
  text: Uint8Array;
  value: Uint8Array;
  focusable: boolean;
  disabled: boolean;
  focused: boolean;
  selected: boolean;
  pressed: boolean;
  clipped: boolean;
}

export interface SemanticSnapshot {
  version: number;
  width: number;
  height: number;
  focus: number;
  generations: Generations;
  nodes: SemanticNode[];
}

export const SemanticKind = {
  Group: 0,
  Text: 1,
  Button: 2,
  Switch: 3,
  Checkbox: 4,
  Radio: 5,
  Slider: 6,
  TextInput: 7,
  Select: 8,
  ToggleGroup: 9,
  Segmented: 10,
  Chip: 11,
  ListTile: 12,
  Custom: 13,
} as const;

function readSemanticNodeV2(
  bytes: Uint8Array,
  view: DataView,
  start: number,
): { node: SemanticNode; next: number } | null {
  let at = start;
  const has = (size: number) => at + size <= bytes.length;
  const u16 = () => {
    if (!has(2)) return null;
    const value = view.getUint16(at, true);
    at += 2;
    return value;
  };
  const i32 = () => {
    if (!has(4)) return null;
    const value = view.getInt32(at, true);
    at += 4;
    return value;
  };
  const u64 = () => {
    if (!has(8)) return null;
    const value = view.getBigUint64(at, true);
    at += 8;
    return value;
  };
  const key = u64();
  const parentRaw = u64();
  const x = i32();
  const y = i32();
  const w = i32();
  const h = i32();
  const cx = i32();
  const cy = i32();
  const cw = i32();
  const ch = i32();
  if (
    key === null ||
    parentRaw === null ||
    x === null ||
    y === null ||
    w === null ||
    h === null ||
    cx === null ||
    cy === null ||
    cw === null ||
    ch === null ||
    !has(2)
  ) {
    return null;
  }
  const role = bytes[at]!;
  at += 1;
  if (role > 3) {
    return null;
  }
  if (!has(1)) {
    return null;
  }
  const kind = bytes[at]!;
  at += 1;
  if (kind > SemanticKind.Custom) {
    return null;
  }
  const tag = u16();
  if (tag === null || !has(1)) {
    return null;
  }
  const flags = bytes[at]!;
  at += 1;
  const number = i32();
  if (number === null) {
    return null;
  }
  const textLen = u16();
  if (textLen === null || !has(textLen)) {
    return null;
  }
  const text = bytes.slice(at, at + textLen);
  at += textLen;
  const valueLen = u16();
  if (valueLen === null || !has(valueLen)) {
    return null;
  }
  const value = bytes.slice(at, at + valueLen);
  at += valueLen;
  return {
    node: {
      key,
      parent: parentRaw === 0xffff_ffff_ffff_ffffn ? null : parentRaw,
      rect: { x, y, w, h },
      clip: { x: cx, y: cy, w: cw, h: ch },
      role: role as 0 | 1 | 2 | 3,
      kind,
      tag,
      flags,
      number,
      text,
      value,
      focusable: (flags & 1) !== 0,
      disabled: (flags & 2) !== 0,
      focused: (flags & 4) !== 0,
      selected: (flags & 8) !== 0,
      pressed: (flags & 16) !== 0,
      clipped: (flags & 32) !== 0,
    },
    next: at,
  };
}

export function decodeSemanticSnapshot(
  input: ArrayBuffer | ArrayBufferView | Uint8Array,
): SemanticSnapshot | null {
  const bytes = toBytes(input);
  if (bytes.length < 30) {
    return null;
  }
  const magic = String.fromCharCode(bytes[0]!, bytes[1]!, bytes[2]!, bytes[3]!);
  if (magic !== 'VSM1' && magic !== 'VSM2') {
    return null;
  }
  const v2 = magic === 'VSM2';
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
    version === null ||
    version !== (v2 ? 2 : 1) ||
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
    if (v2) {
      const parsed = readSemanticNodeV2(bytes, view, at);
      if (!parsed) {
        return null;
      }
      nodes.push(parsed.node);
      at = parsed.next;
      continue;
    }
    const decoded = (() => {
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
      const kind = role === 1 ? 1 : role === 2 ? 2 : role === 3 ? 13 : 0;
      const rect = { x, y, w, h };
      return {
        key,
        parent: parentRaw === 0xffff_ffff_ffff_ffffn ? null : parentRaw,
        rect,
        clip: rect,
        role: role as 0 | 1 | 2 | 3,
        kind,
        tag,
        flags,
        number: 0,
        text,
        value: new Uint8Array(),
        focusable: (flags & 1) !== 0,
        disabled: (flags & 2) !== 0,
        focused: (flags & 4) !== 0,
        selected: false,
        pressed: false,
        clipped: false,
      };
    })();
    if (!decoded) {
      return null;
    }
    nodes.push(decoded);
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

export interface SemanticDelta {
  version: number;
  width: number;
  height: number;
  focus: number;
  generations: Generations;
  changed: SemanticNode[];
  removed: bigint[];
}

/** Decodes a `VSMD` node-level semantic delta against a previously acknowledged baseline. */
export function decodeSemanticDelta(
  input: ArrayBuffer | ArrayBufferView | Uint8Array,
): SemanticDelta | null {
  const bytes = toBytes(input);
  if (bytes.length < 33) {
    return null;
  }
  const magic = String.fromCharCode(bytes[0]!, bytes[1]!, bytes[2]!, bytes[3]!);
  if (magic !== 'VSMD') {
    return null;
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 4;
  const u16 = () => {
    if (at + 2 > bytes.length) return null;
    const value = view.getUint16(at, true);
    at += 2;
    return value;
  };
  const u32 = () => {
    if (at + 4 > bytes.length) return null;
    const value = view.getUint32(at, true);
    at += 4;
    return value;
  };
  const u64 = () => {
    if (at + 8 > bytes.length) return null;
    const value = view.getBigUint64(at, true);
    at += 8;
    return value;
  };
  const deltaVersion = u16();
  const version = u16();
  const width = u16();
  const height = u16();
  const focus = u16();
  if (
    deltaVersion !== 1 ||
    version === null ||
    width === null ||
    height === null ||
    focus === null ||
    at + 1 + 16 + 4 > bytes.length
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
  const changedCount = u16();
  const removedCount = u16();
  if (changedCount === null || removedCount === null) {
    return null;
  }
  const changed: SemanticNode[] = [];
  for (let index = 0; index < changedCount; index += 1) {
    const parsed = readSemanticNodeV2(bytes, view, at);
    if (!parsed) {
      return null;
    }
    changed.push(parsed.node);
    at = parsed.next;
  }
  const removed: bigint[] = [];
  for (let index = 0; index < removedCount; index += 1) {
    const key = u64();
    if (key === null) {
      return null;
    }
    removed.push(key);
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
    changed,
    removed,
  };
}

/** Applies a decoded node delta to a baseline tree, keeping baseline node order where possible. */
export function applySemanticDelta(
  base: SemanticSnapshot,
  delta: SemanticDelta,
): SemanticSnapshot | null {
  if (base.generations.screen_id !== delta.generations.screen_id) {
    return null;
  }
  const changed = new Map<bigint, SemanticNode>();
  for (const node of delta.changed) {
    changed.set(node.key, node);
  }
  const removed = new Set<bigint>(delta.removed);
  const replaced = new Set<bigint>();
  const nodes: SemanticNode[] = [];
  for (const node of base.nodes) {
    if (removed.has(node.key)) {
      continue;
    }
    const replacement = changed.get(node.key);
    if (replacement) {
      nodes.push(replacement);
      replaced.add(node.key);
    } else {
      nodes.push(node);
    }
  }
  for (const node of delta.changed) {
    if (!replaced.has(node.key)) {
      nodes.push(node);
    }
  }
  return {
    version: delta.version,
    width: delta.width,
    height: delta.height,
    focus: delta.focus,
    generations: delta.generations,
    nodes,
  };
}

/** Decodes either a full `VSM1`/`VSM2` snapshot or a `VSMD` delta against `base`. */
export function decodeSemanticUpdate(
  base: SemanticSnapshot | null,
  input: ArrayBuffer | ArrayBufferView | Uint8Array,
): SemanticSnapshot | null {
  const bytes = toBytes(input);
  if (
    bytes.length >= 4 &&
    String.fromCharCode(bytes[0]!, bytes[1]!, bytes[2]!, bytes[3]!) === 'VSMD'
  ) {
    const delta = decodeSemanticDelta(bytes);
    return delta && base ? applySemanticDelta(base, delta) : null;
  }
  return decodeSemanticSnapshot(bytes);
}
export interface SnapshotChunk {
  index: number;
  count: number;
  bytes: Uint8Array;
}

/** Snapshot baseline/delta chunks ride `[index u16][count u16][bytes]`. */
export function decodeSnapshotChunk(
  input: ArrayBuffer | ArrayBufferView | Uint8Array,
): SnapshotChunk | null {
  const bytes = toBytes(input);
  if (bytes.length < 4) {
    return null;
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const index = view.getUint16(0, true);
  const count = view.getUint16(2, true);
  if (count === 0 || index >= count) {
    return null;
  }
  return { index, count, bytes: bytes.slice(4) };
}

export interface ResourceTile {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface ResourceChunk {
  hash: number;
  kind: number;
  width: number;
  height: number;
  index: number;
  count: number;
  bytes: Uint8Array;
  tile?: ResourceTile;
}

/**
 * Resource chunks ride `[hash u32][kind u8][width u16][height u16][index u16][count u16][bytes]`.
 * Tile chunks append `[x u16][y u16][w u16][h u16]` before their bounded RGB565 pixels.
 */
export function decodeResourceChunk(
  input: ArrayBuffer | ArrayBufferView | Uint8Array,
): ResourceChunk | null {
  const bytes = toBytes(input);
  if (bytes.length < 13) {
    return null;
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const hash = view.getUint32(0, true);
  const kind = bytes[4]!;
  const width = view.getUint16(5, true);
  const height = view.getUint16(7, true);
  const index = view.getUint16(9, true);
  const count = view.getUint16(11, true);
  if (width === 0 || height === 0 || count === 0 || index >= count) {
    return null;
  }
  if (kind === RESOURCE_KIND_RGB565_TILE) {
    if (bytes.length < 21) {
      return null;
    }
    const x = view.getUint16(13, true);
    const y = view.getUint16(15, true);
    const w = view.getUint16(17, true);
    const h = view.getUint16(19, true);
    if (w === 0 || h === 0 || x + w > width || y + h > height) {
      return null;
    }
    if (bytes.length - 21 !== w * h * 2) {
      return null;
    }
    return {
      hash,
      kind,
      width,
      height,
      index,
      count,
      tile: { x, y, w, h },
      bytes: bytes.slice(21),
    };
  }
  return { hash, kind, width, height, index, count, bytes: bytes.slice(13) };
}

export function decodeUtf8(bytes: Uint8Array): string {
  try {
    return new TextDecoder().decode(bytes);
  } catch {
    return '';
  }
}
