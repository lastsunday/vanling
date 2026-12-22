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

/** Stable host (with port) from the first usable configured address, else the live link address. */
export function displayHost(addresses: readonly string[], fallback?: string | null): string {
  for (const address of addresses) {
    try {
      return new URL(normalizeAddress(address)).host;
    } catch {
      // Try the next configured endpoint.
    }
  }
  const live = fallback?.trim();
  return live ? live : '—';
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

/**
 * Dev-server default address from `VITE_DEVICE_ADDRESS`; only read in Vite's DEV mode.
 * The key is still entered in the UI and never comes from the environment.
 */
export function devDeviceAddress(): string {
  if (!import.meta.env.DEV) {
    return '';
  }
  const raw = import.meta.env.VITE_DEVICE_ADDRESS;
  if (typeof raw !== 'string' || !raw.trim()) {
    return '';
  }
  try {
    return normalizeAddress(raw);
  } catch {
    return '';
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

/**
 * Whether to probe the same-origin `/api/v1/hello` at boot.
 * A production page is served by its device; the dev server only proxies `/api` to `web-sim`
 * when explicitly enabled, so real-device debugging never falls onto an unused proxy.
 */
export function hostProbeEnabled(): boolean {
  if (!import.meta.env.DEV) {
    return true;
  }
  return import.meta.env.VITE_WEB_SIM === '1';
}
