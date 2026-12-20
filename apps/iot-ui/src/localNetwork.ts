/** Local Network Access permission gating for pages reaching devices on private or loopback hosts. */

export type AddressSpace = 'public' | 'local' | 'loopback';
export type LocalPermissionName = 'local-network' | 'loopback-network';
export type LocalPermission = 'granted' | 'prompt' | 'denied';
export type LocalAccess = LocalPermission | 'requesting';

const PRIVACY: Record<AddressSpace, number> = { loopback: 0, local: 1, public: 2 };

function ipv4Octets(hostname: string): number[] | null {
  const parts = hostname.split('.');
  if (parts.length !== 4 || parts.some((part) => !/^\d{1,3}$/.test(part))) {
    return null;
  }
  const octets = parts.map(Number);
  return octets.every((octet) => octet >= 0 && octet <= 255) ? octets : null;
}

function ipv4Space(octets: readonly number[]): AddressSpace {
  const [a, b] = octets;
  if (a === 127) {
    return 'loopback';
  }
  if (
    a === 10 ||
    (a === 172 && b !== undefined && b >= 16 && b <= 31) ||
    (a === 192 && b === 168) ||
    (a === 169 && b === 254)
  ) {
    return 'local';
  }
  return 'public';
}

function ipv6Space(hostname: string): AddressSpace {
  const address = hostname.toLowerCase();
  if (address === '::1' || address === '0:0:0:0:0:0:0:1') {
    return 'loopback';
  }
  if (address.startsWith('::ffff:')) {
    const mapped = address.slice('::ffff:'.length);
    const octets = ipv4Octets(mapped);
    if (octets) {
      return ipv4Space(octets);
    }
  }
  if (address.startsWith('fc') || address.startsWith('fd')) {
    return 'local';
  }
  if (/^fe[89ab]/.test(address)) {
    return 'local';
  }
  return 'public';
}

/** Classifies a URL hostname into the browser's public, local (private/link-local/.local) or loopback space. */
export function addressSpaceOfHostname(hostname: string): AddressSpace {
  let host = hostname.trim().toLowerCase();
  if (host.startsWith('[') && host.endsWith(']')) {
    host = host.slice(1, -1);
  }
  host = host.replace(/\.+$/, '');
  if (!host) {
    return 'public';
  }
  if (host === 'localhost' || host.endsWith('.localhost')) {
    return 'loopback';
  }
  if (host.endsWith('.local')) {
    return 'local';
  }
  if (host.includes(':')) {
    return ipv6Space(host);
  }
  const octets = ipv4Octets(host);
  return octets ? ipv4Space(octets) : 'public';
}

export function addressSpaceOfOrigin(origin: string): AddressSpace {
  try {
    return addressSpaceOfHostname(new URL(origin).hostname);
  } catch {
    return 'public';
  }
}

/**
 * Which permission a page at `sourceOrigin` needs before reaching `targetAddress`,
 * or null when the source is not more public than the target.
 */
export function localPermissionFor(
  sourceOrigin: string,
  targetAddress: string,
): LocalPermissionName | null {
  let targetHost: string;
  try {
    targetHost = new URL(targetAddress).hostname;
  } catch {
    return null;
  }
  const target = addressSpaceOfHostname(targetHost);
  if (target === 'public') {
    return null;
  }
  const source = addressSpaceOfOrigin(sourceOrigin);
  if (PRIVACY[source] <= PRIVACY[target]) {
    return null;
  }
  return target === 'loopback' ? 'loopback-network' : 'local-network';
}

export interface LocalPermissionWatch {
  cancel(): void;
}

const BROWSER_STATE: Record<string, LocalPermission> = {
  granted: 'granted',
  denied: 'denied',
  prompt: 'prompt',
};

/**
 * Queries `local-network` / `loopback-network` and reports later permission changes.
 * An absent API, a rejected query or an unknown permission name falls back to `prompt`.
 */
export function watchLocalPermission(
  name: LocalPermissionName,
  onState: (state: LocalPermission) => void,
): LocalPermissionWatch {
  let cancelled = false;
  let status: PermissionStatus | null = null;
  const report = (raw: string) => {
    if (!cancelled) {
      onState(BROWSER_STATE[raw] ?? 'prompt');
    }
  };
  const handleChange = () => {
    if (status) {
      report(status.state);
    }
  };
  const permissions =
    typeof navigator !== 'undefined' ? navigator.permissions : undefined;
  if (!permissions || typeof permissions.query !== 'function') {
    report('prompt');
    return { cancel() {} };
  }
  try {
    const request = permissions.query({ name: name as PermissionName });
    Promise.resolve(request)
      .then((result) => {
        if (cancelled) {
          return;
        }
        status = result;
        report(result.state);
        result.addEventListener?.('change', handleChange);
      })
      .catch(() => report('prompt'));
  } catch {
    report('prompt');
  }
  return {
    cancel() {
      cancelled = true;
      status?.removeEventListener?.('change', handleChange);
    },
  };
}
