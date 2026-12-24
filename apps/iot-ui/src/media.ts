/**
 * The browser half of the media lanes: microphone in, speaker out, device camera in, browser
 * camera out. Frames are the same binary layout the firmware parses, so the socket carries
 * them beside the JSON.
 */

export const LANE_AUDIO_OUT = 0x11;
export const LANE_AUDIO_IN = 0x12;
export const LANE_VIDEO_OUT = 0x13;
export const LANE_VIDEO_IN = 0x17;
/** Browser file batches: `[lane][count][u16 BE len + opus]...`. */
export const LANE_AUDIO_FILE = 0x15;
export const LANE_RECORDING = 0x16;

export interface RecordingChunk {
  id: number;
  total: number;
  offset: number;
  data: Uint8Array;
}

/** Splits the flash payload into the Opus packets it stores: `[u16 BE len][packet][pad to 4]`. */
export function parseRecordingPackets(bytes: Uint8Array): Uint8Array[] {
  const packets: Uint8Array[] = [];
  let at = 0;
  while (at < bytes.length) {
    if (at + 2 > bytes.length) {
      throw new Error('recording payload ends inside a frame header');
    }
    const length = (bytes[at]! << 8) | bytes[at + 1]!;
    const aligned = (2 + length + 3) & ~3;
    if (length === 0 || at + aligned > bytes.length) {
      throw new Error('recording payload carries an invalid Opus frame');
    }
    packets.push(bytes.slice(at + 2, at + 2 + length));
    at += aligned;
  }
  if (packets.length === 0) {
    throw new Error('recording payload has no Opus frames');
  }
  return packets;
}

