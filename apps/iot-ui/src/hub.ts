import type { DeviceEntry } from './devices';
import {
  disposeMediaController,
  disposeMediaControllers,
  forgetMediaPlaylist,
} from './mediaController';
import { DeviceSession } from './session';

const sessions = new Map<string, DeviceSession>();

/** Returns the one session per MAC-derived device id, reusing it across views and reconnects. */
export function sessionFor(entry: DeviceEntry): DeviceSession {
  let session = sessions.get(entry.id);
  if (!session) {
    session = new DeviceSession(entry);
    sessions.set(entry.id, session);
  } else {
    session.updateEntry(entry);
  }
  return session;
}

export function sessionForId(id: string): DeviceSession | undefined {
  return sessions.get(id);
}

export function hasSession(id: string): boolean {
  return sessions.has(id);
}

/** Keeps sessions aligned with the stored device list; removed devices close their socket and playlist. */
export function syncSessions(entries: readonly DeviceEntry[]): void {
  const wanted = new Set(entries.map((entry) => entry.id));
  for (const [id, session] of sessions) {
    if (!wanted.has(id)) {
      forgetMediaPlaylist(id);
      disposeMediaController(id);
      session.close();
      sessions.delete(id);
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
