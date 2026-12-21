import { afterEach, describe, expect, it, vi } from 'vitest';

import {
  audioEncoderConfig,
  DEFAULT_AUDIO_CONFIG,
  downsampleChunk,
  FILE_BATCH_BYTES,
  FILE_BATCH_PACKETS,
  FILE_OPUS_BITRATE,
  FILE_PREFILL_PACKETS,
  FRAME_MS_OPTIONS,
  formatClock,
  LANE_AUDIO_FILE,
  LANE_RECORDING,
  LANE_VIDEO_OUT,
  MediaSession,
  OPUS_BITRATE,
  PLAYBACK_PRIME_SAMPLES,
  packFileBatch,
  packRgb565,
  parseRecordingChunk,
  parseRecordingPackets,
  pcmLevel,
  playoutReady,
  prefillPackets,
  recordingOgg,
  recordingWav,
  spectrumBands,
  VIDEO_BYTES,
  VIDEO_HEIGHT,
  VIDEO_WIDTH,
  waveformEnvelope,
  waveformFrame,
} from '../src/media';

function session(
  onDeviceFrame: (jpeg: Uint8Array, width: number, height: number) => void,
) {
  return new MediaSession({
    sendBinary: () => true,
    sendVideo: () => true,
    onDeviceFrame,
    connected: true,
  });
}

describe('the device video lane', () => {
  it('splits the header from a JPEG and keeps the declared size', () => {
    const frame = vi.fn();
    const jpeg = new Uint8Array([0xff, 0xd8, 0xff, 0xd9]);
    const packet = new Uint8Array([
      LANE_VIDEO_OUT,
      0x01,
      0x40,
      0x00,
      0xf0,
      ...jpeg,
    ]);

    session(frame).handleBinary(packet);

    expect(frame).toHaveBeenCalledWith(jpeg, 320, 240);
  });

  it('drops a header that has no picture behind it', () => {
    const frame = vi.fn();

    session(frame).handleBinary(
      new Uint8Array([LANE_VIDEO_OUT, 0x01, 0x40, 0x00, 0xf0]),
    );

    expect(frame).not.toHaveBeenCalled();
  });
});

describe('the saved-recording download lane', () => {
  const frame = (id: number, total: number, offset: number, data: number[]) =>
    new Uint8Array([
      LANE_RECORDING,
      1,
      id,
      (total >>> 24) & 0xff,
      (total >>> 16) & 0xff,
      (total >>> 8) & 0xff,
      total & 0xff,
      (offset >>> 24) & 0xff,
      (offset >>> 16) & 0xff,
      (offset >>> 8) & 0xff,
      offset & 0xff,
      ...data,
    ]);

  it('parses a framed chunk and rejects short or foreign frames', () => {
    expect(parseRecordingChunk(frame(7, 300, 256, [9, 8]))).toEqual({
      id: 7,
      total: 300,
      offset: 256,
      data: new Uint8Array([9, 8]),
    });
    expect(
      parseRecordingChunk(new Uint8Array([LANE_RECORDING, 1, 7])),
    ).toBeNull();
    expect(
      parseRecordingChunk(
        frame(7, 3, 0, [1]).map((value, index) => (index === 1 ? 0 : value)),
      ),
    ).toBeNull();
    expect(
      parseRecordingChunk(
        frame(7, 3, 0, [1]).map((value, index) =>
          index === 0 ? LANE_VIDEO_OUT : value,
        ),
      ),
    ).toBeNull();
  });

  it('dispatches recording chunks through the session decoder', () => {
    const chunks = vi.fn();
    const media = new MediaSession({
      sendBinary: () => true,
      sendVideo: () => true,
      onDeviceFrame: () => undefined,
      connected: true,
      onRecordingChunk: chunks,
    });
    const packet = frame(3, 10, 4, [5, 6]);
    media.handleBinary(packet);

    expect(chunks).toHaveBeenCalledWith({
      id: 3,
      total: 10,
      offset: 4,
      data: new Uint8Array([5, 6]),
    });
  });

  it('splits the flash payload into aligned Opus packets', () => {
    const payload = new Uint8Array([0, 3, 1, 2, 3, 0, 0, 0, 0, 1, 9, 0]);
    expect(parseRecordingPackets(payload)).toEqual([
      new Uint8Array([1, 2, 3]),
      new Uint8Array([9]),
    ]);
    expect(() => parseRecordingPackets(new Uint8Array())).toThrow();
    expect(() => parseRecordingPackets(new Uint8Array([0, 0, 0, 0]))).toThrow();
    expect(() => parseRecordingPackets(new Uint8Array([0, 4, 1, 2]))).toThrow();
  });
});

