import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  devDeviceAddress,
  displayHost,
  hostOrigin,
  hostProbeEnabled,
  isSameOrigin,
  normalizeAddress,
  wsEndpoint,
} from '../src/endpoint';

afterEach(() => {
  vi.unstubAllEnvs();
});

describe('device endpoints', () => {
  it('normalizes scheme-less, uppercase and trailing-slash addresses to an origin', () => {
    expect(normalizeAddress('192.168.1.20:8080/')).toBe('http://192.168.1.20:8080');
    expect(normalizeAddress('HTTP://Example.LOCAL/')).toBe('http://example.local');
    expect(normalizeAddress('https://vanling.local///')).toBe('https://vanling.local');
    expect(normalizeAddress('ws://192.168.1.20/ws')).toBe('http://192.168.1.20');
    expect(normalizeAddress('wss://vanling.local')).toBe('https://vanling.local');
  });

  it('rejects empty and non-http addresses', () => {
    expect(() => normalizeAddress('   ')).toThrow();
    expect(() => normalizeAddress('ftp://vanling.local')).toThrow();
  });

  it('builds control and video sockets from the device address, not the page', () => {
    expect(wsEndpoint('192.168.1.20')).toBe('ws://192.168.1.20/ws');
    expect(wsEndpoint('https://vanling.local/', 'video')).toBe('wss://vanling.local/ws/video');
  });

  it('prefers the first usable configured host over the live link address', () => {
    expect(displayHost(['https://192.168.1.20:8443/path', 'http://vanling.local'])).toBe(
      '192.168.1.20:8443',
    );
    expect(displayHost(['not a url'], '192.168.1.30')).toBe('192.168.1.30');
    expect(displayHost([], null)).toBe('—');
  });

  it('reads the dev-only VITE_DEVICE_ADDRESS as a normalized default address', () => {
    vi.stubEnv('VITE_DEVICE_ADDRESS', ' 192.168.1.20/ ');
    expect(devDeviceAddress()).toBe('http://192.168.1.20');
    vi.stubEnv('VITE_DEVICE_ADDRESS', 'ftp://bad');
    expect(devDeviceAddress()).toBe('');
    vi.stubEnv('VITE_DEVICE_ADDRESS', '');
    expect(devDeviceAddress()).toBe('');
  });

  it('recognises the hosting origin and ignores invalid addresses', () => {
    expect(hostOrigin()).toBe('http://localhost:3000');
    expect(isSameOrigin('localhost:3000')).toBe(true);
    expect(isSameOrigin('http://192.168.1.20')).toBe(false);
    expect(isSameOrigin('not a url')).toBe(false);
  });

  it('probes the same-origin host in dev only when VITE_WEB_SIM=1', () => {
    vi.stubEnv('VITE_WEB_SIM', '');
    expect(hostProbeEnabled()).toBe(false);
    vi.stubEnv('VITE_WEB_SIM', '0');
    expect(hostProbeEnabled()).toBe(false);
    vi.stubEnv('VITE_WEB_SIM', '1');
    expect(hostProbeEnabled()).toBe(true);
    vi.stubEnv('DEV', false);
    vi.stubEnv('VITE_WEB_SIM', '');
    expect(hostProbeEnabled()).toBe(true);
  });
});
