import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  createBatchMediaController,
  createBatchSender,
} from '../src/batchMedia';
import type { DeviceEntry } from '../src/devices';
import type { DeviceSnapshot } from '../src/session';
import { info, makeEntry, state } from './fixtures';

const host = vi.hoisted(() => ({
  sessions: new Map<string, unknown>(),
  controllers: new Map<string, unknown>(),
  tasks: new Map<string, string[]>(),
}));

vi.mock('../src/hub', () => ({
  sessionFor: (entry: DeviceEntry) => host.sessions.get(entry.id),
}));

vi.mock('../src/mediaController', () => ({
  mediaControllerFor: (session: { id: string }) => host.controllers.get(session.id),
  activeMediaTasks: (media: { id: string }, source: unknown) =>
    source ? (host.tasks.get(media.id) ?? []) : [],
}));

interface FakeSession {
  id: string;
  snapshot: Partial<DeviceSnapshot>;
  sendAction: ReturnType<typeof vi.fn>;
  sendMedia: ReturnType<typeof vi.fn>;
  subscribe: () => () => void;
  getSnapshot: () => Partial<DeviceSnapshot>;
  getEntry: () => DeviceEntry;
}

interface FakeController {
  id: string;
  subscribe: () => () => void;
  getSnapshot: () => { id: string; deviceRecording?: boolean };
  setDeviceVideo: ReturnType<typeof vi.fn>;
  setVideoTier: ReturnType<typeof vi.fn>;
  setListening: ReturnType<typeof vi.fn>;
  setTalking: ReturnType<typeof vi.fn>;
  setAudioConfig: ReturnType<typeof vi.fn>;
  setPlayVolume: ReturnType<typeof vi.fn>;
  startRecording: ReturnType<typeof vi.fn>;
  stopRecording: ReturnType<typeof vi.fn>;
  deleteRecording: ReturnType<typeof vi.fn>;
  refreshRecordings: ReturnType<typeof vi.fn>;
  playRecording: ReturnType<typeof vi.fn>;
  stopRecordingPlayback: ReturnType<typeof vi.fn>;
  stopFile: ReturnType<typeof vi.fn>;
  stopTask: ReturnType<typeof vi.fn>;
  stopAllTasks: ReturnType<typeof vi.fn>;
}

const entryA = makeEntry({ label: 'Alpha', addedAt: 1 });
const entryB = makeEntry({
  mac: '11:22:33:44:55:66',
  label: 'Beta',
  addedAt: 2,
});
const entryC = makeEntry({
  mac: '44:55:66:77:88:99',
  label: 'Gamma',
  addedAt: 3,
});
const richState = { ...state, backed: 63 };

function openSnapshot(overrides: Partial<DeviceSnapshot> = {}): Partial<DeviceSnapshot> {
  return { status: 'open', device: info, state, ...overrides };
}

function install(
  entry: DeviceEntry,
  snapshot: Partial<DeviceSnapshot>,
  options: { ok?: boolean; recording?: boolean } = {},
): { session: FakeSession; controller: FakeController } {
  const session: FakeSession = {
    id: entry.id,
    snapshot,
    sendAction: vi.fn(() => options.ok ?? true),
    sendMedia: vi.fn(() => options.ok ?? true),
    subscribe: () => () => {},
    getSnapshot() {
      return this.snapshot;
    },
    getEntry() {
      return entry;
    },
  };
  const controller: FakeController = {
    id: entry.id,
    subscribe: () => () => {},
    getSnapshot: () => ({ id: entry.id, deviceRecording: options.recording ?? false }),
    setDeviceVideo: vi.fn(),
    setVideoTier: vi.fn(),
    setListening: vi.fn(),
    setTalking: vi.fn(() => Promise.resolve()),
    setAudioConfig: vi.fn(),
    setPlayVolume: vi.fn(),
    startRecording: vi.fn(() => options.ok ?? true),
    stopRecording: vi.fn(() => options.ok ?? true),
    deleteRecording: vi.fn(() => options.ok ?? true),
    refreshRecordings: vi.fn(() => options.ok ?? true),
    playRecording: vi.fn(() => options.ok ?? true),
    stopRecordingPlayback: vi.fn(() => options.ok ?? true),
    stopFile: vi.fn(),
    stopTask: vi.fn(),
    stopAllTasks: vi.fn(() => 'stopped'),
  };
  host.sessions.set(entry.id, session);
  host.controllers.set(entry.id, controller);
  host.tasks.set(entry.id, []);
  return { session, controller };
}

