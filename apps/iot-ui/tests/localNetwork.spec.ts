import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  addressSpaceOfHostname,
  localPermissionFor,
  watchLocalPermission,
  type LocalPermission,
} from '../src/localNetwork';

afterEach(() => {
  vi.unstubAllGlobals();
});

function fakePermissions(initial: 'granted' | 'prompt' | 'denied') {
  let listener: (() => void) | null = null;
  const status = {
    state: initial,
    addEventListener: vi.fn((type: string, callback: () => void) => {
      if (type === 'change') {
        listener = callback;
      }
    }),
    removeEventListener: vi.fn(() => {
      listener = null;
    }),
  };
  const query = vi.fn(async (_descriptor: { name: string }) => status as unknown as PermissionStatus);
  return {
    permissions: { query },
    status,
    query,
    change(next: 'granted' | 'prompt' | 'denied') {
      status.state = next;
      listener?.();
    },
  };
}

describe('local network address spaces', () => {
  it('classifies loopback, private/local and public hosts', () => {
    expect(addressSpaceOfHostname('localhost')).toBe('loopback');
    expect(addressSpaceOfHostname('dev.localhost')).toBe('loopback');
    expect(addressSpaceOfHostname('127.0.0.1')).toBe('loopback');
    expect(addressSpaceOfHostname('[::1]')).toBe('loopback');
    expect(addressSpaceOfHostname('10.0.0.5')).toBe('local');
    expect(addressSpaceOfHostname('172.16.0.1')).toBe('local');
    expect(addressSpaceOfHostname('172.31.255.254')).toBe('local');
    expect(addressSpaceOfHostname('192.168.1.20')).toBe('local');
    expect(addressSpaceOfHostname('169.254.10.1')).toBe('local');
    expect(addressSpaceOfHostname('vanling.local')).toBe('local');
    expect(addressSpaceOfHostname('fe80::1')).toBe('local');
    expect(addressSpaceOfHostname('fd12:3456::1')).toBe('local');
    expect(addressSpaceOfHostname('::ffff:192.168.1.20')).toBe('local');
    expect(addressSpaceOfHostname('172.32.0.1')).toBe('public');
    expect(addressSpaceOfHostname('8.8.8.8')).toBe('public');
    expect(addressSpaceOfHostname('example.com')).toBe('public');
  });

  it('asks for permission only when the page is more public than the device', () => {
    expect(localPermissionFor('https://example.com', 'http://192.168.1.20')).toBe(
      'local-network',
    );
    expect(localPermissionFor('https://example.com', 'http://127.0.0.1:8080')).toBe(
      'loopback-network',
    );
    expect(localPermissionFor('http://192.168.1.5', 'http://127.0.0.1')).toBe(
      'loopback-network',
    );
    expect(localPermissionFor('http://localhost:4201', 'http://192.168.1.20')).toBeNull();
    expect(localPermissionFor('http://192.168.1.5', 'http://192.168.1.20')).toBeNull();
    expect(localPermissionFor('https://example.com', 'https://example.com')).toBeNull();
  });
});

describe('local network permission queries', () => {
  it('queries only local-network / loopback-network and follows change events', async () => {
    const fake = fakePermissions('prompt');
    vi.stubGlobal('navigator', { permissions: fake.permissions });
    const states: LocalPermission[] = [];
    const watch = watchLocalPermission('local-network', (state) => states.push(state));

    await vi.waitFor(() => expect(states).toEqual(['prompt']));
    expect(fake.query).toHaveBeenCalledTimes(1);
    expect(fake.query.mock.calls[0]?.[0]).toEqual({ name: 'local-network' });
    expect(fake.query.mock.calls[0]?.[0]).not.toEqual({ name: 'local-network-access' });

    fake.change('granted');
    expect(states).toEqual(['prompt', 'granted']);
    watch.cancel();
    fake.change('denied');
    expect(states).toEqual(['prompt', 'granted']);
    expect(fake.status.removeEventListener).toHaveBeenCalled();
  });

  it('falls back to prompt without a permissions API or when the query throws', async () => {
    vi.stubGlobal('navigator', {});
    const missing: LocalPermission[] = [];
    watchLocalPermission('loopback-network', (state) => missing.push(state));
    expect(missing).toEqual(['prompt']);

    const rejecting = vi.fn(async () => {
      throw new TypeError('unknown permission');
    });
    vi.stubGlobal('navigator', { permissions: { query: rejecting } });
    const states: LocalPermission[] = [];
    watchLocalPermission('local-network', (state) => states.push(state));
    await vi.waitFor(() => expect(states).toEqual(['prompt']));
  });
});