/** Parses one `[lane, 1, id, total u32, offset u32, payload]` download frame. */
export function parseRecordingChunk(bytes: Uint8Array): RecordingChunk | null {
  if (bytes.length < 11 || bytes[0] !== LANE_RECORDING || bytes[1] !== 1) {
    return null;
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  return {
    id: bytes[2] ?? 0,
    total: view.getUint32(3),
    offset: view.getUint32(7),
    data: bytes.slice(11),
  };
}

/** The panel window; camera streams may pick a smaller preset and are scaled on display. */
export const CAMERA_WIDTH = 320;
export const CAMERA_HEIGHT = 240;
/** The browser camera's default 320x240 geometry, decoded onto the panel. */
export const UPLINK_WIDTH = CAMERA_WIDTH;
export const UPLINK_HEIGHT = CAMERA_HEIGHT;
/** The device lane's JPEG cap; a browser frame above it is re-encoded lower or skipped. */
export const UPLINK_JPEG_MAX = 256 * 1_024;
/** Selectable JPEG geometries for both directions; each side is a whole JPEG MCU. */
export const VIDEO_RESOLUTIONS = [
  { value: '160x120', width: 160, height: 120 },
  { value: '256x192', width: 256, height: 192 },
  { value: '320x240', width: 320, height: 240 },
] as const;
export type VideoResolution = (typeof VIDEO_RESOLUTIONS)[number]['value'];
export type VideoFormat = 'color' | 'gray';
/** Resource tiers; each board maps them to its own per-second byte and work ceilings. */
export const RESOURCE_TIERS = ['low', 'medium', 'high', 'unlimited'] as const;
export type ResourceTier = (typeof RESOURCE_TIERS)[number];
export const DEFAULT_RESOURCE_TIER: ResourceTier = 'medium';
export interface VideoSettings {
  resolution: VideoResolution;
  quality: number;
  format: VideoFormat;
}
export const VIDEO_QUALITIES = [40, 60, 80, 100] as const;
export const DEFAULT_CAMERA_SETTINGS: VideoSettings = {
  resolution: '320x240',
  quality: 80,
  format: 'color',
};
export const DEFAULT_REMOTE_SETTINGS: VideoSettings = {
  resolution: '320x240',
  quality: 60,
  format: 'color',
};
export function videoGeometry(resolution: string): {
  width: number;
  height: number;
} {
  const found = VIDEO_RESOLUTIONS.find((entry) => entry.value === resolution);
  return found
    ? { width: found.width, height: found.height }
    : { width: CAMERA_WIDTH, height: CAMERA_HEIGHT };
}

/** Packs one browser JPEG picture for the device lane. */
export function packCameraJpeg(
  width: number,
  height: number,
  jpeg: Uint8Array,
): Uint8Array {
  const packet = new Uint8Array(5 + jpeg.length);
  packet[0] = LANE_VIDEO_IN;
  packet[1] = width >> 8;
  packet[2] = width & 0xff;
  packet[3] = height >> 8;
  packet[4] = height & 0xff;
  packet.set(jpeg, 5);
  return packet;
}

/** Packs up to `count` packets into one binary file batch, with the whole frame kept under 32 KiB. */
export function packFileBatch(
  packets: Uint8Array[],
  from: number,
  count: number,
  maxPackets = FILE_BATCH_PACKETS,
): Uint8Array {
  const limit = Math.max(
    0,
    Math.min(count, packets.length - from, FILE_BATCH_PACKETS, maxPackets),
  );
  let used = 0;
  let length = 2;
  while (used < limit) {
    const packet = packets[from + used];
    const next = length + 2 + packet.length;
    if (next >= FILE_BATCH_BYTES) {
      break;
    }
    length = next;
    used += 1;
  }
  const frame = new Uint8Array(length);
  frame[0] = LANE_AUDIO_FILE;
  frame[1] = used;
  let at = 2;
  for (let index = 0; index < used; index += 1) {
    const packet = packets[from + index];
    frame[at] = packet.length >> 8;
    frame[at + 1] = packet.length & 0xff;
    frame.set(packet, at + 2);
    at += 2 + packet.length;
  }
  return frame;
}

/** The wire rate; both ends encode and decode at 16 kHz. */
const AUDIO_RATE = 16_000;
/** The device microphone's fixed uplink frame. */
export const OPUS_FRAME_MS = 20;
export const FRAME_MS_OPTIONS = [20, 40, 60] as const;
export type FrameMs = (typeof FRAME_MS_OPTIONS)[number];
export const LIVE_BITRATES = [16_000, 24_000, 32_000, 48_000] as const;
export const FILE_BITRATES = [24_000, 48_000, 64_000, 96_000] as const;
export const FILE_BATCH_OPTIONS = [10, 25, 50, 100, 200] as const;
export const OPUS_BITRATE = 24_000;
export const FILE_OPUS_BITRATE = 48_000;
export interface AudioConfig {
  frameMs: FrameMs;
  liveBitrate: number;
  fileBitrate: number;
  fileBatch: number;
}
export const DEFAULT_AUDIO_CONFIG: AudioConfig = {
  frameMs: 20,
  liveBitrate: OPUS_BITRATE,
  fileBitrate: FILE_OPUS_BITRATE,
  fileBatch: 50,
};
/** A file is prefilled two seconds ahead and topped up in 200 ms batches. */
export function prefillPackets(frameMs: number): number {
  return Math.max(1, Math.round(2_000 / frameMs));
}
export const FILE_PREFILL_PACKETS = prefillPackets(
  DEFAULT_AUDIO_CONFIG.frameMs,
);
export const FILE_BATCH_PACKETS = 200;
/** The whole binary frame stays within 32 KiB, inside the S3 firmware's 33 KiB control RX. */
export const FILE_BATCH_BYTES = 32 * 1_024;
const FILE_PUMP_MS = 200;
/** The playback context's rate: the decoder outputs at it directly, with no upsampler. */
const OUTPUT_RATE = 48_000;
/** 200 ms of decoded 48 kHz audio: enough to ride the link's measured 24–738 ms RTT jitter
 * without starting on a ring that is already empty. */
export const PLAYBACK_PRIME_SAMPLES = Math.round(OUTPUT_RATE * 0.2);
/** Neutral browser-uplink probe cadence; the device's upload budget admits the frames. */
export const UPLINK_PROBE_MS = 100;
/** JPEG quality for the uplink; at 0.6 a frame stays well under the lane cap. */
export const UPLINK_QUALITY = 0.6;

interface EncodedAudioChunkLike {
  readonly byteLength: number;
  copyTo(destination: Uint8Array): void;
}

interface AudioDataLike {
  readonly format: string;
  readonly numberOfFrames: number;
  readonly numberOfChannels: number;
  copyTo(destination: ArrayBufferView, options?: Record<string, unknown>): void;
  close(): void;
}

interface AudioEncoderLike {
  configure(config: Record<string, unknown>): void;
  reset?: () => void;
  encode(data: AudioDataLike): void;
  flush(): Promise<void>;
  close(): void;
}

interface AudioDecoderLike {
  configure(config: Record<string, unknown>): void;
  decode(chunk: EncodedAudioChunkLike): void;
  flush?: () => Promise<void>;
  close(): void;
}

interface AudioDataInitLike {
  format: string;
  sampleRate: number;
  numberOfFrames: number;
  numberOfChannels: number;
  timestamp: number;
  data: ArrayBufferView;
}

interface EncodedAudioChunkInitLike {
  type: 'key' | 'delta';
  timestamp: number;
  duration?: number;
  data: ArrayBufferView;
}

interface WebCodecs {
  AudioEncoder?: {
    new (init: {
      output: (chunk: EncodedAudioChunkLike) => void;
      error: (error: unknown) => void;
    }): AudioEncoderLike;
    isConfigSupported?: (
      config: Record<string, unknown>,
    ) => Promise<{ supported: boolean }>;
  };
  AudioDecoder?: {
    new (init: {
      output: (data: AudioDataLike) => void;
      error: (error: unknown) => void;
    }): AudioDecoderLike;
    isConfigSupported?: (
      config: Record<string, unknown>,
    ) => Promise<{ supported: boolean }>;
  };
  AudioData?: new (init: AudioDataInitLike) => AudioDataLike;
  EncodedAudioChunk?: new (
    init: EncodedAudioChunkInitLike,
  ) => EncodedAudioChunkLike;
}

export function audioEncoderConfig(
  bitrate: number,
  frameMs: FrameMs,
): Record<string, unknown> {
  return {
    codec: 'opus',
    sampleRate: AUDIO_RATE,
    numberOfChannels: 1,
    bitrate,
    opus: { frameDuration: frameMs * 1_000 },
  };
}

const AUDIO_DECODER_CONFIG: Record<string, unknown> = {
  codec: 'opus',
  sampleRate: OUTPUT_RATE,
  numberOfChannels: 1,
};

/** WebCodecs is the codec, not a dependency: a browser without it says so instead of sending
 * μ-law that no longer has a receiver. */
function webCodecs(): Required<WebCodecs> {
  const codecs = globalThis as unknown as WebCodecs;
  if (
    !codecs.AudioEncoder ||
    !codecs.AudioDecoder ||
    !codecs.AudioData ||
    !codecs.EncodedAudioChunk
  ) {
    throw new Error(
      'this browser has no WebCodecs audio (AudioEncoder/AudioDecoder); use Chrome or Edge over HTTPS',
    );
  }
  return codecs as Required<WebCodecs>;
}

const RECORDING_RATE = 16_000;
const OPUS_GRANULE_RATE = 48_000;
const OPUS_GRANULE_SAMPLES = (OPUS_GRANULE_RATE * OPUS_FRAME_MS) / 1_000;
/** One logical stream per file, so a fixed serial is unambiguous. */
const OGG_SERIAL = 0x564c_5200;
const OGG_HEADER_BYTES = 27;

/** Ogg CRC-32: poly 0x04c11db7, MSB-first, init and final 0. */
const OGG_CRC = (() => {
  const table = new Uint32Array(256);
  for (let index = 0; index < 256; index += 1) {
    let value = index << 24;
    for (let bit = 0; bit < 8; bit += 1) {
      value =
        value & 0x8000_0000
          ? ((value << 1) ^ 0x04c1_1db7) >>> 0
          : (value << 1) >>> 0;
    }
    table[index] = value;
  }
  return table;
})();

function oggCrc(bytes: Uint8Array): number {
  let crc = 0;
  for (const byte of bytes) {
    crc = ((crc << 8) ^ OGG_CRC[((crc >>> 24) ^ byte) & 0xff]!) >>> 0;
  }
  return crc;
}

/** Lacing values for one packet; a length that ends on 255 keeps a final 0 segment. */
function oggLacing(length: number): number[] {
  const segments: number[] = [];
  let left = length;
  while (left >= 255) {
    segments.push(255);
    left -= 255;
  }
  segments.push(left);
  return segments;
}

function oggPage(
  flags: number,
  granule: number,
  sequence: number,
  lacing: number[],
  payload: Uint8Array,
): Uint8Array {
  const page = new Uint8Array(
    OGG_HEADER_BYTES + lacing.length + payload.length,
  );
  page.set([0x4f, 0x67, 0x67, 0x53], 0);
  page[5] = flags;
  const view = new DataView(page.buffer);
  view.setUint32(6, granule, true);
  view.setUint32(14, OGG_SERIAL, true);
  view.setUint32(18, sequence, true);
  page[26] = lacing.length;
  page.set(lacing, OGG_HEADER_BYTES);
  page.set(payload, OGG_HEADER_BYTES + lacing.length);
  view.setUint32(22, oggCrc(page), true);
  return page;
}

/** Mono 16 kHz OpusHead; pre-skip stays 0 because the download stream carries no encoder
 * lookahead, and trimming the usual 80 ms would cut real audio. */
function opusHead(): Uint8Array {
  const head = new Uint8Array(19);
  head.set([0x4f, 0x70, 0x75, 0x73, 0x48, 0x65, 0x61, 0x64], 0);
  head[8] = 1;
  head[9] = 1;
  new DataView(head.buffer).setUint32(12, RECORDING_RATE, true);
  return head;
}

function opusTags(): Uint8Array {
  const vendor = new TextEncoder().encode('vanling-iot');
  const tags = new Uint8Array(8 + 4 + vendor.length + 4);
  tags.set([0x4f, 0x70, 0x75, 0x73, 0x54, 0x61, 0x67, 0x73], 0);
  new DataView(tags.buffer).setUint32(8, vendor.length, true);
  tags.set(vendor, 12);
  return tags;
}

function concatBytes(parts: Uint8Array[]): Uint8Array {
  let total = 0;
  for (const part of parts) {
    total += part.length;
  }
  const out = new Uint8Array(total);
  let at = 0;
  for (const part of parts) {
    out.set(part, at);
    at += part.length;
  }
  return out;
}

/** Muxes the flash payload into an Ogg Opus file; Opus packets are copied, never re-encoded. */
export function recordingOgg(bytes: Uint8Array): Uint8Array {
  const packets = parseRecordingPackets(bytes);
  const pages: Uint8Array[] = [];
  let sequence = 0;
  const emit = (
    flags: number,
    granule: number,
    lacing: number[],
    payload: Uint8Array,
  ) => {
    pages.push(oggPage(flags, granule, sequence, lacing, payload));
    sequence += 1;
  };
  const head = opusHead();
  emit(0x02, 0, oggLacing(head.length), head);
  const tags = opusTags();
  emit(0, 0, oggLacing(tags.length), tags);
  let lacing: number[] = [];
  let chunks: Uint8Array[] = [];
  let payloadBytes = 0;
  let granule = 0;
  let pageGranule = 0;
  const flush = (eos: boolean) => {
    if (lacing.length === 0) {
      return;
    }
    const payload = new Uint8Array(payloadBytes);
    let at = 0;
    for (const chunk of chunks) {
      payload.set(chunk, at);
      at += chunk.length;
    }
    emit(eos ? 0x04 : 0, pageGranule, lacing, payload);
    lacing = [];
    chunks = [];
    payloadBytes = 0;
  };
  packets.forEach((packet, index) => {
    const segments = oggLacing(packet.length);
    if (lacing.length + segments.length > 255) {
      flush(false);
    }
    lacing.push(...segments);
    chunks.push(packet);
    payloadBytes += packet.length;
    granule += OPUS_GRANULE_SAMPLES;
    pageGranule = granule;
    if (index === packets.length - 1) {
      flush(true);
    }
  });
  return concatBytes(pages);
}

const WAV_RATE = 16_000;
const WAV_DECIMATE = OUTPUT_RATE / WAV_RATE;

/** Decodes the flash payload into a 16 kHz mono 16-bit WAV; averaging three 48 kHz samples
 * restores the 16 kHz capture rate without aliasing the band-limited Opus output. */
export async function recordingWav(bytes: Uint8Array): Promise<Uint8Array> {
  const packets = parseRecordingPackets(bytes);
  const codecs = webCodecs();
  const chunks: Int16Array[] = [];
  let frames = 0;
  let carry = new Float32Array(0);
  let failure: unknown = null;
  const append = (samples: Float32Array) => {
    const joined = new Float32Array(carry.length + samples.length);
    joined.set(carry, 0);
    joined.set(samples, carry.length);
    const groups = Math.floor(joined.length / WAV_DECIMATE);
    const pcm = new Int16Array(groups);
    for (let group = 0; group < groups; group += 1) {
      const at = group * WAV_DECIMATE;
      const value =
        (joined[at]! + joined[at + 1]! + joined[at + 2]!) / WAV_DECIMATE;
      pcm[group] = Math.max(
        -0x8000,
        Math.min(0x7fff, Math.round(value * 0x8000)),
      );
    }
    carry = joined.slice(groups * WAV_DECIMATE);
    if (groups > 0) {
      chunks.push(pcm);
      frames += groups;
    }
  };
  const decoder = new codecs.AudioDecoder({
    output: (data) => {
      try {
        if (failure) {
          return;
        }
        const samples = new Float32Array(data.numberOfFrames);
        data.copyTo(samples, { planeIndex: 0, format: 'f32-planar' });
        append(samples);
      } catch (error) {
        failure = error;
      } finally {
        data.close();
      }
    },
    error: (error) => {
      failure = error;
    },
  });
  try {
    decoder.configure(AUDIO_DECODER_CONFIG);
    let timestamp = 0;
    for (const packet of packets) {
      if (failure) {
        break;
      }
      decoder.decode(
        new codecs.EncodedAudioChunk({
          type: 'key',
          timestamp,
          duration: OPUS_FRAME_MS * 1_000,
          data: packet,
        }),
      );
      timestamp += OPUS_FRAME_MS * 1_000;
    }
    if (decoder.flush) {
      await decoder.flush();
    }
  } finally {
    try {
      decoder.close();
    } catch {
      // already closed by a decoder error
    }
  }
  if (failure) {
    throw failure;
  }
  if (frames === 0) {
    throw new Error('the recording decoded to no audio');
  }
  return wavFile(chunks, frames);
}

function wavFile(chunks: Int16Array[], frames: number): Uint8Array {
  const dataBytes = frames * 2;
  const out = new Uint8Array(44 + dataBytes);
  const view = new DataView(out.buffer);
  const tag = (at: number, text: string) => {
    for (let index = 0; index < text.length; index += 1) {
      out[at + index] = text.charCodeAt(index);
    }
  };
  tag(0, 'RIFF');
  view.setUint32(4, 36 + dataBytes, true);
  tag(8, 'WAVE');
  tag(12, 'fmt ');
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, WAV_RATE, true);
  view.setUint32(28, WAV_RATE * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  tag(36, 'data');
  view.setUint32(40, dataBytes, true);
  let at = 44;
  for (const chunk of chunks) {
    for (const sample of chunk) {
      out[at] = sample & 0xff;
      out[at + 1] = (sample >> 8) & 0xff;
      at += 2;
    }
  }
  return out;
}

async function ensureEncoderSupported(
  Encoder: NonNullable<WebCodecs['AudioEncoder']>,
  config: Record<string, unknown>,
) {
  if (!Encoder.isConfigSupported) {
    return;
  }
  const support = await Encoder.isConfigSupported(config);
  if (!support.supported) {
    throw new Error('this browser cannot encode Opus audio');
  }
}

/** A fixed ring of mono floats; a slow consumer drops the oldest samples, never the newest. */
class Ring {
  private readonly data: Float32Array;
  private read = 0;
  private count = 0;

  constructor(capacity: number) {
    this.data = new Float32Array(capacity);
  }

  get filled(): number {
    return this.count;
  }

  push(samples: Float32Array) {
    for (const sample of samples) {
      if (this.count === this.data.length) {
        this.read = (this.read + 1) % this.data.length;
        this.count -= 1;
      }
      this.data[(this.read + this.count) % this.data.length] = sample;
      this.count += 1;
    }
  }

  shift(): number | null {
    if (this.count === 0) {
      return null;
    }
    const value = this.data[this.read];
    this.read = (this.read + 1) % this.data.length;
    this.count -= 1;
    return value;
  }
}

/** Formats milliseconds as `m:ss`, or `h:mm:ss` from an hour up. */
export function formatClock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1_000));
  const hours = Math.floor(total / 3_600);
  const minutes = Math.floor((total % 3_600) / 60);
  const seconds = String(total % 60).padStart(2, '0');
  return hours > 0
    ? `${hours}:${String(minutes).padStart(2, '0')}:${seconds}`
    : `${minutes}:${seconds}`;
}

