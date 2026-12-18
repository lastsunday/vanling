import { describe, expect, it } from 'vitest';
import { hostOrigin, isSameOrigin, normalizeAddress, wsEndpoint } from '../src/endpoint';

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

  it('recognises the hosting origin and ignores invalid addresses', () => {
    expect(hostOrigin()).toBe('http://localhost:3000');
    expect(isSameOrigin('localhost:3000')).toBe(true);
    expect(isSameOrigin('http://192.168.1.20')).toBe(false);
    expect(isSameOrigin('not a url')).toBe(false);
  });
});
