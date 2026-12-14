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

/** What the firmware packs and expects: 80 x 60, four bits per pixel, one byte every two. */
export const VIDEO_WIDTH = 80;
export const VIDEO_HEIGHT = 60;
export const VIDEO_BYTES = (VIDEO_WIDTH * VIDEO_HEIGHT) / 2;

/** The wire rate; the device's capture runs at 16 kHz and halves on the way out. */
const AUDIO_RATE = 8_000;
/** 50 ms of μ-law: the file's frame size, and the speaker lane's drain granularity. */
const AUDIO_CHUNK = 400;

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

  pull(out: Float32Array) {
    for (let index = 0; index < out.length; index += 1) {
      if (this.count === 0) {
        out[index] = 0;
        continue;
      }
      out[index] = this.data[this.read];
      this.read = (this.read + 1) % this.data.length;
      this.count -= 1;
    }
  }
}

export interface MediaHandlers {
  sendBinary: (frame: Uint8Array) => boolean;
  /** One packed device picture; the page paints it whenever it arrives. */
  onDeviceFrame: (packed: Uint8Array) => void;
  /** Whether the socket is up; toggles disable themselves while it is not. */
  connected: boolean;
  /** A file the page started streaming has reached its last frame. */
  onFileEnded?: () => void;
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
      output.onaudioprocess = (event) => {
        const out = event.outputBuffer.getChannelData(0);
        this.ring.pull(out);
      };
      silent.connect(mute).connect(output).connect(context.destination);
      silent.start();
      this.output = output;
    });
  }

  handleBinary(bytes: Uint8Array) {
    if (bytes.length === 0) {
      return;
    }
    switch (bytes[0]) {
      case LANE_AUDIO_OUT: {
        const samples = new Float32Array((bytes.length - 1) * 6);
        for (let index = 1; index < bytes.length; index += 1) {
          const sample = decodeUlaw(bytes[index]) / 32_768;
          samples.fill(sample, (index - 1) * 6, index * 6);
        }
        this.ring.push(samples);
        break;
      }
      case LANE_VIDEO_OUT: {
        if (bytes.length >= 3 + VIDEO_BYTES) {
          this.handlers.onDeviceFrame(bytes.subarray(3, 3 + VIDEO_BYTES));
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
      audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true },
    });
    const context = await this.context_();
    const source = context.createMediaStreamSource(stream);
    const node = context.createScriptProcessor(2_048, 1, 1);
    node.onaudioprocess = (event) => {
      const input = event.inputBuffer.getChannelData(0);
      const frame = this.downsample(input, context.sampleRate);
      if (frame.length === 0) {
        return;
      }
      const packet = new Uint8Array(frame.length + 1);
      packet[0] = LANE_AUDIO_IN;
      for (let index = 0; index < frame.length; index += 1) {
        packet[index + 1] = encodeUlaw(frame[index]);
      }
      this.handlers.sendBinary(packet);
    };
    // The processor only runs while it is part of the graph; its output is unused.
    source.connect(node).connect(context.destination);
    this.micStream = stream;
    this.micNode = node;
  }

  stopMicrophone() {
    this.micNode?.disconnect();
    this.micNode = null;
    this.micStream?.getTracks().forEach((track) => track.stop());
    this.micStream = null;
  }

  private downsample(input: Float32Array, rate: number): Float32Array {
    const step = Math.max(1, Math.round(rate / AUDIO_RATE));
    const out = new Float32Array(Math.floor(input.length / step));
    for (let index = 0; index < out.length; index += 1) {
      let sum = 0;
      for (let at = 0; at < step; at += 1) {
        sum += input[index * step + at];
      }
      out[index] = (sum / step) * 32_768;
    }
    return out;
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
    this.fileBuffer = encoded;
    this.fileAt = 0;
    // Real time: one 50 ms frame every 50 ms, so the lane holds a call-sized backlog.
    this.fileTimer = window.setInterval(() => this.pumpFile(), 50);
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
  }

  stopFile() {
    window.clearInterval(this.fileTimer);
    this.fileTimer = undefined;
    this.fileBuffer = null;
    this.fileAt = 0;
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
    this.output?.disconnect();
    this.output = null;
    void this.context?.close();
    this.context = null;
  }
}

/** Paints one packed 80 x 60 picture into a canvas, scaled by the browser. */
export function paintDeviceFrame(canvas: HTMLCanvasElement | null, packed: Uint8Array) {
  if (!canvas) {
    return;
  }
  const context = canvas.getContext('2d');
  if (!context) {
    return;
  }
  const width = VIDEO_WIDTH;
  const height = VIDEO_HEIGHT;
  if (canvas.width !== width) {
    canvas.width = width;
  }
  if (canvas.height !== height) {
    canvas.height = height;
  }
  const image = context.createImageData(width, height);
  for (let index = 0; index < width * height; index += 1) {
    const nibble = index % 2 === 0 ? packed[index >> 1] >> 4 : packed[index >> 1] & 0x0f;
    const value = nibble * 0x11;
    image.data[index * 4] = value;
    image.data[index * 4 + 1] = value;
    image.data[index * 4 + 2] = value;
    image.data[index * 4 + 3] = 255;
  }
  context.putImageData(image, 0, 0);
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
    onDeviceFrame: (packed) => {
      paintDeviceFrame(canvas.current, packed);
      handlers.onDeviceFrame(packed);
    },
  };
  useEffect(() => () => session.current?.close(), []);
  return live;
}