/** Whether the playout ring holds enough to start; a run that went dry re-primes instead of
 * clicking through the gap sample by sample. */
export function playoutReady(filled: number, primed: boolean): boolean {
  if (filled === 0) {
    return false;
  }
  return primed || filled >= PLAYBACK_PRIME_SAMPLES;
}

/** A resampler's fractional position and last source sample, carried across callbacks. */
export interface ChunkState {
  previous: number;
  phase: number;
}

/**
 * Resamples an already low-passed microphone chunk from its context rate to the wire's
 * 16 kHz. A fixed integer divisor plays every rate that is not a multiple of 16 kHz slowly
 * (`Math.round(44_100 / 16_000) = 3` turns 44.1 kHz into a 14.7 kHz wire), so the position is
 * fractional and continuous across callbacks.
 */
export function downsampleChunk(
  input: Float32Array,
  rate: number,
  state: ChunkState,
): Float32Array {
  if (input.length === 0) {
    return input;
  }
  const step = rate / AUDIO_RATE;
  const out = new Float32Array(Math.ceil(input.length / step) + 1);
  const at = (index: number) =>
    index === 0 ? state.previous : input[Math.min(index - 1, input.length - 1)];
  let phase = state.phase;
  let count = 0;
  while (phase < input.length && count < out.length) {
    const whole = Math.floor(phase);
    const fraction = phase - whole;
    const a = at(whole);
    const b = at(whole + 1);
    out[count] = a + (b - a) * fraction;
    count += 1;
    phase += step;
  }
  state.phase = phase - input.length;
  state.previous = input[input.length - 1];
  return out.subarray(0, count);
}

export interface MediaHandlers {
  /** A frame for `/ws`: the browser's voice rides the control lane. */
  sendBinary: (frame: Uint8Array) => boolean;
  /** A frame for `/ws/video`: the browser's picture has its own connection. */
  sendVideo: (frame: Uint8Array) => boolean;
  /** One device JPEG and its declared size; the page paints it whenever it arrives. */
  onDeviceFrame: (jpeg: Uint8Array, width: number, height: number) => void;
  /** Whether the socket is up; toggles disable themselves while it is not. */
  connected: boolean;
  /** A file the page started streaming has reached its last frame. */
  onFileEnded?: () => void;
  /** How much of the file has played, or `null` once none is loaded; the page draws it as a progress bar. */
  onFileProgress?: (status: FileStatus | null) => void;
  /** Peak-normalised PCM envelope of the decoded file for compact task previews. */
  onFileEnvelope?: (values: number[]) => void;
  /** Tells the device to drop what it already holds — a pause, a seek, a stop. */
  flushSpeaker?: () => boolean;
  /** A codec error the caller can show next to the other media errors. */
  onError?: (message: string) => void;
  /** One saved-recording download chunk arriving on the control lane. */
  onRecordingChunk?: (chunk: RecordingChunk) => void;
  /** The local playback of a saved recording reached its end. */
  onLocalRecordingEnded?: () => void;
}

/** What the page needs to draw the file's progress bar and its transport buttons. */
/** Peak amplitude per bucket, normalised to the loudest bucket so quiet files still draw. */
export function waveformEnvelope(
  samples: Float32Array,
  buckets = 64,
): number[] {
  if (samples.length === 0 || buckets <= 0) {
    return [];
  }
  const peaks: number[] = [];
  for (let bucket = 0; bucket < buckets; bucket += 1) {
    const from = Math.floor((bucket * samples.length) / buckets);
    const to = Math.max(
      from + 1,
      Math.floor(((bucket + 1) * samples.length) / buckets),
    );
    let peak = 0;
    for (let index = from; index < Math.min(to, samples.length); index += 1) {
      const sample = samples[index];
      if (sample !== undefined) {
        peak = Math.max(peak, Math.abs(sample));
      }
    }
    peaks.push(peak);
  }
  const top = Math.max(...peaks);
  return top > 0
    ? peaks.map((value) => Number((value / top).toFixed(3)))
    : peaks;
}

/** Log-spaced magnitude bands (0..1) of what an analyser is currently hearing. */
export function analyserSpectrum(analyser: AnalyserNode, bands = 24): number[] {
  if (bands <= 0) {
    return [];
  }
  const bins = new Uint8Array(analyser.frequencyBinCount);
  analyser.getByteFrequencyData(bins);
  const rate = analyser.context.sampleRate;
  const minHz = 60;
  const maxHz = Math.min(7_600, rate / 2);
  const ratio = maxHz / minHz;
  const values: number[] = [];
  for (let band = 0; band < bands; band += 1) {
    const fromHz = minHz * ratio ** (band / bands);
    const toHz = minHz * ratio ** ((band + 1) / bands);
    const from = Math.max(1, Math.floor((fromHz * bins.length * 2) / rate));
    const to = Math.min(
      bins.length - 1,
      Math.max(from, Math.ceil((toHz * bins.length * 2) / rate)),
    );
    let peak = 0;
    for (let bin = from; bin <= to; bin += 1) {
      peak = Math.max(peak, bins[bin] ?? 0);
    }
    values.push(peak / 255);
  }
  return values;
}

/** RMS of the last `span` samples ending at `to`, mapped from −60..0 dBFS onto 0..1. */
export function pcmLevel(
  samples: Float32Array,
  to: number,
  span = AUDIO_RATE / 20,
): number {
  if (samples.length === 0 || span <= 0) {
    return 0;
  }
  const end = Math.max(0, Math.min(samples.length, Math.floor(to)));
  const start = Math.max(0, end - Math.floor(span));
  if (end <= start) {
    return 0;
  }
  let sum = 0;
  for (let index = start; index < end; index += 1) {
    const sample = samples[index] ?? 0;
    sum += sample * sample;
  }
  const rms = Math.sqrt(sum / (end - start));
  if (!(rms > 0)) {
    return 0;
  }
  return Math.max(0, Math.min(1, (20 * Math.log10(rms) + 60) / 60));
}

export interface FileAnalysis {
  /** Log-spaced frequency bands (0..1) at the playback cursor. */
  spectrum: number[];
  /** Signed PCM samples (..1) around the cursor for the oscilloscope and ribbons. */
  wave: number[];
  /** Real RMS level (0..1) at the cursor. */
  level: number;
}

