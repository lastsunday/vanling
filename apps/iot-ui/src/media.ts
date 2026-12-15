import { useEffect, useRef, type RefObject } from 'react';

/**
 * The browser half of the media lanes: microphone in, speaker out, device camera in, browser
 * camera out. Frames are the same binary layout the firmware parses, so the socket carries
 * them beside the JSON.
 */

export const LANE_AUDIO_OUT = 0x11;
export const LANE_AUDIO_IN = 0x12;
export const LANE_VIDEO_OUT = 0x13;
export const LANE_VIDEO_IN = 0x14;

/** What the browser camera packs and the firmware expects: 80 x 60, four bits per pixel. */
export const VIDEO_WIDTH = 80;
export const VIDEO_HEIGHT = 60;
export const VIDEO_BYTES = (VIDEO_WIDTH * VIDEO_HEIGHT) / 2;
/** What the device camera sends: a baseline colour JPEG at half the sensor window. */
export const CAMERA_WIDTH = 160;
export const CAMERA_HEIGHT = 120;

/** The wire rate; both ends capture and play at 16 kHz. */
const AUDIO_RATE = 16_000;
/** 50 ms of μ-law: the file's frame size, and the speaker lane's drain granularity. */
const AUDIO_CHUNK = 800;

const ULAW_BIAS = 0x84;
const ULAW_CLIP = 32_635;

export function encodeUlaw(sample: number): number {
  let value = sample;
  const sign = value < 0 ? 0x80 : 0;
  if (value < 0) {
    value = -value;
  }
  value = Math.min(value, ULAW_CLIP) + ULAW_BIAS;
  let exponent = 7;
  for (let mask = 0x4000; mask > 0x80; mask >>= 1) {
    if (value & mask) {
      break;
    }
    exponent -= 1;
  }
  const mantissa = (value >> (exponent + 3)) & 0x0f;
  return ~(sign | (exponent << 4) | mantissa) & 0xff;
}

