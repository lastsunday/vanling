import { afterEach, describe, expect, it, vi } from 'vitest';
import { decodeUtf8 } from '../src/remoteProtocol';
import { toDevicePoint } from '../src/remoteImage';
import {
  openRemoteWindow,
  parseRemoteWindowHash,
  remoteWindowFeatures,
  remoteWindowUrl,
} from '../src/remoteWindow';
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

  it('builds standalone remote window URLs and parses remote hashes', () => {
    const location = {
      origin: 'https://vanling.local',
      pathname: '/',
      search: '?x=1',
    };
    expect(remoteWindowUrl('dev/1', 'scene', location)).toBe(
      'https://vanling.local/?x=1#/remote/dev%2F1/scene',
    );
    expect(parseRemoteWindowHash('#/remote/dev%2F1/mirror')).toEqual({
      entryId: 'dev/1',
      form: 'mirror',
    });
    expect(parseRemoteWindowHash('#/remote/dev')).toBeNull();
    expect(parseRemoteWindowHash('#/remote/dev/overview')).toBeNull();
    expect(parseRemoteWindowHash('#/device/dev/mirror')).toBeNull();
  });

  it('sizes and centers the remote popup for a 4:3 screen and keeps it aspect-aware', () => {
    expect(remoteWindowFeatures(undefined)).toBe('popup=yes');
    expect(remoteWindowFeatures({ availWidth: 100, availHeight: 2_000 })).toBe(
      'popup=yes,width=360,height=366,left=0,top=817',
    );
    expect(
      remoteWindowFeatures({ availWidth: 1_280, availHeight: 800, availLeft: -10, availTop: 5 }),
    ).toBe('popup=yes,width=874,height=752,left=193,top=29');
  });

  it('opens synchronously, reports blocked popups and applies placement as an enhancement', async () => {
    const location = {
      origin: 'https://vanling.local',
      pathname: '/',
      search: '?x=1',
    };
    const target = {
      fake: true,
      resizeTo: vi.fn(),
      moveTo: vi.fn(),
    } as unknown as Window;
    const open = vi.fn<() => Window | null>(() => target);
    const getScreenDetails = vi.fn(async () => ({
      currentScreen: { availWidth: 1_024, availHeight: 768, availLeft: 4, availTop: 8 },
    }));
    vi.stubGlobal('window', {
      ...window,
      location,
      screen: { availWidth: 1_280, availHeight: 800, availLeft: 0, availTop: 0 },
      open,
      getScreenDetails,
    });

    const result = openRemoteWindow('dev', 'mirror');
    expect(result).toEqual({
      opened: true,
      url: 'https://vanling.local/?x=1#/remote/dev/mirror',
    });
    expect(open).toHaveBeenCalledWith(
      'https://vanling.local/?x=1#/remote/dev/mirror',
      '_blank',
      'popup=yes,width=874,height=752,left=203,top=24',
    );
    await Promise.resolve();
    await Promise.resolve();
    expect(target.resizeTo).toHaveBeenCalledWith(832, 720);
    expect(target.moveTo).toHaveBeenCalledWith(100, 32);

    open.mockReturnValueOnce(null);
    expect(openRemoteWindow('dev', 'scene')).toEqual({
      opened: false,
      url: 'https://vanling.local/?x=1#/remote/dev/scene',
    });

    getScreenDetails.mockRejectedValueOnce(new Error('denied'));
    open.mockReturnValueOnce(target);
    expect(openRemoteWindow('dev', 'scene').opened).toBe(true);
  });
});