/** In-place radix-2 FFT on pre-sized real/imaginary arrays. */
function fft(re: Float32Array, im: Float32Array): void {
  const size = re.length;
  for (let index = 1, bit = 0; index < size; index += 1) {
    let mask = size >> 1;
    for (; bit & mask; mask >>= 1) {
      bit ^= mask;
    }
    bit ^= mask;
    if (index < bit) {
      const real = re[index]!;
      re[index] = re[bit]!;
      re[bit] = real;
      const imaginary = im[index]!;
      im[index] = im[bit]!;
      im[bit] = imaginary;
    }
  }
  for (let length = 2; length <= size; length <<= 1) {
    const angle = (-2 * Math.PI) / length;
    const stepRe = Math.cos(angle);
    const stepIm = Math.sin(angle);
    for (let start = 0; start < size; start += length) {
      let rotateRe = 1;
      let rotateIm = 0;
      for (let offset = 0; offset < length / 2; offset += 1) {
        const leftRe = re[start + offset]!;
        const leftIm = im[start + offset]!;
        const rightRe = re[start + offset + length / 2]!;
        const rightIm = im[start + offset + length / 2]!;
        const turnedRe = rightRe * rotateRe - rightIm * rotateIm;
        const turnedIm = rightRe * rotateIm + rightIm * rotateRe;
        re[start + offset] = leftRe + turnedRe;
        im[start + offset] = leftIm + turnedIm;
        re[start + offset + length / 2] = leftRe - turnedRe;
        im[start + offset + length / 2] = leftIm - turnedIm;
        const nextRe = rotateRe * stepRe - rotateIm * stepIm;
        const nextIm = rotateRe * stepIm + rotateIm * stepRe;
        rotateRe = nextRe;
        rotateIm = nextIm;
      }
    }
  }
}

/** Splits the PCM window at `at` into log-spaced frequency bands mapped from −60..0 dBFS. */
export function spectrumBands(
  samples: Float32Array,
  at: number,
  bands = 32,
  fftSize = 512,
): number[] {
  if (samples.length === 0 || bands <= 0) {
    return [];
  }
  const size = Math.max(2, 1 << Math.floor(Math.log2(Math.max(2, fftSize))));
  const re = new Float32Array(size);
  const im = new Float32Array(size);
  const start = Math.floor(at - size / 2);
  const last = size - 1;
  for (let index = 0; index < size; index += 1) {
    const source = start + index;
    const sample =
      source >= 0 && source < samples.length ? samples[source]! : 0;
    const window =
      last > 0 ? 0.5 - 0.5 * Math.cos((2 * Math.PI * index) / last) : 1;
    re[index] = sample * window;
  }
  fft(re, im);
  const half = size / 2;
  const magnitude = (bin: number) =>
    (Math.hypot(re[bin] ?? 0, im[bin] ?? 0) * 4) / size;
  const minHz = 60;
  const maxHz = Math.min(7_600, AUDIO_RATE / 2 - 100);
  const ratio = maxHz / minHz;
  const values: number[] = [];
  for (let band = 0; band < bands; band += 1) {
    const fromHz = minHz * ratio ** (band / bands);
    const toHz = minHz * ratio ** ((band + 1) / bands);
    const from = Math.max(1, Math.floor((fromHz * size) / AUDIO_RATE));
    const to = Math.min(
      half,
      Math.max(from, Math.ceil((toHz * size) / AUDIO_RATE)),
    );
    let peak = 0;
    for (let bin = from; bin <= to; bin += 1) {
      peak = Math.max(peak, magnitude(bin));
    }
    const db = 20 * Math.log10(peak + 1e-9);
    values.push(Math.max(0, Math.min(1, (db + 60) / 60)));
  }
  return values;
}

/** Down-samples the real PCM window around `at` into signed points for an oscilloscope trace. */
export function waveformFrame(
  samples: Float32Array,
  at: number,
  points = 64,
  span = 512,
): number[] {
  if (samples.length === 0 || points <= 0) {
    return [];
  }
  const start = Math.floor(at - span / 2);
  const step = points > 1 ? (span - 1) / (points - 1) : 0;
  const values: number[] = [];
  for (let point = 0; point < points; point += 1) {
    const source = Math.round(start + point * step);
    const sample =
      source >= 0 && source < samples.length ? samples[source]! : 0;
    values.push(Math.max(-1, Math.min(1, sample)));
  }
  return values;
}

export interface FileStatus {
  /** Where playback is estimated to have reached, in packets. */
  sent: number;
  /** The whole file, as packets at its encoded frame duration. */
  total: number;
  frameMs: FrameMs;
  playing: boolean;
}