export function decodeUlaw(byte: number): number {
  const value = ~byte & 0xff;
  const magnitude = (((value & 0x0f) << 3) + ULAW_BIAS) << ((value & 0x70) >> 4);
  return value & 0x80 ? ULAW_BIAS - magnitude : magnitude - ULAW_BIAS;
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

/** The speaker's fractional position, carried across callbacks like [`ChunkState`]. */
export interface PlaybackState {
  previous: number;
  next: number | null;
  phase: number;
}

/**
 * Plays the wire's 16 kHz lane into an output buffer at whatever rate the context runs,
 * interpolating between samples. A gap holds the last sample instead of falling to zero,
 * which is a step discontinuity — the click a slow device or a jittery link would otherwise
 * inject into every word.
 */
export function upsampleChunk(
  out: Float32Array,
  rate: number,
  state: PlaybackState,
  read: () => number | undefined,
) {
  const step = AUDIO_RATE / rate;
  for (let index = 0; index < out.length; index += 1) {
    if (state.phase >= 1) {
      state.previous = state.next ?? state.previous;
      state.next = null;
      state.phase -= 1;
    }
    if (state.next === null) {
      state.next = read() ?? state.previous;
    }
    out[index] = state.previous + (state.next - state.previous) * state.phase;
    state.phase += step;
  }
}

export interface MediaHandlers {
  sendBinary: (frame: Uint8Array) => boolean;
  /** One device JPEG and its declared size; the page paints it whenever it arrives. */
  onDeviceFrame: (jpeg: Uint8Array, width: number, height: number) => void;
  /** Whether the socket is up; toggles disable themselves while it is not. */
  connected: boolean;
  /** A file the page started streaming has reached its last frame. */
  onFileEnded?: () => void;
  /** How much of the file has gone out; the page draws it as a progress bar. */
  onFileProgress?: (status: FileStatus) => void;
  /** Tells the device to drop what it already holds — a pause, a seek, a stop. */
  flushSpeaker?: () => void;
}

/** What the page needs to draw the file's progress bar and its transport buttons. */
export interface FileStatus {
  /** μ-law bytes handed to the device so far. */
  sent: number;
  /** The whole file, as bytes at the wire rate. */
  total: number;
  playing: boolean;
}

export interface MediaOptions {
  audio: boolean;
  video: boolean;
  remote: boolean;
  fps: number;
  volume: number;
}

export class MediaSession {
  private context: AudioContext | null = null;
  private ring = new Ring(AUDIO_RATE * 2);
  private output: ScriptProcessorNode | null = null;
  private playbackGain: GainNode | null = null;
  private playbackLevel = 1;
  private play: PlaybackState = { previous: 0, next: null, phase: 0 };
  private micState: ChunkState = { previous: 0, phase: 0 };
  private micStream: MediaStream | null = null;
  private micNode: ScriptProcessorNode | null = null;
  private cameraStream: MediaStream | null = null;
  private cameraVideo: HTMLVideoElement | null = null;
  private cameraCanvas: HTMLCanvasElement | null = null;
  private cameraTimer: number | undefined;
  private fileTimer: number | undefined;
  private fileBuffer: Uint8Array | null = null;
  private fileAt = 0;

  /** Replaced every render so the session always calls the current closures. */
  handlers: MediaHandlers;

  constructor(handlers: MediaHandlers) {
    this.handlers = handlers;
  }

  private async context_(): Promise<AudioContext> {
    if (!this.context) {
      this.context = new AudioContext({ sampleRate: 48_000 });
    }
    if (this.context.state === 'suspended') {
      await this.context.resume();
    }
    return this.context;
  }

  startPlayback() {
    if (this.output) {
      return;
    }
    void this.context_().then((context) => {
      if (this.output) {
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
        this.pull(out, context.sampleRate);
      };
      silent.connect(mute).connect(output);
      output.connect(gain).connect(context.destination);
      silent.start();
      this.output = output;
      this.playbackGain = gain;
    });
  }

  /** The browser's own listening level; the device's speaker has a separate control. */
  setPlaybackVolume(percent: number) {
    const level = Math.max(0, Math.min(100, percent)) / 100;
    this.playbackLevel = level * level;
    if (this.playbackGain) {
      this.playbackGain.gain.value = this.playbackLevel;
    }
  }

  /** Stops playing the device microphone; the context and the lane's controller stay. */
  stopPlayback() {
    this.output?.disconnect();
    this.output = null;
    this.playbackGain = null;
    this.ring = new Ring(AUDIO_RATE * 2);
    this.play = { previous: 0, next: null, phase: 0 };
  }

  /** Plays the wire's 16 kHz lane at whatever rate this context actually runs. */
  private pull(out: Float32Array, rate: number) {
    upsampleChunk(out, rate, this.play, () => this.ring.shift() ?? undefined);
  }

  handleBinary(bytes: Uint8Array) {
    if (bytes.length === 0) {
      return;
    }
    switch (bytes[0]) {
      case LANE_AUDIO_OUT: {
        const samples = new Float32Array(bytes.length - 1);
        for (let index = 1; index < bytes.length; index += 1) {
          samples[index - 1] = decodeUlaw(bytes[index]) / 32_768;
        }
        this.ring.push(samples);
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
      default:
        break;
    }
  }

  async startMicrophone() {
    if (this.micStream) {
      return;
    }
    const stream = await navigator.mediaDevices.getUserMedia({
      // AGC pumped quiet rooms up and clipped loud speech into a crack; the wire keeps the
      // microphone's own level and a fixed headroom instead.
      audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: false },
    });
    const context = await this.context_();
    const source = context.createMediaStreamSource(stream);
    // The wire is 16 kHz, so everything above its 8 kHz Nyquist has to leave before the
    // fractional decimation, or it folds back as hiss.
    const antiAlias = context.createBiquadFilter();
    antiAlias.type = 'lowpass';
    antiAlias.frequency.value = 7_000;
    antiAlias.Q.value = 0.707;
    const node = context.createScriptProcessor(2_048, 1, 1);
    node.onaudioprocess = (event) => {
      const input = event.inputBuffer.getChannelData(0);
      const frame = downsampleChunk(input, context.sampleRate, this.micState);
      if (frame.length === 0) {
        return;
      }
      const packet = new Uint8Array(frame.length + 1);
      packet[0] = LANE_AUDIO_IN;
      for (let index = 0; index < frame.length; index += 1) {
        packet[index + 1] = encodeUlaw(Math.max(-1, Math.min(1, frame[index])) * 32_767);
      }
      this.handlers.sendBinary(packet);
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
    this.micState = { previous: 0, phase: 0 };
  }

  async playFile(file: File): Promise<void> {
    this.stopFile();
    const data = await file.arrayBuffer();
    const context = await this.context_();
    const decoded = await context.decodeAudioData(data);
    // One channel at the wire rate, whatever the file carried.
    const frames = Math.max(1, Math.ceil(decoded.duration * AUDIO_RATE));
    const offline = new OfflineAudioContext(1, frames, AUDIO_RATE);
    const source = offline.createBufferSource();
    source.buffer = decoded;
    source.connect(offline.destination);
    source.start();
    const rendered = await offline.startRendering();
    const samples = rendered.getChannelData(0);
    const encoded = new Uint8Array(samples.length);
    for (let index = 0; index < samples.length; index += 1) {
      encoded[index] = encodeUlaw(Math.round(samples[index] * 32_767));
    }
    this.loadFile(encoded);
  }

  /** Hands an encoded wire buffer to the transport; [`playFile`] is the decoding half. */
  loadFile(encoded: Uint8Array) {
    this.stopFile();
    this.fileBuffer = encoded;
    this.fileAt = 0;
    this.startFileTimer();
  }

  /** The progress bar's numbers, or `null` before a file is loaded. */
  get fileStatus(): FileStatus | null {
    const buffer = this.fileBuffer;
    if (!buffer) {
      return null;
    }
    return {
      sent: this.fileAt,
      total: buffer.length,
      playing: this.fileTimer !== undefined,
    };
  }

  private startFileTimer() {
    // Real time: one 50 ms frame every 50 ms, so the lane holds a call-sized backlog.
    this.fileTimer = window.setInterval(() => this.pumpFile(), 50);
    this.reportFile();
  }

  private reportFile() {
    const status = this.fileStatus;
    if (status) {
      this.handlers.onFileProgress?.(status);
    }
  }

  /** Holds the file where it is; the device drops its own backlog so nothing plays on. */
  pauseFile() {
    if (this.fileTimer === undefined) {
      return;
    }
    window.clearInterval(this.fileTimer);
    this.fileTimer = undefined;
    this.handlers.flushSpeaker?.();
    this.reportFile();
  }

  resumeFile() {
    if (!this.fileBuffer || this.fileTimer !== undefined) {
      return;
    }
    if (this.fileAt >= this.fileBuffer.length) {
      this.fileAt = 0;
    }
    this.handlers.flushSpeaker?.();
    this.startFileTimer();
  }

  /** Moves the file to `ratio` of its length; a paused file stays paused there. */
  seekFile(ratio: number) {
    const buffer = this.fileBuffer;
    if (!buffer) {
      return;
    }
    const at = Math.round(Math.max(0, Math.min(1, ratio)) * buffer.length);
    this.fileAt = Math.min(at, buffer.length);
    this.handlers.flushSpeaker?.();
    this.reportFile();
  }

  private pumpFile() {
    const buffer = this.fileBuffer;
    if (!buffer || this.fileAt >= buffer.length) {
      this.stopFile();
      this.handlers.onFileEnded?.();
      return;
    }
    const end = Math.min(this.fileAt + AUDIO_CHUNK, buffer.length);
    const packet = new Uint8Array(end - this.fileAt + 1);
    packet[0] = LANE_AUDIO_IN;
    packet.set(buffer.subarray(this.fileAt, end), 1);
    this.fileAt = end;
    this.handlers.sendBinary(packet);
    this.reportFile();
  }

  /** Stops and rewinds; the file stays loaded so the page can play it again. */
  stopFile() {
    window.clearInterval(this.fileTimer);
    this.fileTimer = undefined;
    this.fileAt = 0;
    if (this.fileBuffer) {
      this.handlers.flushSpeaker?.();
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
        video: { width: 320, height: 240, facingMode: 'user' },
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
      this.cameraCanvas = document.createElement('canvas');
      this.cameraCanvas.width = VIDEO_WIDTH;
      this.cameraCanvas.height = VIDEO_HEIGHT;
    }
    return stream;
  }

  startCameraFrames(fps: number) {
    this.stopCameraFrames();
    const period = Math.round(1_000 / Math.max(1, Math.min(10, fps)));
    this.cameraTimer = window.setInterval(() => this.pumpCamera(), period);
  }

  stopCameraFrames() {
    window.clearInterval(this.cameraTimer);
    this.cameraTimer = undefined;
  }

  private pumpCamera() {
    const video = this.cameraVideo;
    const canvas = this.cameraCanvas;
    if (!video || !canvas) {
      return;
    }
    const context = canvas.getContext('2d', { willReadFrequently: true });
    if (!context) {
      return;
    }
    context.drawImage(video, 0, 0, VIDEO_WIDTH, VIDEO_HEIGHT);
    const pixels = context.getImageData(0, 0, VIDEO_WIDTH, VIDEO_HEIGHT).data;
    const packed = new Uint8Array(VIDEO_BYTES);
    for (let index = 0; index < VIDEO_WIDTH * VIDEO_HEIGHT; index += 1) {
      const at = index * 4;
      const luma = (pixels[at] * 77 + pixels[at + 1] * 150 + pixels[at + 2] * 29) >> 8;
      const nibble = (luma >> 4) & 0x0f;
      packed[index >> 1] |= index % 2 === 0 ? nibble << 4 : nibble;
    }
    const packet = new Uint8Array(3 + VIDEO_BYTES);
    packet[0] = LANE_VIDEO_IN;
    packet[1] = VIDEO_WIDTH;
    packet[2] = VIDEO_HEIGHT;
    packet.set(packed, 3);
    this.handlers.sendBinary(packet);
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
    void this.context?.close();
    this.context = null;
  }
}

const deviceFrames = new WeakMap<HTMLCanvasElement, number>();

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

/** Keeps one `MediaSession` alive across renders, with the device picture painted on a ref. */
export function useMedia(handlers: MediaHandlers, canvas: RefObject<HTMLCanvasElement | null>) {
  const session = useRef<MediaSession | null>(null);
  if (!session.current) {
    session.current = new MediaSession(handlers);
  }
  const live = session.current;
  live.handlers = {
    ...handlers,
    onDeviceFrame: (jpeg, width, height) => {
      paintDeviceFrame(canvas.current, jpeg, width, height);
      handlers.onDeviceFrame(jpeg, width, height);
    },
  };
  useEffect(() => () => session.current?.close(), []);
  return live;
}