function collector() {
  const reports: Array<{ id: string; feedback: string }> = [];
  return {
    reports,
    report: (id: string, feedback: string) => reports.push({ id, feedback }),
  };
}

beforeEach(() => {
  host.sessions.clear();
  host.controllers.clear();
  host.tasks.clear();
});

afterEach(() => {
  vi.clearAllMocks();
});

describe('batch media facade', () => {
  it('broadcasts sender actions and reports sent, unsupported, offline and failed results', () => {
    const ok = install(entryA, openSnapshot());
    const unsupported = install(entryB, openSnapshot({ state: { ...state, backed: 1 } }));
    const offline = install(entryC, openSnapshot({ status: 'connecting', device: null, state: null }));
    const failingEntry = makeEntry({
      mac: '22:33:44:55:66:77',
      label: 'Delta',
      addedAt: 4,
    });
    const failing = install(failingEntry, openSnapshot(), { ok: false });
    const { reports, report } = collector();
    const send = createBatchSender([entryA, entryB, entryC, failingEntry], 'playback', report);
    expect(send({ op: 'playback', action: 'play', sound: 'tap' })).toBe(true);
    expect(reports).toEqual([
      { id: entryA.id, feedback: 'sent' },
      { id: entryB.id, feedback: 'unsupported' },
      { id: entryC.id, feedback: 'offline' },
      { id: failingEntry.id, feedback: 'failed' },
    ]);
    expect(ok.session.sendAction).toHaveBeenCalledWith({
      op: 'playback',
      action: 'play',
      sound: 'tap',
    });
    expect(unsupported.session.sendAction).not.toHaveBeenCalled();
    expect(offline.session.sendAction).not.toHaveBeenCalled();
    expect(failing.session.sendAction).toHaveBeenCalled();
  });

  it('broadcasts media controls and parameter changes to eligible online controllers', () => {
    const supported = install(entryA, openSnapshot({ state: richState }));
    const unsupported = install(entryB, openSnapshot({ state: { ...state, backed: 1 } }));
    install(entryC, openSnapshot({ status: 'connecting', device: null, state: null }));
    const { reports, report } = collector();
    const base = host.controllers.get(entryA.id) as unknown as {
      deviceId: string;
      subscribe: () => () => void;
      getSnapshot: () => Record<string, unknown>;
      getSession: () => unknown;
      setError: ReturnType<typeof vi.fn>;
      bindCanvas: ReturnType<typeof vi.fn>;
    };
    base.getSnapshot = () => ({ connected: false });
    const facade = createBatchMediaController(
      base as never,
      [entryA, entryB, entryC],
      'playback',
      report,
    );

    expect(facade.getSnapshot().connected).toBe(true);
    facade.setDeviceVideo(true);
    expect(supported.controller.setDeviceVideo).toHaveBeenCalledWith(true);
    expect(unsupported.controller.setDeviceVideo).not.toHaveBeenCalled();
    expect(reports).toEqual([
      { id: entryA.id, feedback: 'sent' },
      { id: entryB.id, feedback: 'unsupported' },
      { id: entryC.id, feedback: 'offline' },
    ]);

    reports.length = 0;
    facade.setVideoTier('high');
    facade.setListening(true);
    facade.setPlayVolume(45);
    expect(supported.controller.setVideoTier).toHaveBeenCalledWith('high');
    expect(supported.controller.setListening).toHaveBeenCalledWith(true);
    expect(supported.controller.setPlayVolume).toHaveBeenCalledWith(45);
    expect(reports.filter((item) => item.id === entryA.id && item.feedback === 'sent')).toHaveLength(3);
    expect(reports.filter((item) => item.id === entryB.id)).toHaveLength(3);
    expect(reports.filter((item) => item.id === entryC.id)).toHaveLength(3);

    reports.length = 0;
    expect(facade.startRecording()).toBe(true);
    expect(supported.controller.startRecording).toHaveBeenCalled();
    expect(unsupported.controller.startRecording).not.toHaveBeenCalled();
    expect(reports).toEqual([
      { id: entryA.id, feedback: 'sent' },
      { id: entryB.id, feedback: 'unsupported' },
      { id: entryC.id, feedback: 'offline' },
    ]);

    reports.length = 0;
    expect(facade.deleteRecording(7)).toBe(true);
    expect(supported.controller.deleteRecording).toHaveBeenCalledWith(7);
  });

  it('reports failed results from controller methods and keeps local-only operations off', () => {
    const failing = install(entryA, openSnapshot({ state: richState }), { ok: false });
    const { reports, report } = collector();
    const base = host.controllers.get(entryA.id) as unknown as {
      deviceId: string;
      subscribe: () => () => void;
      getSnapshot: () => Record<string, unknown>;
      getSession: () => unknown;
      setError: ReturnType<typeof vi.fn>;
      bindCanvas: ReturnType<typeof vi.fn>;
    };
    base.getSnapshot = () => ({ id: entryA.id, connected: false });
    const facade = createBatchMediaController(
      base as never,
      [entryA],
      'audio',
      report,
    );
    expect(facade.startRecording()).toBe(false);
    expect(reports).toEqual([{ id: entryA.id, feedback: 'failed' }]);
    expect(facade.startCameraRecording()).toBe(false);
    expect(facade.playRecordingLocal(1)).toBe(false);
    expect(facade.downloadRecording(1)).toBe(false);
    expect(facade.addFiles(null)).toEqual({ added: 0, ignored: 0 });
    expect(failing.controller.startRecording).toHaveBeenCalled();
  });

  it('stops batch tasks through the shared stop batch semantics', () => {
    install(entryA, openSnapshot({ state: richState }));
    host.tasks.set(entryA.id, ['listen']);
    const idle = install(entryB, openSnapshot({ state: richState }));
    const base = host.controllers.get(entryA.id) as unknown as {
      deviceId: string;
      subscribe: () => () => void;
      getSnapshot: () => Record<string, unknown>;
      getSession: () => unknown;
      setError: ReturnType<typeof vi.fn>;
      bindCanvas: ReturnType<typeof vi.fn>;
    };
    const controllerA = base as unknown as FakeController;
    const original = host.controllers.get(entryA.id);
    host.controllers.set(entryA.id, {
      ...controllerA,
      id: entryA.id,
      subscribe: controllerA.subscribe,
      getSnapshot: () => ({ id: entryA.id, connected: false }),
    });
    const reports: Array<{ id: string; feedback: string }> = [];
    const facade = createBatchMediaController(
      base as never,
      [entryA, entryB],
      'audio',
      (id, feedback) => reports.push({ id, feedback }),
    );
    host.controllers.set(entryA.id, original);
    facade.stopAllTasks();
    expect(controllerA.stopAllTasks).toHaveBeenCalled();
    expect(idle.controller.stopAllTasks).not.toHaveBeenCalled();
    expect(reports).toEqual([
      { id: entryA.id, feedback: 'stopped' },
      { id: entryB.id, feedback: 'none' },
    ]);
    expect(facade.getSnapshot().connected).toBe(true);
  });
});
