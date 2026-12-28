import { afterEach, describe, expect, it, vi } from 'vitest';
import { decodeUtf8 } from '../src/remoteProtocol';
import { toDevicePoint } from '../src/remoteImage';
import { openRemoteWindow, remoteWindowFeatures, remoteWindowUrl } from '../src/remoteWindow';
import { remoteWsEndpoint } from '../src/remoteProtocol';

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('remote client helpers', () => {
  it('decodes UTF-8 defensively', () => {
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
    expect(remoteWsEndpoint('https://vanling.local/', 'scene')).toBe(
      'wss://vanling.local/ws/scene',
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
