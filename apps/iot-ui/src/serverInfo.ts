import { normalizeAddress } from './endpoint';
import { ROLE_SCREEN, type Action, type DeviceState, type ServerState } from './schemas';

export const SERVER_PAUSE_SECONDS = 60;

export type ServerListener = 'http' | 'https' | 'redirect';
export type ServerWebConfig = Pick<ServerState, 'http' | 'https' | 'redirect'>;

export type ServerStopMode = 'pause' | 'hold';

/** Seconds left until a local pause deadline; zero once the pause expired. */
export function serverPauseCountdown(
  server: ServerState | null | undefined,
  pauseUntil: number | null | undefined,
  now: number,
): number {
  if (!server || server.serving || server.resumeIn <= 0) {
    return 0;
  }
  if (pauseUntil === null || pauseUntil === undefined) {
    return server.resumeIn;
  }
  return Math.max(0, Math.ceil((pauseUntil - now) / 1000));
}

/** Keeps an active client deadline across state diffs; a fresh report resets an expired one. */
export function nextServerPauseDeadline(
  server: ServerState | null | undefined,
  previous: ServerState | null | undefined,
  previousUntil: number | null | undefined,
  now: number,
): number | null {
  if (!server || server.serving || server.resumeIn <= 0) {
    return null;
  }
  const continuing =
    previous !== null &&
    previous !== undefined &&
    !previous.serving &&
    previous.resumeIn > 0 &&
    server.resumeIn <= previous.resumeIn &&
    previousUntil !== null &&
    previousUntil !== undefined &&
    previousUntil > now;
  return continuing ? previousUntil : now + server.resumeIn * 1000;
}

/** Only a board with a local screen can resume a server held stopped. */
export function canHoldServerStop(state: DeviceState): boolean {
  return state.roles.includes(ROLE_SCREEN);
}

export function preferredServerStopMode(state: DeviceState): ServerStopMode {
  return canHoldServerStop(state) ? 'hold' : 'pause';
}

export function serverStopAction(mode: ServerStopMode): Action {
  return { op: 'web', action: mode === 'hold' ? 'stop' : 'pause' };
}

export function serverServeAction(): Action {
  return { op: 'web', action: 'serve' };
}

export function serverWebConfigAction(web: ServerWebConfig): Action {
  return {
    op: 'web',
    action: 'config',
    http: web.http,
    https: web.https,
    redirect: web.redirect && web.http && web.https,
  };
}

/** Mirrors WebConfig::resolve so the panel never sends a configuration the firmware refuses. */
export function toggleServerListener(
  web: ServerWebConfig,
  listener: ServerListener,
): ServerWebConfig | null {
  if (listener === 'http') {
    if (web.http && !web.https) {
      return null;
    }
    const http = !web.http;
    return { http, https: web.https, redirect: web.redirect && http && web.https };
  }
  if (listener === 'https') {
    const https = !web.https;
    if (!https && !web.http) {
      return null;
    }
    const http = web.http || !https;
    return { http, https, redirect: web.redirect && http && https };
  }
  if (!web.http || !web.https) {
    return null;
  }
  return { ...web, redirect: !web.redirect };
}

/** Effective listener ports shown on the device footer and card. */
export function serverPorts(server: ServerState): string {
  if (server.http && server.https) {
    return '80/443';
  }
  if (server.http) {
    return '80';
  }
  if (server.https) {
    return '443';
  }
  return '—';
}

/** The first reachable URL for the device's configured listeners. */
export function effectiveServerUrl(
  address: string | null | undefined,
  server: ServerState,
): string | null {
  if (!address || !server.serving || (!server.http && !server.https)) {
    return null;
  }
  let url: URL;
  try {
    url = new URL(normalizeAddress(address));
  } catch {
    return null;
  }
  const secure = server.https && (!server.http || server.redirect);
  const protocol = secure ? 'https:' : 'http:';
  const port = url.port && url.port !== '80' && url.port !== '443' ? `:${url.port}` : '';
  return `${protocol}//${url.hostname}${port}`;
}

export function certDownloadUrl(
  address: string | null | undefined,
  server: ServerState,
): string | null {
  const base = effectiveServerUrl(address, server);
  return base && server.tls ? `${base}/ca.der` : null;
}