/** Lets encoder callbacks and the playback pump run between encoder input chunks. */
function nextTask(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

export class MediaSession {
  private context: AudioContext | null = null;
  private ring = new Ring(OUTPUT_RATE * 2);
  private output: ScriptProcessorNode | null = null;
  private playbackGain: GainNode | null = null;
  private analyser: AnalyserNode | null = null;
  private playbackLevel = 1;
  private playbackLast = 0;
  private primed = false;
  private wantedPlayback = false;
  private decoder: AudioDecoderLike | null = null;
  private decoderAt = 0;
  private localDecoder: AudioDecoderLike | null = null;
  private localSource: AudioBufferSourceNode | null = null;
  private localGain: GainNode | null = null;
  private localToken = 0;
  private frameMs: FrameMs = DEFAULT_AUDIO_CONFIG.frameMs;
  private liveBitrate = DEFAULT_AUDIO_CONFIG.liveBitrate;
  private fileBitrate = DEFAULT_AUDIO_CONFIG.fileBitrate;
  private fileBatch = DEFAULT_AUDIO_CONFIG.fileBatch;
  private micState: ChunkState = { previous: 0, phase: 0 };
  private micPending = new Float32Array(0);
  private micAt = 0;
  private micEncoder: AudioEncoderLike | null = null;
  private micStream: MediaStream | null = null;
  private micNode: ScriptProcessorNode | null = null;
  private cameraSettings: VideoSettings = { ...DEFAULT_REMOTE_SETTINGS };
  private cameraStream: MediaStream | null = null;
  private cameraVideo: HTMLVideoElement | null = null;
  private cameraCanvas: OffscreenCanvas | HTMLCanvasElement | null = null;
  private cameraCancel: (() => void) | null = null;
  private cameraLastAt = 0;
  private cameraEncoding = false;
  private fileTimer: number | undefined;
  private fileToken = 0;
  private filePackets: Uint8Array[] | null = null;
  private fileSamples: Float32Array | null = null;
  private fileBase = 0;
  private fileAt = 0;
  private fileOrigin = 0;
  private fileStartedAt: number | null = null;
  private fileFrameMs: FrameMs = DEFAULT_AUDIO_CONFIG.frameMs;
  private fileEncodeBitrate = DEFAULT_AUDIO_CONFIG.fileBitrate;
  private fileTotal = 0;
  private fileEncoding = false;
  private fileAwaiting = false;
  private fileHeld = 0;
  private fileEncoder: AudioEncoderLike | null = null;
  private cancelFileStart: (() => void) | null = null;
  private reportedFile: FileStatus | null = null;

  /** Replaced every render so the session always calls the current closures. */
  handlers: MediaHandlers;

  constructor(handlers: MediaHandlers) {
    this.handlers = handlers;
  }

  /** Selects the geometry, quality and colour plane of the next browser frames. */
  setCameraSettings(settings: VideoSettings) {
    this.cameraSettings = { ...settings };
  }

  private fail(error: unknown) {
    const message = error instanceof Error ? error.message : String(error);
    this.handlers.onError?.(message);
  }

  private frameSamples(): number {
    return (AUDIO_RATE * this.frameMs) / 1_000;
  }

  /** Live changes reconfigure the microphone; file encoding uses the values at load time. */
  setAudioConfig(config: AudioConfig) {
    const frameChanged = config.frameMs !== this.frameMs;
    const liveChanged = config.liveBitrate !== this.liveBitrate;
    this.frameMs = config.frameMs;
    this.liveBitrate = config.liveBitrate;
    this.fileBitrate = config.fileBitrate;
    this.fileBatch = Math.max(
      1,
      Math.min(FILE_BATCH_PACKETS, Math.round(config.fileBatch)),
    );
    if ((frameChanged || liveChanged) && this.micEncoder) {
      try {
        // Chromium keeps the previous frameDuration until reset() before configure().
        if (frameChanged) {
          this.micEncoder.reset?.();
        }
        this.micEncoder.configure(
          audioEncoderConfig(this.liveBitrate, this.frameMs),
        );
      } catch (error) {
        this.fail(error);
      }
    }
  }

  private async context_(): Promise<AudioContext> {
    if (!this.context) {
      this.context = new AudioContext({ sampleRate: OUTPUT_RATE });
    }
    if (this.context.state === 'suspended') {
      await this.context.resume();
    }
    return this.context;
  }

  startPlayback() {
    if (this.output || this.wantedPlayback) {
      return;
    }
    const codecs = webCodecs();
    const decoder = new codecs.AudioDecoder({
      output: (data) => this.onDecoded(data),
      error: (error) => this.fail(error),
    });
    try {
      decoder.configure(AUDIO_DECODER_CONFIG);
    } catch (error) {
      decoder.close();
      throw error;
    }
    this.decoder = decoder;
    this.decoderAt = 0;
    this.primed = false;
    this.wantedPlayback = true;
    void this.context_().then((context) => {
      if (!this.wantedPlayback || this.output) {
        return;
      }
      // One silent source keeps the processor scheduled; its own output stays that silence.
      const silent = context.createConstantSource();
      const mute = context.createGain();
      mute.gain.value = 0;
      const output = context.createScriptProcessor(2_048, 1, 1);
      const gain = context.createGain();
      gain.gain.value = this.playbackLevel;
      output.onaudioprocess = (event) => {
        const out = event.outputBuffer.getChannelData(0);
        this.pull(out);
      };
      const analyser = context.createAnalyser();
      analyser.fftSize = 512;
      analyser.smoothingTimeConstant = 0.55;
      silent.connect(mute).connect(output);
      output.connect(gain).connect(analyser).connect(context.destination);
      silent.start();
      this.output = output;
      this.playbackGain = gain;
      this.analyser = analyser;
    });
  }

  /** Live speaker spectrum while listening; empty once playback stops. */
  readSpectrum(bands = 24): number[] {
    return this.analyser ? analyserSpectrum(this.analyser, bands) : [];
  }

  /** The browser's own listening level; the device's speaker has a separate control. */
  setPlaybackVolume(percent: number) {
    const level = Math.max(0, Math.min(100, percent)) / 100;
    this.playbackLevel = level * level;
    if (this.playbackGain) {
      this.playbackGain.gain.value = this.playbackLevel;
    }
    if (this.localGain) {
      this.localGain.gain.value = this.playbackLevel;
    }
  }

  /** Stops playing the device microphone; the context and the lane's controller stay. */
  stopPlayback() {
    this.wantedPlayback = false;
    this.output?.disconnect();
    this.output = null;
    this.playbackGain = null;
    this.analyser = null;
    try {
      this.decoder?.close();
    } catch {
      // already closed by a decoder error
    }
    this.decoder = null;
    this.decoderAt = 0;
    this.ring = new Ring(OUTPUT_RATE * 2);
    this.playbackLast = 0;
    this.primed = false;
  }

  /** Stops a saved recording playing in this browser; device playback is untouched. */
  stopLocalRecording() {
    this.localToken += 1;
    if (this.localSource) {
      this.localSource.onended = null;
      try {
        this.localSource.stop();
      } catch {
        // already ended or never started
      }
      this.localSource.disconnect();
      this.localSource = null;
    }
    this.localGain?.disconnect();
    this.localGain = null;
    try {
      this.localDecoder?.close();
    } catch {
      // already closed by a decoder error
    }
    this.localDecoder = null;
  }

  /** Decodes one downloaded flash payload and starts playback in this browser. */
  async playLocalRecording(bytes: Uint8Array): Promise<void> {
    this.stopLocalRecording();
    const token = this.localToken;
    const packets = parseRecordingPackets(bytes);
    const codecs = webCodecs();
    const outputs: Float32Array[] = [];
    let sampleCount = 0;
    let failure: unknown = null;
    const decoder = new codecs.AudioDecoder({
      output: (data) => {
        try {
          if (token !== this.localToken) {
            return;
          }
          const samples = new Float32Array(data.numberOfFrames);
          data.copyTo(samples, { planeIndex: 0, format: 'f32-planar' });
          outputs.push(samples);
          sampleCount += samples.length;
        } catch (error) {
          failure = error;
        } finally {
          data.close();
        }
      },
      error: (error) => {
        failure = error;
      },
    });
    this.localDecoder = decoder;
    try {
      decoder.configure(AUDIO_DECODER_CONFIG);
      let timestamp = 0;
      for (const packet of packets) {
        if (token !== this.localToken) {
          return;
        }
        const chunk = new codecs.EncodedAudioChunk({
          type: 'key',
          timestamp,
          duration: OPUS_FRAME_MS * 1_000,
          data: packet,
        });
        timestamp += OPUS_FRAME_MS * 1_000;
        decoder.decode(chunk);
      }
      if (decoder.flush) {
        await decoder.flush();
      }
      if (token !== this.localToken) {
        return;
      }
      if (failure) {
        throw failure;
      }
      if (sampleCount === 0) {
        throw new Error('the recording decoded to no audio');
      }
      const samples = new Float32Array(sampleCount);
      let at = 0;
      for (const part of outputs) {
        samples.set(part, at);
        at += part.length;
      }
      const context = await this.context_();
      if (token !== this.localToken) {
        return;
      }
      const buffer = context.createBuffer(1, samples.length, OUTPUT_RATE);
      buffer.copyToChannel(samples, 0);
      const source = context.createBufferSource();
      source.buffer = buffer;
      const gain = context.createGain();
      gain.gain.value = this.playbackLevel;
      source.connect(gain).connect(context.destination);
      source.onended = () => {
        if (this.localSource !== source) {
          return;
        }
        this.localSource = null;
        if (this.localGain === gain) {
          this.localGain = null;
        }
        source.disconnect();
        gain.disconnect();
        this.handlers.onLocalRecordingEnded?.();
      };
      this.localSource = source;
      this.localGain = gain;
      source.start();
    } catch (error) {
      if (token === this.localToken) {
        throw error;
      }
    } finally {
      if (this.localDecoder === decoder) {
        this.localDecoder = null;
      }
      try {
        decoder.close();
      } catch {
        // already closed after a decoder error
      }
    }
  }

  /** Plays the decoder's 48 kHz PCM directly; a gap holds the last sample instead of clicking. */
  private pull(out: Float32Array) {
    if (!playoutReady(this.ring.filled, this.primed)) {
      this.primed = false;
      out.fill(this.playbackLast);
      return;
    }
    this.primed = true;
    for (let index = 0; index < out.length; index += 1) {
      const sample = this.ring.shift();
      if (sample !== null) {
        this.playbackLast = sample;
      }
      out[index] = this.playbackLast;
    }
  }

  private onDecoded(data: AudioDataLike) {
    try {
      const samples = new Float32Array(data.numberOfFrames);
      data.copyTo(samples, { planeIndex: 0, format: 'f32-planar' });
      this.ring.push(samples);
    } catch (error) {
      this.fail(error);
    } finally {
      data.close();
    }
  }

  handleBinary(bytes: Uint8Array) {
    if (bytes.length === 0) {
      return;
    }
    switch (bytes[0]) {
      case LANE_AUDIO_OUT: {
        if (bytes.length <= 1 || !this.decoder) {
          return;
        }
        try {
          const codecs = webCodecs();
          const chunk = new codecs.EncodedAudioChunk({
            type: 'key',
            timestamp: this.decoderAt,
            duration: OPUS_FRAME_MS * 1_000,
            data: bytes.subarray(1),
          });
          this.decoderAt += OPUS_FRAME_MS * 1_000;
          this.decoder.decode(chunk);
        } catch (error) {
          this.fail(error);
        }
        break;
      }
      case LANE_VIDEO_OUT: {
        if (bytes.length > 5) {
          const width = (bytes[1] << 8) | bytes[2];
          const height = (bytes[3] << 8) | bytes[4];
          this.handlers.onDeviceFrame(bytes.subarray(5), width, height);
        }
        break;
      }
      case LANE_RECORDING: {
        const chunk = parseRecordingChunk(bytes);
        if (chunk) {
          this.handlers.onRecordingChunk?.(chunk);
        }
        break;
      }
      default:
        break;
    }
  }

  async startMicrophone() {
    if (this.micStream) {
      return;
    }
    const codecs = webCodecs();
    const encoderConfig = audioEncoderConfig(this.liveBitrate, this.frameMs);
    await ensureEncoderSupported(codecs.AudioEncoder, encoderConfig);
    const stream = await navigator.mediaDevices.getUserMedia({
      // AGC pumped quiet rooms up and clipped loud speech into a crack; the wire keeps the
      // microphone's own level and a fixed headroom instead.
      audio: {
        echoCancellation: true,
        noiseSuppression: true,
        autoGainControl: false,
      },
    });
    const context = await this.context_();
    const source = context.createMediaStreamSource(stream);
    // The wire is 16 kHz, so everything above its 8 kHz Nyquist has to leave before the
    // fractional decimation, or it folds back as hiss.
    const antiAlias = context.createBiquadFilter();
    antiAlias.type = 'lowpass';
    antiAlias.frequency.value = 7_000;
    antiAlias.Q.value = 0.707;
    const encoder = new codecs.AudioEncoder({
      output: (chunk) => {
        if (this.micEncoder !== encoder) {
          return;
        }
        const packet = new Uint8Array(chunk.byteLength);
        chunk.copyTo(packet);
        const frame = new Uint8Array(packet.length + 1);
        frame[0] = LANE_AUDIO_IN;
        frame.set(packet, 1);
        this.handlers.sendBinary(frame);
      },
      error: (error) => this.fail(error),
    });
    try {
      encoder.configure(encoderConfig);
    } catch (error) {
      try {
        encoder.close();
      } catch {
        // configure failed before the encoder opened
      }
      throw error;
    }
    this.micEncoder = encoder;
    this.micPending = new Float32Array(0);
    this.micAt = 0;
    this.micState = { previous: 0, phase: 0 };
    const node = context.createScriptProcessor(2_048, 1, 1);
    node.onaudioprocess = (event) => {
      if (this.micEncoder !== encoder) {
        return;
      }
      const input = event.inputBuffer.getChannelData(0);
      const frame = downsampleChunk(input, context.sampleRate, this.micState);
      if (frame.length === 0) {
        return;
      }
      const combined = new Float32Array(this.micPending.length + frame.length);
      combined.set(this.micPending);
      combined.set(frame, this.micPending.length);
      let offset = 0;
      const frameSamples = this.frameSamples();
      while (combined.length - offset >= frameSamples) {
        const block = combined.slice(offset, offset + frameSamples);
        const audio = new codecs.AudioData({
          format: 'f32-planar',
          sampleRate: AUDIO_RATE,
          numberOfFrames: frameSamples,
          numberOfChannels: 1,
          timestamp: this.micAt,
          data: block,
        });
        this.micAt += (frameSamples * 1_000_000) / AUDIO_RATE;
        try {
          encoder.encode(audio);
        } catch (error) {
          this.fail(error);
        } finally {
          audio.close();
        }
        offset += frameSamples;
      }
      this.micPending = combined.slice(offset);
    };
    // The processor only runs while it is part of the graph; its output is unused.
    source.connect(antiAlias).connect(node).connect(context.destination);
    this.micStream = stream;
    this.micNode = node;
  }

  stopMicrophone() {
    this.micNode?.disconnect();
    this.micNode = null;
    this.micStream?.getTracks().forEach((track) => track.stop());
    this.micStream = null;
    try {
      this.micEncoder?.close();
    } catch {
      // already closed by an encoder error
    }
    this.micEncoder = null;
    this.micPending = new Float32Array(0);
    this.micAt = 0;
    this.micState = { previous: 0, phase: 0 };
  }

  /** Decodes a file to mono floats at the wire rate, whatever the file carried. */
  private async decodeMono(file: File): Promise<Float32Array> {
    const data = await file.arrayBuffer();
    const context = await this.context_();
    const decoded = await context.decodeAudioData(data);
    const frames = Math.max(1, Math.ceil(decoded.duration * AUDIO_RATE));
    const offline = new OfflineAudioContext(1, frames, AUDIO_RATE);
    const source = offline.createBufferSource();
    source.buffer = decoded;
    source.connect(offline.destination);
    source.start();
    const rendered = await offline.startRendering();
    return rendered.getChannelData(0);
  }

  /** Peak-normalised PCM envelope so the page can draw a waveform before playback starts. */
  async fileWaveform(file: File): Promise<number[]> {
    return waveformEnvelope(await this.decodeMono(file));
  }

  async playFile(file: File): Promise<void> {
    this.stopFile();
    const token = ++this.fileToken;
    // Snapshot the encoding settings before the awaits; changes while decoding wait for a replay.
    const frameMs = this.frameMs;
    const fileBitrate = this.fileBitrate;
    let samples: Float32Array;
    try {
      samples = await this.decodeMono(file);
    } catch (error) {
      if (token !== this.fileToken) {
        return;
      }
      throw error;
    }
    if (token !== this.fileToken) {
      return;
    }
    const config = audioEncoderConfig(fileBitrate, frameMs);
    const codecs = webCodecs();
    await ensureEncoderSupported(codecs.AudioEncoder, config);
    if (token !== this.fileToken) {
      return;
    }
    const frameSamples = (AUDIO_RATE * frameMs) / 1_000;
    const frames = Math.max(1, Math.ceil(samples.length / frameSamples));
    const packets: Uint8Array[] = [];
    this.filePackets = packets;
    this.fileSamples = samples;
    this.fileFrameMs = frameMs;
    this.fileEncodeBitrate = fileBitrate;
    this.fileTotal = frames;
    this.fileEncoding = true;
    this.fileBase = 0;
    this.fileAt = 0;
    this.fileOrigin = 0;
    this.fileStartedAt = null;
    this.fileAwaiting = false;
    this.fileHeld = 0;
    this.handlers.onFileEnvelope?.(waveformEnvelope(samples));

    let started = false;
    let failed = false;
    let resolveStart!: () => void;
    let rejectStart!: (error: unknown) => void;
    const ready = new Promise<void>((resolve, reject) => {
      resolveStart = resolve;
      rejectStart = reject;
    });
    const cancelStart = () => {
      if (started) {
        return;
      }
      started = true;
      if (this.cancelFileStart === cancelStart) {
        this.cancelFileStart = null;
      }
      resolveStart();
    };
    this.cancelFileStart = cancelStart;
    const startPlayback = () => {
      if (started || token !== this.fileToken) {
        return;
      }
      started = true;
      if (this.cancelFileStart === cancelStart) {
        this.cancelFileStart = null;
      }
      this.beginFilePlayback(0);
      resolveStart();
    };
    const failEncoding = (error: unknown) => {
      if (failed || token !== this.fileToken) {
        return;
      }
      failed = true;
      if (!started) {
        started = true;
        if (this.cancelFileStart === cancelStart) {
          this.cancelFileStart = null;
        }
        this.fileEncoding = false;
        this.filePackets = null;
        this.fileSamples = null;
        this.fileBase = 0;
        this.fileTotal = 0;
        this.fileAt = 0;
        this.fileOrigin = 0;
        this.fileStartedAt = null;
        this.fileAwaiting = false;
        this.fileHeld = 0;
        this.reportFile();
        rejectStart(error);
        return;
      }
      this.stopFile();
      this.fail(error);
    };

    this.spawnFileEncoder({
      token,
      packets,
      fromFrame: 0,
      onPacket: () => {
        if (token !== this.fileToken || failed) {
          return;
        }
        if (!started && this.fileTargetReady(0)) {
          startPlayback();
        }
        this.maybeActivateFile();
      },
      onFlush: () => {
        if (token !== this.fileToken || failed) {
          return;
        }
        this.fileEncoding = false;
        if (!started) {
          startPlayback();
        } else {
          this.maybeActivateFile();
          if (this.fileTimer !== undefined && !this.fileAwaiting) {
            this.sendFile(this.filePlayed() + this.fileWindow());
          }
          this.reportFile();
        }
      },
      onError: failEncoding,
    });

    await ready;
  }

  private fileWindow(): number {
    return Math.max(
      prefillPackets(this.fileFrameMs),
      this.fileBatch,
    );
  }

  private fileEncodedEnd(): number {
    return this.fileBase + (this.filePackets?.length ?? 0);
  }

  /** True when at least one encoded packet exists at the requested packet index. */
  private fileHasPacketAt(target: number): boolean {
    return (
      this.filePackets !== null &&
      target >= this.fileBase &&
      target < this.fileEncodedEnd()
    );
  }

  /**
   * True when a fresh start at `target` has its prefill window, or every packet to EOF, already
   * encoded. Positions past the encoded segment wait rather than pretending the target was sent.
   */
  private fileTargetReady(target: number): boolean {
    if (!this.filePackets) {
      return false;
    }
    const remaining = Math.max(0, this.fileTotal - target);
    if (remaining === 0) {
      return true;
    }
    // A restarted segment only holds packets from `fileBase` onward; counting back to it would
    // mistake the missing range for encoded audio and send nothing after the flush.
    if (target < this.fileBase) {
      return false;
    }
    const needed = Math.min(prefillPackets(this.fileFrameMs), remaining);
    const available = Math.max(0, this.fileEncodedEnd() - target);
    return available >= needed;
  }

  /** Encodes packets from `fromFrame` to EOF into `packets`, discarding output after token loss. */
  private spawnFileEncoder(options: {
    token: number;
    packets: Uint8Array[];
    fromFrame: number;
    onPacket: () => void;
    onFlush: () => void;
    onError: (error: unknown) => void;
  }): void {
    const samples = this.fileSamples;
    if (!samples) {
      return;
    }
    const { token, packets, fromFrame, onPacket, onFlush, onError } =
      options;
    const frameMs = this.fileFrameMs;
    const config = audioEncoderConfig(this.fileEncodeBitrate, frameMs);
    const codecs = webCodecs();
    const frameSamples = (AUDIO_RATE * frameMs) / 1_000;
    const totalFrames = this.fileTotal;
    let failed = false;
    const fail = (error: unknown) => {
      if (failed || token !== this.fileToken) {
        return;
      }
      failed = true;
      onError(error);
    };
    const encoder = new codecs.AudioEncoder({
      output: (chunk) => {
        if (token !== this.fileToken || this.filePackets !== packets) {
          return;
        }
        const packet = new Uint8Array(chunk.byteLength);
        chunk.copyTo(packet);
        packets.push(packet);
        onPacket();
      },
      error: fail,
    });
    this.fileEncoder = encoder;

    void (async () => {
      try {
        encoder.configure(config);
        if (failed) {
          return;
        }
        const chunkFrames = Math.max(1, prefillPackets(frameMs));
        for (let from = fromFrame; from < totalFrames; from += chunkFrames) {
          if (token !== this.fileToken || failed) {
            return;
          }
          const to = Math.min(totalFrames, from + chunkFrames);
          for (let frame = from; frame < to; frame += 1) {
            const block = new Float32Array(frameSamples);
            const at = frame * frameSamples;
            const take = Math.min(frameSamples, samples.length - at);
            if (take > 0) {
              block.set(samples.subarray(at, at + take));
            }
            const audio = new codecs.AudioData({
              format: 'f32-planar',
              sampleRate: AUDIO_RATE,
              numberOfFrames: frameSamples,
              numberOfChannels: 1,
              timestamp: frame * frameMs * 1_000,
              data: block,
            });
            try {
              encoder.encode(audio);
            } finally {
              audio.close();
            }
          }
          if (failed) {
            return;
          }
          if (to < totalFrames) {
            await nextTask();
            if (token !== this.fileToken || failed) {
              return;
            }
          }
        }
        await encoder.flush();
        if (token !== this.fileToken || failed) {
          return;
        }
        onFlush();
      } catch (error) {
        fail(error);
      } finally {
        if (this.fileEncoder === encoder) {
          this.fileEncoder = null;
        }
        try {
          encoder.close();
        } catch {
          // already closed after an encoder error or cancellation
        }
      }
    })();
  }

  /** Cancels the current encoder segment and starts a fresh one at `target`. */
  private startFileSegmentAt(target: number): boolean {
    if (!this.fileSamples || this.fileTotal <= 0) {
      return false;
    }
    const token = ++this.fileToken;
    const old = this.fileEncoder;
    this.fileEncoder = null;
    if (old) {
      try {
        old.close();
      } catch {
        // already closed after an encoder error
      }
    }
    const packets: Uint8Array[] = [];
    this.filePackets = packets;
    this.fileBase = target;
    this.fileEncoding = true;
    this.spawnFileEncoder({
      token,
      packets,
      fromFrame: target,
      onPacket: () => {
        if (token !== this.fileToken) {
          return;
        }
        this.maybeActivateFile();
      },
      onFlush: () => {
        if (token !== this.fileToken) {
          return;
        }
        this.fileEncoding = false;
        this.maybeActivateFile();
        if (this.fileTimer !== undefined && !this.fileAwaiting) {
          this.sendFile(this.filePlayed() + this.fileWindow());
        }
        this.reportFile();
      },
      onError: (error) => {
        if (token !== this.fileToken) {
          return;
        }
        this.stopFile();
        this.fail(error);
      },
    });
    return true;
  }

  /** Starts sending a ready position, resetting the playback clock and pump cadence. */
  private beginFilePlayback(origin: number): void {
    if (this.fileTimer !== undefined) {
      window.clearInterval(this.fileTimer);
      this.fileTimer = undefined;
    }
    this.fileOrigin = origin;
    this.fileAt = origin;
    this.fileStartedAt = Date.now();
    this.fileAwaiting = false;
    this.fileTimer = window.setInterval(() => this.pumpFile(), FILE_PUMP_MS);
    this.sendFile(origin + this.fileWindow());
    this.reportFile();
  }

  /** Activates a pending seek/resume once its target prefill or EOF is encoded. */
  private maybeActivateFile(): void {
    if (!this.fileAwaiting || this.fileTimer === undefined) {
      return;
    }
    const target = this.fileOrigin;
    if (!this.fileTargetReady(target)) {
      return;
    }
    if (this.fileTimer !== undefined) {
      window.clearInterval(this.fileTimer);
      this.fileTimer = undefined;
    }
    this.fileAt = target;
    this.fileStartedAt = Date.now();
    this.fileAwaiting = false;
    this.fileTimer = window.setInterval(() => this.pumpFile(), FILE_PUMP_MS);
    this.sendFile(target + this.fileWindow());
    this.reportFile();
  }

  /** Hands an encoded packet list to the transport; [`playFile`] is the progressive half. */
  loadFile(packets: Uint8Array[], frameMs: FrameMs = this.frameMs) {
    this.stopFile();
    this.filePackets = packets;
    this.fileFrameMs = frameMs;
    this.fileTotal = packets.length;
    this.fileBase = 0;
    this.fileAt = 0;
    this.fileOrigin = 0;
    this.fileStartedAt = null;
    this.fileAwaiting = false;
    this.fileHeld = 0;
    this.fileEncoding = false;
    if (this.fileTotal === 0) {
      this.finishFile();
      return;
    }
    this.beginFilePlayback(0);
  }

  /** The progress bar's numbers, or `null` before a file is loaded. */
  get fileStatus(): FileStatus | null {
    const packets = this.filePackets;
    if (!packets) {
      return null;
    }
    return {
      sent: this.fileAwaiting
        ? this.fileHeld
        : this.fileStartedAt === null
          ? this.fileAt
          : this.filePlayed(),
      total: this.fileTotal,
      frameMs: this.fileFrameMs,
      playing: this.fileTimer !== undefined,
    };
  }

  /** Real RMS level (0..1) of the decoded samples under the playhead; 0 unless playing. */
  get fileLevel(): number {
    if (this.fileTimer === undefined || !this.fileSamples) {
      return 0;
    }
    const perFrame = (AUDIO_RATE * this.fileFrameMs) / 1_000;
    return pcmLevel(this.fileSamples, this.filePlayed() * perFrame);
  }

  /** Real-time spectrum and PCM window under the playhead for live waveform styles. */
  fileAnalysis(): FileAnalysis | null {
    const samples = this.fileSamples;
    if (!samples || !this.filePackets) {
      return null;
    }
    const perFrame = (AUDIO_RATE * this.fileFrameMs) / 1_000;
    const at = this.filePlayed() * perFrame;
    return {
      spectrum: spectrumBands(samples, at),
      wave: waveformFrame(samples, at),
      level: pcmLevel(samples, at),
    };
  }

  private filePlayed(now = Date.now()): number {
    if (this.fileStartedAt === null || !this.filePackets) {
      return this.fileAt;
    }
    const heard = Math.floor(
      Math.max(0, now - this.fileStartedAt) / this.fileFrameMs,
    );
    // Progress can never pass the packet frontier: while the encoder is behind, the device
    // has nothing beyond it to play, and a bar that keeps moving would hide the stall.
    return Math.min(this.fileTotal, this.fileAt, this.fileOrigin + heard);
  }

  private flushDevice(): boolean {
    return this.handlers.flushSpeaker ? this.handlers.flushSpeaker() : true;
  }

  private sendFile(upTo: number): boolean {
    const packets = this.filePackets;
    if (!packets) {
      return false;
    }
    const target = Math.min(
      this.fileEncodedEnd(),
      this.fileTotal,
      upTo,
    );
    while (this.fileAt < target) {
      const local = this.fileAt - this.fileBase;
      if (local < 0) {
        return false;
      }
      const wanted = Math.min(this.fileBatch, target - this.fileAt);
      const frame = packFileBatch(packets, local, wanted, this.fileBatch);
      const count = frame[1];
      if (count === 0 || !this.handlers.sendBinary(frame)) {
        return false;
      }
      this.fileAt += count;
    }
    return true;
  }

  private reportFile() {
    const status = this.fileStatus;
    const previous = this.reportedFile;
    if (
      status === null
        ? previous === null
        : previous !== null &&
          status.sent === previous.sent &&
          status.total === previous.total &&
          status.frameMs === previous.frameMs &&
          status.playing === previous.playing
    ) {
      return;
    }
    this.reportedFile = status;
    this.handlers.onFileProgress?.(status);
  }

  /** Holds the file where it is; the device drops its own backlog so nothing plays on. */
  pauseFile() {
    if (this.fileTimer === undefined) {
      return;
    }
    const awaiting = this.fileAwaiting;
    const position = awaiting ? this.fileOrigin : this.filePlayed();
    window.clearInterval(this.fileTimer);
    this.fileTimer = undefined;
    this.fileStartedAt = null;
    if (awaiting) {
      this.fileOrigin = position;
      this.fileAwaiting = true;
    } else {
      this.fileAt = position;
      this.fileOrigin = position;
      this.fileAwaiting = false;
    }
    // A failed flush means the socket is gone; the transport still pauses locally.
    this.flushDevice();
    this.reportFile();
  }

  resumeFile() {
    if (!this.filePackets || this.fileTimer !== undefined) {
      return;
    }
    if (!this.fileAwaiting && this.fileAt >= this.fileTotal) {
      this.fileAt = 0;
      this.fileOrigin = 0;
      this.fileStartedAt = null;
    }
    if (!this.flushDevice()) {
      this.reportFile();
      return;
    }
    if (this.fileAwaiting) {
      this.fileStartedAt = null;
      this.fileTimer = window.setInterval(
        () => this.pumpFile(),
        FILE_PUMP_MS,
      );
      this.maybeActivateFile();
      if (this.fileAwaiting) {
        this.reportFile();
      }
      return;
    }
    const target = this.fileAt;
    this.fileOrigin = target;
    this.fileStartedAt = null;
    this.fileAwaiting = false;
    if (target >= this.fileTotal) {
      this.finishFile();
      return;
    }
    if (this.fileTargetReady(target)) {
      this.beginFilePlayback(target);
      return;
    }
    if (!this.coverFileTarget(target)) {
      this.reportFile();
      return;
    }
    this.fileHeld = target;
    this.fileAwaiting = true;
    this.fileTimer = window.setInterval(() => this.pumpFile(), FILE_PUMP_MS);
    this.maybeActivateFile();
    if (this.fileAwaiting) {
      this.reportFile();
    }
  }

  /** Restarts the encoder at `target` when the current segment cannot supply it. */
  private coverFileTarget(target: number): boolean {
    if (target >= this.fileTotal || this.fileHasPacketAt(target)) {
      return true;
    }
    return this.startFileSegmentAt(target);
  }

  /** Moves the file to `ratio` of its length; a paused file stays paused there. */
  seekFile(ratio: number) {
    if (!this.filePackets) {
      return;
    }
    const wasPlaying = this.fileTimer !== undefined;
    const held = this.fileAwaiting
      ? this.fileHeld
      : wasPlaying
        ? this.filePlayed()
        : this.fileAt;
    if (wasPlaying) {
      window.clearInterval(this.fileTimer);
      this.fileTimer = undefined;
    }
    const target = Math.min(
      this.fileTotal,
      Math.max(
        0,
        Math.round(
          Math.max(0, Math.min(1, ratio)) * this.fileTotal,
        ),
      ),
    );
    const flushed = this.flushDevice();
    this.fileStartedAt = null;
    this.fileOrigin = target;
    this.fileAwaiting = false;
    if (this.fileTargetReady(target)) {
      this.fileAt = target;
      if (wasPlaying && flushed) {
        if (target >= this.fileTotal) {
          this.finishFile();
          return;
        }
        this.beginFilePlayback(target);
        return;
      }
      this.reportFile();
      return;
    }
    if (!this.coverFileTarget(target)) {
      this.reportFile();
      return;
    }
    this.fileHeld = held;
    this.fileAwaiting = true;
    if (wasPlaying && flushed) {
      this.fileTimer = window.setInterval(
        () => this.pumpFile(),
        FILE_PUMP_MS,
      );
      this.maybeActivateFile();
    }
    this.reportFile();
  }

  private pumpFile() {
    if (!this.filePackets || this.fileTimer === undefined) {
      return;
    }
    if (this.fileAwaiting) {
      this.maybeActivateFile();
      if (this.fileAwaiting) {
        this.reportFile();
        return;
      }
    }
    if (this.fileStartedAt === null) {
      return;
    }
    const now = Date.now();
    const elapsed = Math.max(0, now - this.fileStartedAt);
    const wall = this.fileOrigin + Math.floor(elapsed / this.fileFrameMs);
    if (wall >= this.fileTotal && this.fileAt >= this.fileTotal) {
      if (this.fileEncoding) {
        this.reportFile();
        return;
      }
      this.finishFile();
      return;
    }
    if (wall > this.fileAt) {
      // The device has consumed everything sent. Hold the clock at the sent frontier and let
      // encoding catch up there; jumping to `wall` would skip packets that do not exist yet.
      this.fileOrigin = this.fileAt;
      this.fileStartedAt = now;
    }
    const played = this.filePlayed(now);
    // Within the window of playback, sending to played + window is a bounded catch-up.
    this.sendFile(played + this.fileWindow());
    this.reportFile();
  }

  private finishFile() {
    window.clearInterval(this.fileTimer);
    this.fileTimer = undefined;
    this.fileEncoding = false;
    this.fileAt = 0;
    this.fileOrigin = 0;
    this.fileStartedAt = null;
    this.fileAwaiting = false;
    this.fileHeld = 0;
    this.reportFile();
    this.handlers.onFileEnded?.();
  }

  /** Stops and rewinds; a finished file stays loaded so the page can play it again. */
  stopFile() {
    this.fileToken += 1;
    this.cancelFileStart?.();
    this.cancelFileStart = null;
    window.clearInterval(this.fileTimer);
    this.fileTimer = undefined;
    const encoding = this.fileEncoding;
    this.fileEncoding = false;
    const encoder = this.fileEncoder;
    this.fileEncoder = null;
    if (encoder) {
      try {
        encoder.close();
      } catch {
        // already closed after an encoder error
      }
    }
    this.fileAt = 0;
    this.fileOrigin = 0;
    this.fileStartedAt = null;
    this.fileAwaiting = false;
    this.fileHeld = 0;
    if (this.filePackets) {
      this.flushDevice();
    }
    if (encoding) {
      this.filePackets = null;
      this.fileSamples = null;
      this.fileBase = 0;
      this.fileTotal = 0;
    }
    this.reportFile();
  }

  get playingFile(): boolean {
    return this.fileTimer !== undefined;
  }

  async startCamera(): Promise<MediaStream> {
    let stream = this.cameraStream;
    if (!stream) {
      stream = await navigator.mediaDevices.getUserMedia({
        video: {
          width: { ideal: 640 },
          height: { ideal: 480 },
          facingMode: 'user',
        },
      });
      this.cameraStream = stream;
    }
    if (!this.cameraVideo) {
      const video = document.createElement('video');
      video.playsInline = true;
      video.muted = true;
      video.srcObject = stream;
      await video.play();
      this.cameraVideo = video;
      const { width, height } = videoGeometry(this.cameraSettings.resolution);
      this.cameraCanvas =
        typeof OffscreenCanvas !== 'undefined'
          ? new OffscreenCanvas(width, height)
          : Object.assign(document.createElement('canvas'), { width, height });
    }
    return stream;
  }

  startCameraFrames() {
    this.stopCameraFrames();
    const video = this.cameraVideo;
    if (!video) {
      return;
    }
    this.cameraLastAt = performance.now();
    void this.pumpCamera();
    if (typeof video.requestVideoFrameCallback === 'function') {
      let handle = 0;
      const tick = (now: number) => {
        if (now - this.cameraLastAt >= UPLINK_PROBE_MS) {
          this.cameraLastAt = now;
          void this.pumpCamera();
        }
        handle = video.requestVideoFrameCallback(tick);
      };
      handle = video.requestVideoFrameCallback(tick);
      this.cameraCancel = () => video.cancelVideoFrameCallback(handle);
    } else {
      const timer = window.setInterval(
        () => void this.pumpCamera(),
        UPLINK_PROBE_MS,
      );
      this.cameraCancel = () => window.clearInterval(timer);
    }
  }

  stopCameraFrames() {
    this.cameraCancel?.();
    this.cameraCancel = null;
  }

  private async pumpCamera() {
    if (this.cameraEncoding) {
      return;
    }
    const video = this.cameraVideo;
    const canvas = this.cameraCanvas;
    if (!video || !canvas) {
      return;
    }
    const settings = this.cameraSettings;
    const { width, height } = videoGeometry(settings.resolution);
    if (canvas.width !== width) {
      canvas.width = width;
    }
    if (canvas.height !== height) {
      canvas.height = height;
    }
    const context = canvas.getContext('2d') as
      | OffscreenCanvasRenderingContext2D
      | CanvasRenderingContext2D
      | null;
    if (!context) {
      return;
    }
    this.cameraEncoding = true;
    try {
      context.drawImage(video, 0, 0, width, height);
      if (settings.format === 'gray') {
        desaturateCanvas(context, width, height);
      }
      const quality = settings.quality / 100;
      let blob = await encodeCameraJpeg(canvas, quality);
      if (blob && blob.size > UPLINK_JPEG_MAX) {
        blob = await encodeCameraJpeg(canvas, quality / 2);
      }
      if (
        !blob ||
        blob.size > UPLINK_JPEG_MAX ||
        this.cameraCanvas !== canvas
      ) {
        return;
      }
      const jpeg = new Uint8Array(await blob.arrayBuffer());
      this.handlers.sendVideo(packCameraJpeg(width, height, jpeg));
    } catch {
      // One failed encode drops that frame; the next capture tick tries again.
    } finally {
      this.cameraEncoding = false;
    }
  }

  stopCamera() {
    this.stopCameraFrames();
    this.cameraStream?.getTracks().forEach((track) => track.stop());
    this.cameraStream = null;
    this.cameraVideo = null;
    this.cameraCanvas = null;
  }

  close() {
    this.stopMicrophone();
    this.stopFile();
    this.stopCamera();
    this.stopPlayback();
    this.stopLocalRecording();
    void this.context?.close();
    this.context = null;
  }
}

const deviceFrames = new WeakMap<HTMLCanvasElement, number>();

/** Replaces every pixel's colour with its luma so JPEG can encode a single grey plane. */
function desaturateCanvas(
  context: OffscreenCanvasRenderingContext2D | CanvasRenderingContext2D,
  width: number,
  height: number,
) {
  const image = context.getImageData(0, 0, width, height);
  const data = image.data;
  for (let offset = 0; offset < data.length; offset += 4) {
    const luma =
      (77 * data[offset]! + 150 * data[offset + 1]! + 29 * data[offset + 2]!) >>
      8;
    data[offset] = luma;
    data[offset + 1] = luma;
    data[offset + 2] = luma;
  }
  context.putImageData(image, 0, 0);
}

/** Encodes a camera canvas as JPEG; OffscreenCanvas keeps the encode off the DOM path. */
function encodeCameraJpeg(
  canvas: OffscreenCanvas | HTMLCanvasElement,
  quality: number,
): Promise<Blob | null> {
  if (typeof OffscreenCanvas !== 'undefined' && canvas instanceof OffscreenCanvas) {
    return canvas.convertToBlob({ type: 'image/jpeg', quality });
  }
  return new Promise((resolve) =>
    (canvas as HTMLCanvasElement).toBlob(resolve, 'image/jpeg', quality),
  );
}

/** Decodes one device JPEG into the canvas; a slower older frame is dropped, not painted over. */
export function paintDeviceFrame(
  canvas: HTMLCanvasElement | null,
  jpeg: Uint8Array,
  width: number,
  height: number,
) {
  if (!canvas) {
    return;
  }
  const frame = (deviceFrames.get(canvas) ?? 0) + 1;
  deviceFrames.set(canvas, frame);
  void createImageBitmap(new Blob([jpeg.slice()], { type: 'image/jpeg' }))
    .then((bitmap) => {
      if (deviceFrames.get(canvas) !== frame) {
        bitmap.close();
        return;
      }
      if (canvas.width !== width) {
        canvas.width = width;
      }
      if (canvas.height !== height) {
        canvas.height = height;
      }
      canvas.getContext('2d')?.drawImage(bitmap, 0, 0);
      bitmap.close();
    })
    .catch(() => undefined);
}
