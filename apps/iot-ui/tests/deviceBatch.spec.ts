import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { applyBatch, batchSendAction } from '../src/deviceBatch';
import type { DeviceEntry } from '../src/devices';
import type { DeviceSnapshot } from '../src/session';
import type { DeviceState } from '../src/schemas';
import { info, makeEntry, state } from './fixtures';

const host = vi.hoisted(() => ({
  sessions: new Map<string, unknown>(),
  controllers: new Map<
    string,
    { getSnapshot: () => { id: string }; stopAllTasks: ReturnType<typeof vi.fn> }
  >(),
  tasks: new Map<string, string[]>(),
}));

vi.mock('../src/hub', () => ({
  sessionFor: (entry: DeviceEntry) => host.sessions.get(entry.id),
}));

vi.mock('../src/mediaController', () => ({
  mediaControllerFor: (session: { id: string }) => host.controllers.get(session.id),
  activeMediaTasks: (media: unknown, source: unknown) =>
    source ? (host.tasks.get((media as { id: string }).id) ?? []) : [],
}));

interface FakeSession {
  id: string;
  snapshot: Partial<DeviceSnapshot>;
  sendAction: ReturnType<typeof vi.fn>;
  getSnapshot: () => Partial<DeviceSnapshot>;
  getEntry: () => DeviceEntry;
}

const entryA = makeEntry({ label: 'Alpha', addedAt: 1 });
const entryB = makeEntry({
  mac: '11:22:33:44:55:66',
  label: 'Beta',
  addedAt: 2,
});

function openSnapshot(overrides: Partial<DeviceSnapshot> = {}): Partial<DeviceSnapshot> {
  return { status: 'open', device: info, state, ...overrides };
}

function install(entry: DeviceEntry, snapshot: Partial<DeviceSnapshot>, ok = true): FakeSession {
  const session: FakeSession = {
    id: entry.id,
    snapshot,
    sendAction: vi.fn(() => ok),
    getSnapshot() {
      return this.snapshot;
    },
    getEntry() {
      return entry;
    },
  };
  const controller = {
    id: entry.id,
    getSnapshot: () => ({ id: entry.id }),
    stopAllTasks: vi.fn(() => 'stopped'),
  };
  host.sessions.set(entry.id, session);
  host.controllers.set(entry.id, controller);
  host.tasks.set(entry.id, []);
  return session;
}

beforeEach(() => {
  host.sessions.clear();
  host.controllers.clear();
  host.tasks.clear();
});

afterEach(() => {
  vi.clearAllMocks();
});

describe('device batch actions', () => {
  it('reports offline devices and unsupported playback without sending', () => {
    const offline = install(entryA, { status: 'connecting', device: null, state: null });
    const unsupported = install(entryB, openSnapshot({ state: { ...state, backed: 1 } }));

    expect(applyBatch([entryA, entryB], 'mute')).toEqual({
      [entryA.id]: 'offline',
      [entryB.id]: 'unsupported',
    });
    expect(offline.sendAction).not.toHaveBeenCalled();
    expect(unsupported.sendAction).not.toHaveBeenCalled();
  });

  it('sends mute and reports send failure', () => {
    const ok = install(entryA, openSnapshot());
    const failed = install(entryB, openSnapshot(), false);

    expect(applyBatch([entryA, entryB], 'unmute')).toEqual({
      [entryA.id]: 'sent',
      [entryB.id]: 'failed',
    });
    expect(ok.sendAction).toHaveBeenCalledWith({ op: 'playback', action: 'mute', muted: false });
    expect(failed.sendAction).toHaveBeenCalledWith({
      op: 'playback',
      action: 'mute',
      muted: false,
    });
  });

  it('sends all light actions for supported devices', () => {
    const session = install(entryA, openSnapshot());
    const result = applyBatch([entryA], 'lightsOff');
    expect(result).toEqual({ [entryA.id]: 'sent' });
    expect(session.sendAction).toHaveBeenCalled();
  });

  it('stops tasks only when active tasks exist', () => {
    install(entryA, openSnapshot());
    host.tasks.set(entryA.id, ['listen']);
    const idle = install(entryB, openSnapshot());

    expect(applyBatch([entryA, entryB], 'stop')).toEqual({
      [entryA.id]: 'stopped',
      [entryB.id]: 'none',
    });
    expect(host.controllers.get(entryA.id)?.stopAllTasks).toHaveBeenCalled();
    expect(host.controllers.get(entryB.id)?.stopAllTasks).not.toHaveBeenCalled();
    expect(idle.sendAction).not.toHaveBeenCalled();
  });

  it('reports a failed stop when the controller could not send releases', () => {
    const session = install(entryA, openSnapshot());
    host.tasks.set(entryA.id, ['listen']);
    host.controllers.get(entryA.id)!.stopAllTasks.mockReturnValue('failed');

    expect(applyBatch([entryA], 'stop')).toEqual({ [entryA.id]: 'failed' });
    expect(session.sendAction).not.toHaveBeenCalled();
  });

  it('does not treat a loaded but stopped file as an active task', () => {
    install(entryA, openSnapshot());
    const controller = host.controllers.get(entryA.id)!;
    controller.getSnapshot = () => ({
      id: entryA.id,
      fileName: 'demo.wav',
      filePlaying: false,
      filePreparing: false,
      filePosition: 0,
      fileTotal: 120_000,
      file: new Blob(['x']),
    } as { id: string });

    expect(applyBatch([entryA], 'stop')).toEqual({ [entryA.id]: 'none' });
    expect(controller.stopAllTasks).not.toHaveBeenCalled();
  });

  it('converts batch server stops to timed pause for headless boards', () => {
    const screen = install(entryA, openSnapshot());
    const headless = install(
      entryB,
      openSnapshot({ state: { ...state, roles: [0, 0] as DeviceState['roles'] } }),
    );

    expect(
      batchSendAction([entryA, entryB], 'server', { op: 'web', action: 'stop' }),
    ).toEqual({ [entryA.id]: 'sent', [entryB.id]: 'sent' });
    expect(screen.sendAction).toHaveBeenCalledWith({ op: 'web', action: 'stop' });
    expect(headless.sendAction).toHaveBeenCalledWith({ op: 'web', action: 'pause' });
  });

  it('skips devices without a server capability', () => {
    const missing = install(
      entryA,
      openSnapshot({ state: { ...state, server: undefined } }),
    );

    expect(batchSendAction([entryA], 'server', { op: 'web', action: 'serve' })).toEqual({
      [entryA.id]: 'unsupported',
    });
    expect(missing.sendAction).not.toHaveBeenCalled();
  });
});
