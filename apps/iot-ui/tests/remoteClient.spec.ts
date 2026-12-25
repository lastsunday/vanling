import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  MAX_IME_BYTES,
  argbToCss,
  clipUtf8,
  decodeResourceFrame,
  decodeUtf8,
  encodeIme,
  generationsOf,
} from '../src/remoteProtocol';
import { toDevicePoint } from '../src/remoteImage';
import { openRemoteWindow, remoteWindowFeatures, remoteWindowUrl } from '../src/remoteWindow';
import { remoteWsEndpoint } from '../src/remoteProtocol';

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('remote client helpers', () => {
  it('clips IME text to the device byte budget without splitting code points', () => {
    expect(MAX_IME_BYTES).toBe(512);
    expect(clipUtf8('hello')).toBe('hello');
    expect(clipUtf8('', 10)).toBe('');
    expect(clipUtf8('abc', 0)).toBe('');
    expect(clipUtf8('aé中', 3)).toBe('aé');
    expect(clipUtf8('aé中', 4)).toBe('aé');
    expect(clipUtf8('aé中', 5)).toBe('aé');
    const huge = 'x'.repeat(600);
    const clipped = clipUtf8(huge);
    expect(new TextEncoder().encode(clipped).length).toBe(512);
    expect(clipped).toHaveLength(512);
    const emoji = '😀'.repeat(200);
    expect(Array.from(clipUtf8(emoji)).every((char) => char === '😀')).toBe(true);
    expect(new TextEncoder().encode(clipUtf8(emoji)).length).toBeLessThanOrEqual(512);
    const encoded = JSON.parse(encodeIme(huge, generationsOf(1, 2, 3, 4, 5))) as {
      t: string;
      text: string;
      screen_id: number;
      topology_gen: number;
      viewport_gen: number;
      layout_gen: number;
      state_epoch: number;
    };
    expect(encoded).toMatchObject({
      t: 'ime',
      screen_id: 1,
      topology_gen: 2,
      viewport_gen: 3,
      layout_gen: 4,
      state_epoch: 5,
    });
    expect(encoded.text).toHaveLength(512);
  });

  it('decodes resource frames, CSS colours and UTF-8 defensively', () => {
    const bytes = new Uint8Array([0x78, 0x56, 0x34, 0x12, 0xaa, 0xbb]);
    expect(decodeResourceFrame(bytes)).toEqual({ hash: 0x1234_5678, bytes: new Uint8Array([0xaa, 0xbb]) });
    expect(decodeResourceFrame(bytes.subarray(0, 4))).toEqual({ hash: 0x1234_5678, bytes: new Uint8Array() });
    expect(decodeResourceFrame(bytes.subarray(0, 3))).toBeNull();
    expect(decodeResourceFrame(new Uint8Array())).toBeNull();
    expect(argbToCss(0xff00_0080)).toBe('rgba(0, 0, 128, 1.000)');
    expect(argbToCss(0x80ff_8000)).toBe('rgba(255, 128, 0, 0.502)');
    expect(argbToCss(-1)).toBe('rgba(255, 255, 255, 1.000)');
    expect(decodeUtf8(new TextEncoder().encode('héllo'))).toBe('héllo');
    expect(decodeUtf8(new Uint8Array([0xff, 0xfe]))).toBe('\ufffd\ufffd');
  });

  it('maps scaled browser coordinates to clamped device pixels', () => {
    const rect = { left: 100, top: 50, width: 640, height: 480 };
    expect(toDevicePoint(100, 50, rect, 320, 240)).toEqual({ x: 0, y: 0 });
    expect(toDevicePoint(420, 290, rect, 320, 240)).toEqual({ x: 160, y: 120 });
    expect(toDevicePoint(741, 531, rect, 320, 240)).toEqual({ x: 319, y: 239 });
    expect(toDevicePoint(20, 10, rect, 320, 240)).toEqual({ x: 0, y: 0 });
    expect(toDevicePoint(50, 50, { left: 0, top: 0, width: 0, height: 0 }, 320, 240)).toEqual({
      x: 50,
      y: 50,
    });
    expect(remoteWsEndpoint('https://vanling.local/', 'semantic')).toBe(
      'wss://vanling.local/ws/semantic',
    );
  });

  it('builds manual popup URLs and uses Window Management only as an enhancement', async () => {
    const location = {
      origin: 'https://vanling.local',
      pathname: '/',
      search: '?x=1',
    };
    expect(remoteWindowUrl('dev/1', 'scene', location)).toBe(
      'https://vanling.local/?x=1#/device/dev%2F1/scene',
    );
    expect(remoteWindowFeatures(undefined)).toBe('popup=yes');
    expect(remoteWindowFeatures({ availWidth: 100, availHeight: 2_000 })).toBe(
      'popup=yes,width=360,height=960,left=0,top=0',
    );
    expect(
      remoteWindowFeatures({ availWidth: 1_280, availHeight: 800, availLeft: -10, availTop: 5 }),
    ).toBe('popup=yes,width=1280,height=800,left=-10,top=5');

    const target = { fake: true } as unknown as Window;
    const open = vi.fn(() => target);
    const getScreenDetails = vi.fn(async () => ({
      currentScreen: { availWidth: 1_024, availHeight: 768, availLeft: 4, availTop: 8 },
    }));
    vi.stubGlobal('window', { ...window, location: window.location, open, getScreenDetails });
    await expect(openRemoteWindow('dev', 'mirror')).resolves.toBe(target);
    expect(open).toHaveBeenCalledWith(
      expect.stringContaining('#/device/dev/mirror'),
      '_blank',
      'popup=yes,width=1024,height=768,left=4,top=8',
    );

    open.mockClear();
    getScreenDetails.mockRejectedValueOnce(new Error('denied'));
    await expect(openRemoteWindow('dev', 'scene')).resolves.toBe(target);
    expect(open).toHaveBeenCalledWith(
      expect.stringContaining('#/device/dev/scene'),
      '_blank',
      'noopener',
    );
  });
});
