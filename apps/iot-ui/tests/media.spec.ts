import { describe, expect, it, vi } from 'vitest';

import { downsampleChunk, LANE_VIDEO_OUT, MediaSession, upsampleChunk } from '../src/media';

function session(onDeviceFrame: (jpeg: Uint8Array, width: number, height: number) => void) {
  return new MediaSession({
    sendBinary: () => true,
    onDeviceFrame,
    connected: true,
  });
}

describe('the device video lane', () => {
  it('splits the header from a JPEG and keeps the declared size', () => {
    const frame = vi.fn();
    const jpeg = new Uint8Array([0xff, 0xd8, 0xff, 0xd9]);
    const packet = new Uint8Array([LANE_VIDEO_OUT, 0x01, 0x40, 0x00, 0xf0, ...jpeg]);

    session(frame).handleBinary(packet);

    expect(frame).toHaveBeenCalledWith(jpeg, 320, 240);
  });

  it('drops a header that has no picture behind it', () => {
    const frame = vi.fn();

    session(frame).handleBinary(new Uint8Array([LANE_VIDEO_OUT, 0x01, 0x40, 0x00, 0xf0]));

    expect(frame).not.toHaveBeenCalled();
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

describe('the file transport', () => {
  const handlers = () => ({
    sendBinary: vi.fn(() => true),
    onDeviceFrame: () => undefined,
    connected: true,
    flushSpeaker: vi.fn(),
  });

  it('sends the file at the wire rate and reports how much went out', () => {
    vi.useFakeTimers();
    const sent = handlers();
    const session = new MediaSession(sent);
    session.loadFile(new Uint8Array(4 * 800));
    vi.advanceTimersByTime(100);
    expect(sent.sendBinary).toHaveBeenCalledTimes(2);
    expect(session.fileStatus).toEqual({ sent: 1_600, total: 3_200, playing: true });
    vi.useRealTimers();
  });

  it('holds the position on a pause and drops the device backlog', () => {
    vi.useFakeTimers();
    const sent = handlers();
    const session = new MediaSession(sent);
    session.loadFile(new Uint8Array(4 * 800));
    vi.advanceTimersByTime(50);
    session.pauseFile();
    expect(sent.flushSpeaker).toHaveBeenCalled();
    expect(session.fileStatus).toEqual({ sent: 800, total: 3_200, playing: false });
    vi.advanceTimersByTime(500);
    expect(session.fileStatus?.sent).toBe(800);
    vi.useRealTimers();
  });

  it('moves to a seeked position and plays on from there', () => {
    vi.useFakeTimers();
    const sent = handlers();
    const session = new MediaSession(sent);
    session.loadFile(new Uint8Array(4 * 800));
    session.seekFile(0.5);
    expect(session.fileStatus?.sent).toBe(1_600);
    vi.advanceTimersByTime(50);
    expect(session.fileStatus?.sent).toBe(2_400);
    vi.useRealTimers();
  });

  it('rewinds on a stop and can play the same file again', () => {
    vi.useFakeTimers();
    const sent = handlers();
    const session = new MediaSession(sent);
    session.loadFile(new Uint8Array(4 * 800));
    vi.advanceTimersByTime(100);
    session.stopFile();
    expect(session.fileStatus).toEqual({ sent: 0, total: 3_200, playing: false });
    session.resumeFile();
    expect(session.fileStatus?.playing).toBe(true);
    vi.advanceTimersByTime(50);
    expect(session.fileStatus?.sent).toBe(800);
    vi.useRealTimers();
  });
});

describe('the speaker resampler', () => {
  it('plays the wire at 16 kHz into a 48 kHz context without slowing it', () => {
    const state = { previous: 0, next: null, phase: 0 };
    let read = 0;
    const out = new Float32Array(48_000);
    upsampleChunk(out, 48_000, state, () => {
      read += 1;
      return 0.5;
    });
    expect(read).toBe(16_000);
  });

  it('holds the last sample across a gap instead of dropping to zero', () => {
    const state = { previous: 0, next: null, phase: 0 };
    const source = [0.5];
    const out = new Float32Array(6);
    upsampleChunk(out, 48_000, state, () => source.shift());
    expect(out[3]).toBeCloseTo(0.5, 5);
    expect(out[4]).toBeCloseTo(0.5, 5);
    expect(out[5]).toBeCloseTo(0.5, 5);
  });
});