describe('saved-recording export', () => {
  const flash = (packets: Uint8Array[]): Uint8Array => {
    const out: number[] = [];
    for (const packet of packets) {
      out.push(packet.length >> 8, packet.length & 0xff, ...packet);
      while (out.length % 4 !== 0) {
        out.push(0);
      }
    }
    return new Uint8Array(out);
  };

  /** Bitwise Ogg CRC, independent of the table the exporter builds. */
  const oggCrc = (bytes: Uint8Array): number => {
    let crc = 0;
    for (const byte of bytes) {
      crc = (crc ^ (byte << 24)) >>> 0;
      for (let bit = 0; bit < 8; bit += 1) {
        crc =
          crc & 0x8000_0000
            ? ((crc << 1) ^ 0x04c1_1db7) >>> 0
            : (crc << 1) >>> 0;
      }
    }
    return crc >>> 0;
  };

  interface OggPage {
    flags: number;
    granule: number;
    serial: number;
    sequence: number;
    lacing: number[];
    data: Uint8Array;
  }

  const readOgg = (file: Uint8Array): OggPage[] => {
    const pages: OggPage[] = [];
    let at = 0;
    while (at < file.length) {
      const rest = file.slice(at);
      expect([...rest.slice(0, 4)]).toEqual([0x4f, 0x67, 0x67, 0x53]);
      expect(rest[4]).toBe(0);
      const count = rest[26]!;
      const lacing = [...rest.slice(27, 27 + count)];
      const size = lacing.reduce((sum, value) => sum + value, 0);
      const page = rest.slice(0, 27 + count + size);
      const view = new DataView(page.buffer);
      const zeroed = page.slice();
      zeroed.fill(0, 22, 26);
      expect(view.getUint32(22, true)).toBe(oggCrc(zeroed));
      pages.push({
        flags: page[5]!,
        granule: view.getUint32(6, true),
        serial: view.getUint32(14, true),
        sequence: view.getUint32(18, true),
        lacing,
        data: page.slice(27 + count),
      });
      at += page.length;
    }
    return pages;
  };

  const extractedPackets = (pages: OggPage[]): Uint8Array[] => {
    const packets: Uint8Array[] = [];
    for (const page of pages) {
      const parts: number[] = [];
      let offset = 0;
      for (const segment of page.lacing) {
        parts.push(...page.data.subarray(offset, offset + segment));
        offset += segment;
        if (segment < 255) {
          packets.push(new Uint8Array(parts));
          parts.length = 0;
        }
      }
    }
    return packets;
  };

  it('muxes the flash payload into Ogg Opus without re-encoding packets', () => {
    const packets = [
      new Uint8Array([0xf8, 1, 2, 3]),
      new Uint8Array(255).fill(7),
      new Uint8Array([0xf8, 9]),
    ];
    const pages = readOgg(recordingOgg(flash(packets)));
    expect(pages.map((page) => page.flags)).toEqual([0x02, 0, 0x04]);
    expect(pages.map((page) => page.sequence)).toEqual([0, 1, 2]);
    expect(new Set(pages.map((page) => page.serial)).size).toBe(1);
    expect(pages.map((page) => page.granule)).toEqual([0, 0, 2_880]);
    expect([...pages[0]!.data]).toEqual([
      0x4f, 0x70, 0x75, 0x73, 0x48, 0x65, 0x61, 0x64, 1, 1, 0, 0, 0x80, 0x3e, 0, 0,
      0, 0, 0,
    ]);
    const tags = pages[1]!.data;
    expect(new TextDecoder().decode(tags.slice(0, 8))).toBe('OpusTags');
    const tagView = new DataView(tags.buffer);
    const vendorLength = tagView.getUint32(8, true);
    expect(new TextDecoder().decode(tags.slice(12, 12 + vendorLength))).toBe(
      'vanling-iot',
    );
    expect(tagView.getUint32(12 + vendorLength, true)).toBe(0);
    expect(tags.length).toBe(12 + vendorLength + 4);
    expect(pages[2]!.lacing).toEqual([4, 255, 0, 2]);
    expect(extractedPackets(pages.slice(2)).map((packet) => [...packet])).toEqual(
      packets.map((packet) => [...packet]),
    );
  });

  it('starts a new audio page when 255 lacing values fill up', () => {
    const packets = Array.from(
      { length: 260 },
      (_, index) => new Uint8Array([index & 0xff]),
    );
    const pages = readOgg(recordingOgg(flash(packets)));
    expect(pages.map((page) => page.flags)).toEqual([0x02, 0, 0, 0x04]);
    expect(pages.map((page) => page.granule)).toEqual([
      0, 0, 255 * 960, 260 * 960,
    ]);
    expect(pages[2]!.lacing.length).toBe(255);
    expect(pages[3]!.lacing.length).toBe(5);
    expect(extractedPackets(pages.slice(2)).length).toBe(260);
  });

  it('writes a 16 kHz mono 16-bit WAV by averaging three decoded samples', async () => {
    const emissions = [
      new Float32Array([0.5, 0.5, 0.5, 0.25]),
      new Float32Array([0.25, 0.25, 0.5, 0.5, 0.5, 1.5, 1.5]),
      new Float32Array([1.5]),
    ];
    const timestamps: number[] = [];
    let decodeIndex = 0;
    type DecoderOutput = (data: {
      numberOfFrames: number;
      copyTo: (samples: Float32Array, options?: unknown) => void;
      close: () => void;
    }) => void;
    class FakeDecoder {
      private readonly output: DecoderOutput;
      constructor(init: { output: DecoderOutput }) {
        this.output = init.output;
      }
      configure() {}
      decode(chunk: { timestamp: number }) {
        timestamps.push(chunk.timestamp);
        const samples = emissions[decodeIndex]!;
        decodeIndex += 1;
        this.output({
          numberOfFrames: samples.length,
          copyTo: (into: Float32Array) => into.set(samples, 0),
          close: () => undefined,
        });
      }
      async flush() {}
      close() {}
    }
    class FakeChunk {
      readonly timestamp: number;
      constructor(init: { timestamp: number }) {
        this.timestamp = init.timestamp;
      }
    }
    vi.stubGlobal('AudioEncoder', class {});
    vi.stubGlobal('AudioDecoder', FakeDecoder);
    vi.stubGlobal('AudioData', class {});
    vi.stubGlobal('EncodedAudioChunk', FakeChunk);
    try {
      const packets = [
        new Uint8Array([0xf8]),
        new Uint8Array([0xf8, 1]),
        new Uint8Array([0xf8, 2]),
      ];
      const wav = await recordingWav(flash(packets));
      expect(timestamps).toEqual([0, 20_000, 40_000]);
      expect(wav.length).toBe(44 + 8);
      const view = new DataView(wav.buffer);
      const text = (at: number, length: number) =>
        new TextDecoder().decode(wav.slice(at, at + length));
      expect(text(0, 4)).toBe('RIFF');
      expect(view.getUint32(4, true)).toBe(44);
      expect(text(8, 4)).toBe('WAVE');
      expect(text(12, 4)).toBe('fmt ');
      expect(view.getUint32(16, true)).toBe(16);
      expect(view.getUint16(20, true)).toBe(1);
      expect(view.getUint16(22, true)).toBe(1);
      expect(view.getUint32(24, true)).toBe(16_000);
      expect(view.getUint32(28, true)).toBe(32_000);
      expect(view.getUint16(32, true)).toBe(2);
      expect(view.getUint16(34, true)).toBe(16);
      expect(text(36, 4)).toBe('data');
      expect(view.getUint32(40, true)).toBe(8);
      expect([
        view.getInt16(44, true),
        view.getInt16(46, true),
        view.getInt16(48, true),
        view.getInt16(50, true),
      ]).toEqual([16_384, 8_192, 16_384, 32_767]);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it('rejects WAV export when nothing decodes or WebCodecs is missing', async () => {
    class SilentDecoder {
      constructor(_init: unknown) {}
      configure() {}
      decode() {}
      async flush() {}
      close() {}
    }
    class FakeChunk {
      constructor(_init: unknown) {}
    }
    const payload = flash([new Uint8Array([1])]);
    vi.stubGlobal('AudioEncoder', class {});
    vi.stubGlobal('AudioDecoder', SilentDecoder);
    vi.stubGlobal('AudioData', class {});
    vi.stubGlobal('EncodedAudioChunk', FakeChunk);
    try {
      await expect(recordingWav(payload)).rejects.toThrow('no audio');
    } finally {
      vi.unstubAllGlobals();
    }
    await expect(recordingWav(payload)).rejects.toThrow('WebCodecs');
  });
});

describe('local saved-recording playback', () => {
  it('decodes every packet into one buffer and reports the end', async () => {
    const decoded: Array<{ timestamp: number; data: Uint8Array }> = [];
    let output:
      | ((data: {
          numberOfFrames: number;
          copyTo: (samples: Float32Array) => void;
          close: () => void;
        }) => void)
      | null = null;
    const sources: FakeSource[] = [];
    let copiedSamples: Float32Array | null = null;
    class FakeDecoder {
      constructor(init: { output: typeof output }) {
        output = init.output;
      }
      configure() {}
      decode(chunk: { timestamp: number; data: Uint8Array }) {
        decoded.push({ timestamp: chunk.timestamp, data: chunk.data });
        output?.({
          numberOfFrames: 2,
          copyTo: (samples: Float32Array) => samples.set([0.5, -0.5], 0),
          close: () => undefined,
        });
      }
      async flush() {}
      close() {}
    }
    class FakeChunk {
      timestamp: number;
      data: Uint8Array;
      constructor(init: { timestamp: number; data: Uint8Array }) {
        this.timestamp = init.timestamp;
        this.data = init.data;
      }
    }
    class FakeSource {
      buffer: unknown = null;
      onended: (() => void) | null = null;
      started = false;
      stopped = false;
      connect(node: unknown) {
        return node;
      }
      start() {
        this.started = true;
      }
      stop() {
        this.stopped = true;
      }
      disconnect() {}
    }
    class FakeContext {
      state = 'running';
      destination = {};
      async resume() {}
      createBuffer() {
        return {
          copyToChannel: (samples: Float32Array) => {
            copiedSamples = samples.slice();
          },
        };
      }
      createBufferSource() {
        const source = new FakeSource();
        sources.push(source);
        return source;
      }
      createGain() {
        return {
          gain: { value: 1 },
          connect: (node: unknown) => node,
          disconnect: () => undefined,
        };
      }
    }
    const ended = vi.fn();
    vi.stubGlobal('AudioEncoder', class {});
    vi.stubGlobal('AudioDecoder', FakeDecoder);
    vi.stubGlobal('AudioData', class {});
    vi.stubGlobal('EncodedAudioChunk', FakeChunk);
    vi.stubGlobal('AudioContext', FakeContext);
    vi.stubGlobal('OfflineAudioContext', class {});
    try {
      const media = new MediaSession({
        sendBinary: () => true,
        sendVideo: () => true,
        onDeviceFrame: () => undefined,
        connected: true,
        onLocalRecordingEnded: ended,
      });
      const payload = new Uint8Array([0, 3, 1, 2, 3, 0, 0, 0, 0, 1, 9, 0]);
      await media.playLocalRecording(payload);
      expect(decoded.map((chunk) => [...chunk.data])).toEqual([[1, 2, 3], [9]]);
      expect(decoded.map((chunk) => chunk.timestamp)).toEqual([0, 20_000]);
      expect(copiedSamples).toEqual(new Float32Array([0.5, -0.5, 0.5, -0.5]));
      expect(sources[0]?.started).toBe(true);
      sources[0]?.onended?.();
      expect(ended).toHaveBeenCalledTimes(1);

      await media.playLocalRecording(payload);
      expect(sources[1]?.started).toBe(true);
      media.stopLocalRecording();
      expect(sources[1]?.stopped).toBe(true);
      expect(ended).toHaveBeenCalledTimes(1);
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

describe('the browser camera packer', () => {
  it('writes RGB565 high byte first, as the panel reads it', () => {
    const pixels = new Uint8ClampedArray([255, 0, 0, 255, 0, 0, 255, 255]);
    expect([...packRgb565(pixels, 2, 1)]).toEqual([0xf8, 0x00, 0x00, 0x1f]);
  });

  it('packs the size the device TLS read path sustains twice a second', () => {
    expect([VIDEO_WIDTH, VIDEO_HEIGHT, VIDEO_BYTES]).toEqual([
      160, 120, 38_400,
    ]);
  });
});

describe('the playout buffer', () => {
  it('waits for 200 ms before the first sample and re-primes after running dry', () => {
    expect(playoutReady(0, false)).toBe(false);
    expect(playoutReady(PLAYBACK_PRIME_SAMPLES - 1, false)).toBe(false);
    expect(playoutReady(PLAYBACK_PRIME_SAMPLES, false)).toBe(true);
    expect(playoutReady(1, true)).toBe(true);
    expect(playoutReady(0, true)).toBe(false);
  });
});

describe('the microphone resampler', () => {
  it('keeps a 44.1 kHz context at the wire rate', () => {
    const state = { previous: 0, phase: 0 };
    let emitted = 0;
    for (let chunk = 0; chunk < 10; chunk += 1) {
      emitted += downsampleChunk(new Float32Array(441), 44_100, state).length;
    }
    // 100 ms of 44.1 kHz is 1600 % of 16 kHz; rounding 44100/16000 to 3 emits ~1470 and
    // plays every voice 9% slow.
    expect(emitted).toBeGreaterThanOrEqual(1_599);
    expect(emitted).toBeLessThanOrEqual(1_601);
  });

  it('interpolates across the chunk boundary instead of restarting at silence', () => {
    const state = { previous: 0, phase: 0 };
    downsampleChunk(new Float32Array([0.25, 0.5]), 8_000, state);
    const out = downsampleChunk(new Float32Array([0.75, 1]), 8_000, state);
    expect(out.length).toBe(4);
    expect(out[0]).toBeCloseTo(0.5, 5);
    expect(out[1]).toBeCloseTo(0.625, 5);
    expect(out[2]).toBeCloseTo(0.75, 5);
    expect(out[3]).toBeCloseTo(0.875, 5);
  });
});

describe('the file waveform envelope', () => {
  it('normalises bucket peaks and tolerates empty or silent audio', () => {
    expect(waveformEnvelope(new Float32Array(), 4)).toEqual([]);
    expect(waveformEnvelope(new Float32Array([0, 0, 0, 0]), 2)).toEqual([0, 0]);
    expect(
      waveformEnvelope(new Float32Array([0.1, -0.5, 0.2, -0.1, 1, -0.5]), 3),
    ).toEqual([0.5, 0.2, 1]);
  });
});

describe('the live spectrum and PCM window', () => {
  it('maps real tones into matching log bands and keeps silence zero', () => {
    const rate = 16_000;
    const samples = (hz: number) => {
      const buffer = new Float32Array(4096);
      for (let index = 0; index < buffer.length; index += 1) {
        buffer[index] = 0.5 * Math.sin((2 * Math.PI * hz * index) / rate);
      }
      return buffer;
    };
    const silence = spectrumBands(new Float32Array(4096), 2048);
    expect(silence).toHaveLength(32);
    expect(silence.every((value) => value === 0)).toBe(true);

    const low = spectrumBands(samples(500), 2048);
    const high = spectrumBands(samples(4_000), 2048);
    const lowPeak = low.indexOf(Math.max(...low));
    const highPeak = high.indexOf(Math.max(...high));
    expect(Math.max(...low)).toBeGreaterThan(0.7);
    expect(Math.max(...high)).toBeGreaterThan(0.7);
    expect(lowPeak).toBeLessThan(highPeak);
    expect(low[31]).toBeLessThan(0.2);
    expect(high[0]).toBeLessThan(0.2);
  });

  it('returns the signed PCM window around the playback cursor', () => {
    const samples = new Float32Array(2000);
    for (let index = 0; index < samples.length; index += 1) {
      samples[index] = Math.sin(index / 10);
    }
    const wave = waveformFrame(samples, 1000, 64, 512);
    expect(wave).toHaveLength(64);
    expect(Math.max(...wave)).toBeGreaterThan(0.5);
    expect(Math.min(...wave)).toBeLessThan(-0.5);
    expect(waveformFrame(new Float32Array(), 0)).toEqual([]);
  });
});

describe('the live PCM level', () => {
  it('maps RMS dBFS onto 0..1 and ignores silence', () => {
    expect(pcmLevel(new Float32Array(), 10)).toBe(0);
    expect(pcmLevel(new Float32Array(100), 100)).toBe(0);
    const quiet = new Float32Array(800).fill(0.0005);
    const loud = new Float32Array(800).fill(0.5);
    expect(pcmLevel(quiet, 800)).toBe(0);
    expect(pcmLevel(loud, 800)).toBeGreaterThan(0.8);
    expect(pcmLevel(loud, 800)).toBeGreaterThan(
      pcmLevel(new Float32Array(800).fill(0.05), 800),
    );
  });

  it('reads the decoded samples under the playback cursor and drops to zero when paused', () => {
    vi.useFakeTimers();
    const sent = {
      sendBinary: vi.fn(() => true),
      sendVideo: vi.fn(() => true),
      onDeviceFrame: () => undefined,
      connected: true,
      flushSpeaker: vi.fn(() => true),
    };
    const media = new MediaSession(sent);
    const samples = new Float32Array(32_000);
    samples.fill(0.5, 0, 12_800);
    (media as unknown as { fileSamples: Float32Array }).fileSamples = samples;
    media.loadFile(
      Array.from({ length: 100 }, () => new Uint8Array([1])),
      20,
    );
    expect(media.fileLevel).toBe(0);

    vi.advanceTimersByTime(600);
    expect(media.fileLevel).toBeGreaterThan(0.8);
    expect(media.fileAnalysis()?.spectrum).toHaveLength(32);
    expect(media.fileAnalysis()?.wave).toHaveLength(64);

    vi.advanceTimersByTime(600);
    expect(media.fileLevel).toBe(0);

    media.pauseFile();
    expect(media.fileLevel).toBe(0);
    vi.useRealTimers();
  });
});

describe('the progress clock', () => {
  it('formats elapsed and total time as minutes and seconds', () => {
    expect(formatClock(0)).toBe('0:00');
    expect(formatClock(20)).toBe('0:00');
    expect(formatClock(65_000)).toBe('1:05');
    expect(formatClock(3_600_000)).toBe('1:00:00');
    expect(formatClock(3_725_000)).toBe('1:02:05');
    expect(formatClock(-500)).toBe('0:00');
  });
});

describe('the file transport', () => {
  afterEach(() => vi.useRealTimers());

  const handlers = () => ({
    sendBinary: vi.fn((_frame: Uint8Array) => true),
    sendVideo: vi.fn((_frame: Uint8Array) => true),
    onDeviceFrame: () => undefined,
    connected: true,
    flushSpeaker: vi.fn(() => true),
    onFileEnded: vi.fn(),
  });

  const packets = (count: number, size = 1) =>
    Array.from({ length: count }, (_, index) => {
      const packet = new Uint8Array(size);
      packet[0] = index & 0xff;
      return packet;
    });

  const decoded = (frame: Uint8Array) => {
    expect(frame[0]).toBe(LANE_AUDIO_FILE);
    expect(frame.length).toBeLessThanOrEqual(FILE_BATCH_BYTES);
    const count = frame[1];
    expect(count).toBeLessThanOrEqual(FILE_BATCH_PACKETS);
    const out: number[] = [];
    let at = 2;
    for (let index = 0; index < count; index += 1) {
      const len = (frame[at] << 8) | frame[at + 1];
      out.push(frame[at + 2]);
      at += 2 + len;
    }
    expect(at).toBe(frame.length);
    return out;
  };

  const batches = (sent: ReturnType<typeof handlers>) =>
    sent.sendBinary.mock.calls.map(([frame]) => decoded(frame));

  it('packs packets behind a count and big-endian lengths', () => {
    const source = [
      new Uint8Array([1, 2, 3]),
      new Uint8Array([4, 5]),
      new Uint8Array([6]),
    ];
    expect([...packFileBatch(source, 0, 2)]).toEqual([
      LANE_AUDIO_FILE,
      2,
      0,
      3,
      1,
      2,
      3,
      0,
      2,
      4,
      5,
    ]);
  });

  it('caps a batch at 50 packets and 7 KiB', () => {
    const small = packets(120);
    const packed = packFileBatch(small, 0, FILE_BATCH_PACKETS);
    expect(packed[1]).toBe(FILE_BATCH_PACKETS);

    const big = packets(20, 1_000);
    const capped = packFileBatch(big, 0, FILE_BATCH_PACKETS);
    expect(capped.length).toBeLessThanOrEqual(FILE_BATCH_BYTES);
    expect(capped[1]).toBe(7);
    expect(decoded(capped)).toEqual([0, 1, 2, 3, 4, 5, 6]);
    expect(decoded(packFileBatch(big, 7, FILE_BATCH_PACKETS))).toEqual([
      7, 8, 9, 10, 11, 12, 13,
    ]);
  });

  it('keeps the file encoder at 48 kbit/s while live voice stays at 24 kbit/s', () => {
    expect(OPUS_BITRATE).toBe(24_000);
    expect(FILE_OPUS_BITRATE).toBe(48_000);
  });

  it('configures the encoder frame duration for every selectable frame length', () => {
    for (const frameMs of FRAME_MS_OPTIONS) {
      expect(audioEncoderConfig(24_000, frameMs)).toEqual({
        codec: 'opus',
        sampleRate: 16_000,
        numberOfChannels: 1,
        bitrate: 24_000,
        opus: { frameDuration: frameMs * 1_000 },
      });
    }
  });

  it('resets a live encoder only when the frame duration changes', () => {
    const media = new MediaSession(handlers());
    const encoder = {
      configure: vi.fn(),
      reset: vi.fn(),
      encode: vi.fn(),
      flush: vi.fn(() => Promise.resolve()),
      close: vi.fn(),
    };
    (media as unknown as { micEncoder: typeof encoder }).micEncoder = encoder;

    media.setAudioConfig({ ...DEFAULT_AUDIO_CONFIG, liveBitrate: 32_000 });
    expect(encoder.reset).not.toHaveBeenCalled();
    expect(encoder.configure).toHaveBeenLastCalledWith(
      audioEncoderConfig(32_000, 20),
    );

    media.setAudioConfig({
      ...DEFAULT_AUDIO_CONFIG,
      frameMs: 40,
      liveBitrate: 32_000,
    });
    expect(encoder.reset).toHaveBeenCalledTimes(1);
    expect(encoder.configure).toHaveBeenLastCalledWith(
      audioEncoderConfig(32_000, 40),
    );
  });

  it('scales the two-second prefill with the loaded frame duration', () => {
    expect(prefillPackets(20)).toBe(100);
    expect(prefillPackets(40)).toBe(50);
    expect(prefillPackets(60)).toBe(33);
  });

  it('uses the loaded frame duration for prefill, progress and the clock', () => {
    vi.useFakeTimers();
    const sent = handlers();
    const media = new MediaSession(sent);
    const total = 80;
    media.loadFile(packets(total), 40);
    expect(batches(sent).flat()).toEqual(
      Array.from({ length: 50 }, (_, index) => index),
    );
    expect(media.fileStatus).toEqual({
      sent: 0,
      total,
      frameMs: 40,
      playing: true,
    });
    vi.advanceTimersByTime(200);
    expect(media.fileStatus?.sent).toBe(5);
  });

  it('caps each file batch at the configured packet count', () => {
    vi.useFakeTimers();
    const sent = handlers();
    const media = new MediaSession(sent);
    media.setAudioConfig({ ...DEFAULT_AUDIO_CONFIG, fileBatch: 10 });
    media.loadFile(packets(30));
    expect(batches(sent)).toHaveLength(3);
    expect(batches(sent).map((batch) => batch.length)).toEqual([10, 10, 10]);
  });

  it('prefills two seconds in two batches and tops up every 200 ms', () => {
    vi.useFakeTimers();
    const sent = handlers();
    const media = new MediaSession(sent);
    const total = 130;
    media.loadFile(packets(total));

    expect(batches(sent).flat()).toEqual(
      Array.from({ length: FILE_PREFILL_PACKETS }, (_, index) => index),
    );
    expect(batches(sent)).toHaveLength(2);
    expect(media.fileStatus).toEqual({
      sent: 0,
      total,
      frameMs: 20,
      playing: true,
    });

    vi.advanceTimersByTime(100);
    expect(media.fileStatus?.sent).toBe(5);
    expect(batches(sent)).toHaveLength(2);

    vi.advanceTimersByTime(100);
    expect(batches(sent).flat()).toEqual(
      Array.from({ length: FILE_PREFILL_PACKETS + 10 }, (_, index) => index),
    );
    expect(batches(sent)).toHaveLength(3);
    expect(media.fileStatus?.sent).toBe(10);
  });

  it('splits a byte-capped prefill across frames without holes', () => {
    vi.useFakeTimers();
    const sent = handlers();
    const media = new MediaSession(sent);
    const big = packets(120, 1_000);
    media.loadFile(big);
    const frames = sent.sendBinary.mock.calls.map(([frame]) => frame);
    expect(frames.length).toBeGreaterThan(1);
    for (const frame of frames) {
      expect(frame.length).toBeLessThanOrEqual(FILE_BATCH_BYTES);
    }
    expect(batches(sent).flat()).toEqual(
      Array.from({ length: FILE_PREFILL_PACKETS }, (_, index) => index),
    );
    expect(media.fileStatus?.sent).toBe(0);
  });

  it('catches up a stalled timer without exceeding a 2 s lead', () => {
    vi.useFakeTimers();
    const sent = handlers();
    const media = new MediaSession(sent);
    const total = 200;
    media.loadFile(packets(total));
    vi.setSystemTime(Date.now() + 1_800);
    vi.advanceTimersByTime(200);
    const flat = batches(sent).flat();
    expect(flat).toEqual(
      Array.from({ length: flat.length }, (_, index) => index),
    );
    expect(flat.length).toBe(FILE_PREFILL_PACKETS + 100);
    expect(sent.flushSpeaker).not.toHaveBeenCalled();
    expect(media.fileStatus?.sent).toBe(100);
  });

  it('flushes and re-anchors when the timer falls more than two seconds behind', () => {
    vi.useFakeTimers();
    const sent = handlers();
    const media = new MediaSession(sent);
    const total = 400;
    media.loadFile(packets(total));
    vi.setSystemTime(Date.now() + 4_200);
    vi.advanceTimersByTime(200);

    expect(sent.flushSpeaker).toHaveBeenCalledTimes(1);
    const frames = batches(sent);
    expect(frames).toHaveLength(4);
    expect(frames[0]).toEqual(Array.from({ length: 50 }, (_, index) => index));
    expect(frames[1]).toEqual(
      Array.from({ length: 50 }, (_, index) => 50 + index),
    );
    expect(frames[2]).toEqual(
      Array.from({ length: 50 }, (_, index) => (220 + index) & 0xff),
    );
    expect(frames[3]).toEqual(
      Array.from(
        { length: FILE_PREFILL_PACKETS - 50 },
        (_, index) => (270 + index) & 0xff,
      ),
    );
    expect(media.fileStatus).toEqual({
      sent: 220,
      total,
      frameMs: 20,
      playing: true,
    });

    vi.advanceTimersByTime(200);
    expect(batches(sent)).toHaveLength(5);
    expect(batches(sent)[4][0]).toBe(320 & 0xff);
    expect(media.fileStatus?.sent).toBe(230);
    expect(sent.flushSpeaker).toHaveBeenCalledTimes(1);
  });

  it('does not advance on a failed send and retries the same batch next tick', () => {
    vi.useFakeTimers();
    const sent = handlers();
    sent.sendBinary.mockReturnValue(false);
    const media = new MediaSession(sent);
    media.loadFile(packets(130));
    expect(batches(sent)).toHaveLength(1);
    expect(batches(sent)[0][0]).toBe(0);
    expect(media.fileStatus?.sent).toBe(0);

    vi.advanceTimersByTime(200);
    expect(batches(sent)).toHaveLength(2);
    expect(batches(sent)[1][0]).toBe(0);
    expect(media.fileStatus?.sent).toBe(10);

    sent.sendBinary.mockClear();
    sent.sendBinary.mockReturnValue(true);
    vi.advanceTimersByTime(200);
    expect(batches(sent)[0][0]).toBe(0);
    expect(batches(sent).flat()).toEqual(
      Array.from({ length: FILE_PREFILL_PACKETS + 20 }, (_, index) => index),
    );
  });

  it('keeps the already-sent prefix when a later frame in the burst fails', () => {
    vi.useFakeTimers();
    const sent = handlers();
    sent.sendBinary.mockReturnValueOnce(true).mockReturnValue(false);
    const media = new MediaSession(sent);
    media.loadFile(packets(120, 1_000));
    const frames = batches(sent);
    expect(frames).toHaveLength(2);
    expect(frames[0]).toEqual([0, 1, 2, 3, 4, 5, 6]);
    expect(frames[1]).toEqual([7, 8, 9, 10, 11, 12, 13]);

    sent.sendBinary.mockReturnValue(true);
    vi.advanceTimersByTime(200);
    expect(batches(sent)[2]).toEqual([7, 8, 9, 10, 11, 12, 13]);
  });

  it('rolls a pause back to the played position and re-primes on resume', () => {
    vi.useFakeTimers();
    const sent = handlers();
    const media = new MediaSession(sent);
    const total = 130;
    media.loadFile(packets(total));
    vi.advanceTimersByTime(100);
    media.pauseFile();
    expect(sent.flushSpeaker).toHaveBeenCalledTimes(1);
    expect(media.fileStatus).toEqual({
      sent: 5,
      total,
      frameMs: 20,
      playing: false,
    });
    expect(sent.sendBinary).toHaveBeenCalledTimes(2);

    vi.advanceTimersByTime(1_000);
    expect(media.fileStatus?.sent).toBe(5);
    expect(sent.sendBinary).toHaveBeenCalledTimes(2);

    media.resumeFile();
    expect(sent.flushSpeaker).toHaveBeenCalledTimes(2);
    expect(sent.sendBinary).toHaveBeenCalledTimes(4);
    const resumed = batches(sent).slice(2).flat();
    expect(resumed[0]).toBe(5);
    expect(resumed).toEqual(
      Array.from({ length: FILE_PREFILL_PACKETS }, (_, index) => 5 + index),
    );
    vi.advanceTimersByTime(200);
    expect(media.fileStatus?.sent).toBe(15);
  });

  it('seeks a paused file and restarts a playing one from the new position', () => {
    vi.useFakeTimers();
    const sent = handlers();
    const media = new MediaSession(sent);
    const total = 130;
    media.loadFile(packets(total));
    vi.advanceTimersByTime(100);
    media.seekFile(0.5);
    expect(sent.flushSpeaker).toHaveBeenCalledTimes(1);
    expect(media.fileStatus).toEqual({
      sent: 65,
      total,
      frameMs: 20,
      playing: true,
    });
    const seeked = batches(sent).slice(2).flat();
    expect(seeked[0]).toBe(65);
    vi.advanceTimersByTime(200);
    expect(media.fileStatus?.sent).toBe(75);

    media.pauseFile();
    expect(media.fileStatus).toEqual({
      sent: 75,
      total,
      frameMs: 20,
      playing: false,
    });
    const calls = sent.sendBinary.mock.calls.length;
    media.seekFile(0.25);
    expect(sent.sendBinary).toHaveBeenCalledTimes(calls);
    expect(media.fileStatus).toEqual({
      sent: 33,
      total,
      frameMs: 20,
      playing: false,
    });
    media.resumeFile();
    const resumed = batches(sent).slice(calls).flat();
    expect(resumed[0]).toBe(33);
  });

  it('stops when the flush is refused before resuming or seeking playback', () => {
    vi.useFakeTimers();
    const sent = handlers();
    sent.flushSpeaker.mockReturnValue(false);
    const media = new MediaSession(sent);
    media.loadFile(packets(130));
    vi.advanceTimersByTime(100);
    media.pauseFile();
    expect(media.fileStatus).toEqual({
      sent: 5,
      total: 130,
      frameMs: 20,
      playing: false,
    });
    const calls = sent.sendBinary.mock.calls.length;
    media.resumeFile();
    expect(media.fileStatus?.playing).toBe(false);
    expect(sent.sendBinary).toHaveBeenCalledTimes(calls);

    sent.flushSpeaker.mockReturnValue(true);
    media.resumeFile();
    expect(media.fileStatus?.playing).toBe(true);
    sent.flushSpeaker.mockReturnValue(false);
    media.seekFile(0.5);
    expect(media.fileStatus).toEqual({
      sent: 65,
      total: 130,
      frameMs: 20,
      playing: false,
    });
    expect(sent.sendBinary).toHaveBeenCalledTimes(calls + 2);
  });

  it('waits for the device to drain before ending and does not flush the tail', () => {
    vi.useFakeTimers();
    const sent = handlers();
    const media = new MediaSession(sent);
    const total = 20;
    media.loadFile(packets(total));
    expect(sent.sendBinary).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(380);
    expect(sent.onFileEnded).not.toHaveBeenCalled();
    expect(media.fileStatus).toEqual({
      sent: 19,
      total,
      frameMs: 20,
      playing: true,
    });
    expect(sent.flushSpeaker).not.toHaveBeenCalled();
    vi.advanceTimersByTime(20);
    expect(sent.onFileEnded).toHaveBeenCalledTimes(1);
    expect(sent.flushSpeaker).not.toHaveBeenCalled();
    expect(media.fileStatus).toEqual({
      sent: 0,
      total,
      frameMs: 20,
      playing: false,
    });
  });

  it('rewinds on a stop and can play the same file again', () => {
    vi.useFakeTimers();
    const sent = handlers();
    const media = new MediaSession(sent);
    media.loadFile(packets(130));
    vi.advanceTimersByTime(80);
    media.stopFile();
    expect(media.fileStatus).toEqual({
      sent: 0,
      total: 130,
      frameMs: 20,
      playing: false,
    });
    expect(sent.flushSpeaker).toHaveBeenCalledTimes(1);
    media.resumeFile();
    expect(media.fileStatus?.playing).toBe(true);
    expect(sent.flushSpeaker).toHaveBeenCalledTimes(2);
    vi.advanceTimersByTime(200);
    expect(media.fileStatus?.sent).toBe(10);
  });
});
