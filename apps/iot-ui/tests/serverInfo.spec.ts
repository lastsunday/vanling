import { describe, expect, it } from 'vitest';
import {
  canHoldServerStop,
  certDownloadUrl,
  effectiveServerUrl,
  preferredServerStopMode,
  SERVER_PAUSE_SECONDS,
  nextServerPauseDeadline,
  serverPauseCountdown,
  serverPorts,
  serverServeAction,
  serverStopAction,
  serverWebConfigAction,
  toggleServerListener,
} from '../src/serverInfo';
import { state } from './fixtures';
import type { DeviceState, ServerState } from '../src/schemas';

const base: ServerState = {
  serving: true,
  resumeIn: 0,
  http: true,
  https: true,
  redirect: false,
  tls: true,
};

describe('server info helpers', () => {
  it('names the effective listener ports', () => {
    expect(serverPorts(base)).toBe('80/443');
    expect(serverPorts({ ...base, https: false })).toBe('80');
    expect(serverPorts({ ...base, http: false })).toBe('443');
    expect(serverPorts({ ...base, http: false, https: false })).toBe('—');
  });

  it('chooses the scheme from the enabled listeners and redirect flag', () => {
    expect(effectiveServerUrl('http://192.168.1.20', base)).toBe('http://192.168.1.20');
    expect(effectiveServerUrl('http://192.168.1.20', { ...base, redirect: true })).toBe(
      'https://192.168.1.20',
    );
    expect(effectiveServerUrl('https://192.168.1.20', { ...base, https: false })).toBe(
      'http://192.168.1.20',
    );
    expect(effectiveServerUrl('http://192.168.1.20:8080', base)).toBe(
      'http://192.168.1.20:8080',
    );
    expect(effectiveServerUrl('http://192.168.1.20', { ...base, serving: false })).toBeNull();
    expect(
      effectiveServerUrl('http://192.168.1.20', { ...base, http: false, https: false }),
    ).toBeNull();
    expect(certDownloadUrl('http://192.168.1.20', base)).toBe('http://192.168.1.20/ca.der');
    expect(certDownloadUrl('http://192.168.1.20', { ...base, tls: false })).toBeNull();
  });

  it('counts a paused server down against a deadline even after disconnect', () => {
    const paused = { ...base, serving: false, resumeIn: 42 };
    const now = 1_000_000;
    expect(serverPauseCountdown(paused, null, now)).toBe(42);
    expect(serverPauseCountdown(paused, now + 42_000, now)).toBe(42);
    expect(serverPauseCountdown(paused, now + 41_001, now)).toBe(42);
    expect(serverPauseCountdown(paused, now + 41_000, now)).toBe(41);
    expect(serverPauseCountdown(paused, now - 5, now)).toBe(0);
    expect(serverPauseCountdown(base, now + 42_000, now)).toBe(0);
    expect(serverPauseCountdown({ ...base, serving: false, resumeIn: 0 }, now + 42_000, now)).toBe(0);
    expect(serverPauseCountdown(null, now + 42_000, now)).toBe(0);
  });

  it('keeps a running deadline across syncs and clears it on resume', () => {
    const paused = { ...base, serving: false, resumeIn: 42 };
    const resumed = { ...base, serving: true, resumeIn: 0 };
    const now = 1_000_000;
    expect(nextServerPauseDeadline(paused, base, null, now)).toBe(now + 42_000);
    expect(nextServerPauseDeadline(paused, paused, now + 30_000, now)).toBe(now + 30_000);
    expect(nextServerPauseDeadline({ ...paused, resumeIn: 41 }, paused, now + 30_000, now)).toBe(
      now + 30_000,
    );
    expect(nextServerPauseDeadline({ ...paused, resumeIn: 60 }, paused, now + 30_000, now)).toBe(
      now + 60_000,
    );
    expect(nextServerPauseDeadline(paused, paused, now, now)).toBe(now + 42_000);
    expect(nextServerPauseDeadline(resumed, paused, now + 30_000, now)).toBeNull();
    expect(nextServerPauseDeadline({ ...paused, resumeIn: 0 }, paused, now + 30_000, now)).toBeNull();
    expect(nextServerPauseDeadline(null, paused, now + 30_000, now)).toBeNull();
  });

  it('keeps timed pause on headless boards and hold stop on screen boards', () => {
    expect(SERVER_PAUSE_SECONDS).toBe(60);
    expect(canHoldServerStop(state)).toBe(true);
    expect(preferredServerStopMode(state)).toBe('hold');
    expect(serverStopAction('hold')).toEqual({ op: 'web', action: 'stop' });
    expect(serverStopAction('pause')).toEqual({ op: 'web', action: 'pause' });
    expect(serverServeAction()).toEqual({ op: 'web', action: 'serve' });

    const headless = { ...state, roles: [0, 0] as DeviceState['roles'] };
    expect(canHoldServerStop(headless)).toBe(false);
    expect(preferredServerStopMode(headless)).toBe('pause');
  });

  it('builds listener configs and mirrors firmware toggle constraints', () => {
    expect(serverWebConfigAction(base)).toEqual({
      op: 'web',
      action: 'config',
      http: true,
      https: true,
      redirect: false,
    });
    expect(serverWebConfigAction({ ...base, redirect: true })).toMatchObject({ redirect: true });
    expect(toggleServerListener({ ...base, redirect: true }, 'http')).toEqual({
      http: false,
      https: true,
      redirect: false,
    });
    expect(toggleServerListener({ ...base, http: false, redirect: true }, 'http')).toEqual({
      http: true,
      https: true,
      redirect: true,
    });
    expect(toggleServerListener({ ...base, http: true, https: false }, 'http')).toBeNull();
    expect(toggleServerListener({ ...base, http: false }, 'https')).toBeNull();
    expect(toggleServerListener({ ...base, https: false }, 'https')).toEqual({
      http: true,
      https: true,
      redirect: false,
    });
    expect(toggleServerListener({ ...base, redirect: false }, 'redirect')).toEqual({
      ...base,
      redirect: true,
    });
    expect(toggleServerListener({ ...base, http: false }, 'redirect')).toBeNull();
  });
});
