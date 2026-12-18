import type { DeviceEntry } from './devices';
import { disposeMediaController, disposeMediaControllers } from './mediaController';
import { DeviceSession } from './session';

const sessions = new Map<string, DeviceSession>();

/** Returns the one session per device address, reusing it across views and reconnects. */
export function sessionFor(entry: DeviceEntry): DeviceSession {
  let session = sessions.get(entry.address);
  if (!session) {
    session = new DeviceSession(entry);
    sessions.set(entry.address, session);
  } else {
    session.updateEntry(entry);
  }
  return session;
}

export function sessionForAddress(address: string): DeviceSession | undefined {
  return sessions.get(address);
}

export function hasSession(address: string): boolean {
  return sessions.has(address);
}

/** Keeps sessions aligned with the stored device list; removed devices close their socket. */
export function syncSessions(entries: readonly DeviceEntry[]): void {
  const wanted = new Set(entries.map((entry) => entry.address));
  for (const [address, session] of sessions) {
    if (!wanted.has(address)) {
      disposeMediaController(address);
      session.close();
      sessions.delete(address);
    }
  }
  for (const entry of entries) {
    sessionFor(entry);
  }
}

export function closeAllSessions(): void {
  disposeMediaControllers();
  for (const session of sessions.values()) {
    session.close();
  }
  sessions.clear();
}
