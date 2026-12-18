/** Device addresses and the WebSocket endpoints derived from them share one canonical form. */

export function normalizeAddress(input: string): string {
  const trimmed = input.trim().replace(/\/+$/, '');
  if (!trimmed) {
    throw new Error('address is required');
  }
  const withScheme = /^[a-z][a-z0-9+.-]*:\/\//i.test(trimmed) ? trimmed : `http://${trimmed}`;
  let url: URL;
  try {
    url = new URL(withScheme);
  } catch {
    throw new Error('invalid address');
  }
  if (url.protocol === 'ws:') {
    url.protocol = 'http:';
  } else if (url.protocol === 'wss:') {
    url.protocol = 'https:';
  }
  if (url.protocol !== 'http:' && url.protocol !== 'https:') {
    throw new Error('only http(s) device addresses are supported');
  }
  if (!url.hostname) {
    throw new Error('invalid address');
  }
  return `${url.protocol}//${url.host}`;
}

export function wsEndpoint(address: string, lane: 'control' | 'video' = 'control'): string {
  const origin = new URL(normalizeAddress(address));
  const scheme = origin.protocol === 'https:' ? 'wss' : 'ws';
  return `${scheme}://${origin.host}/ws${lane === 'video' ? '/video' : ''}`;
}

export function isSameOrigin(address: string): boolean {
  if (typeof window === 'undefined') {
    return false;
  }
  try {
    return normalizeAddress(address) === normalizeAddress(window.location.origin);
  } catch {
    return false;
  }
}

export function hostOrigin(): string | null {
  if (typeof window === 'undefined' || !/^https?:$/.test(window.location.protocol)) {
    return null;
  }
  try {
    return normalizeAddress(window.location.origin);
  } catch {
    return null;
  }
}
