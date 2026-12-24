import type { ActionSender } from './action';
import { hasCapability, type CapabilityId } from './capabilities';
import {
  batchSendAction,
  stopBatchTasks,
  type BatchAction,
} from './deviceBatch';
import type { ActionFeedback } from './deviceActions';
import type { DeviceEntry } from './devices';
import { sessionFor } from './hub';
import {
  mediaControllerFor,
  type MediaController,
  type MediaSnapshot,
  type MediaTask,
} from './mediaController';
import type { DeviceSession } from './session';

export type BatchFeedbackReporter = (id: string, feedback: ActionFeedback) => void;

function reportAll(
  feedback: Record<string, ActionFeedback>,
  report: BatchFeedbackReporter,
): boolean {
  let ok = false;
  for (const [id, message] of Object.entries(feedback)) {
    report(id, message);
    if (message === 'sent' || message === 'stopped') {
      ok = true;
    }
  }
  return ok;
}

/** Sends an action to every supported online target and reports each result. */
export function createBatchSender(
  entries: readonly DeviceEntry[],
  capability: CapabilityId,
  report: BatchFeedbackReporter,
): ActionSender {
  return (action) => reportAll(batchSendAction(entries, capability, action), report);
}

type TargetResult = boolean | void | Promise<boolean | void>;

function withTargets(
  entries: readonly DeviceEntry[],
  capability: CapabilityId,
  run: (controller: MediaController) => TargetResult,
  report: BatchFeedbackReporter,
): boolean {
  const feedback: Record<string, ActionFeedback> = {};
  for (const entry of entries) {
    const session = sessionFor(entry);
    const snapshot = session.getSnapshot();
    const state = snapshot.state;
    if (snapshot.status !== 'open' || !state) {
      feedback[entry.id] = 'offline';
      continue;
    }
    if (!hasCapability(state, capability)) {
      feedback[entry.id] = 'unsupported';
      continue;
    }
    try {
      const result = run(mediaControllerFor(session));
      if (result && typeof (result as Promise<unknown>).then === 'function') {
        feedback[entry.id] = 'sent';
        void (result as Promise<unknown>).then(
          (value) => {
            if (value === false) {
              report(entry.id, 'failed');
            }
          },
          () => report(entry.id, 'failed'),
        );
      } else {
        feedback[entry.id] = result === false ? 'failed' : 'sent';
      }
    } catch {
      feedback[entry.id] = 'failed';
    }
  }
  return reportAll(feedback, report);
}

function broadcastVolume(
  entries: readonly DeviceEntry[],
  volume: number,
  report: BatchFeedbackReporter,
): void {
  const feedback: Record<string, ActionFeedback> = {};
  for (const entry of entries) {
    const session = sessionFor(entry);
    const snapshot = session.getSnapshot();
    const state = snapshot.state;
    if (snapshot.status !== 'open' || !state) {
      feedback[entry.id] = 'offline';
      continue;
    }
    if (!hasCapability(state, 'playback')) {
      feedback[entry.id] = 'unsupported';
      continue;
    }
    try {
      const sendMedia = (session as DeviceSession & {
        sendMedia?: (options: { volume: number }) => boolean;
      }).sendMedia;
      feedback[entry.id] =
        typeof sendMedia === 'function' && sendMedia.call(session, { volume })
          ? 'sent'
          : 'failed';
    } catch {
      feedback[entry.id] = 'failed';
    }
  }
  reportAll(feedback, report);
}

function capabilityForTask(task: MediaTask): CapabilityId {
  if (task === 'deviceVideo' || task === 'remote') {
    return 'camera';
  }
  if (
    task === 'recording' ||
    task === 'deviceRecording' ||
    task === 'deviceRecordingPlayback' ||
    task === 'localRecordingPlayback'
  ) {
    return 'recording';
  }
  if (task === 'lamp') {
    return 'lamp';
  }
  if (task === 'glow' || task === 'backlight') {
    return 'screen';
  }
  if (task === 'file' || task === 'playback') {
    return 'playback';
  }
  return 'audio';
}

/** Adapts one representative media controller so reused panels broadcast to selected devices. */
export function createBatchMediaController(
  base: MediaController,
  entries: readonly DeviceEntry[],
  capability: CapabilityId,
  report: BatchFeedbackReporter,
): MediaController {
  const noop = () => undefined;
  const sendable = () =>
    entries.some((entry) => {
      const snapshot = sessionFor(entry).getSnapshot();
      return (
        snapshot.status === 'open' &&
        snapshot.state !== null &&
        hasCapability(snapshot.state, capability)
      );
    });
  const batchSession = {
    sendAction: createBatchSender(entries, capability, report),
    sendMedia: (options: Record<string, unknown>) => {
      let ok = false;
      for (const entry of entries) {
        const session = sessionFor(entry);
        const snapshot = session.getSnapshot();
        const state = snapshot.state;
        if (snapshot.status !== 'open' || !state) {
          report(entry.id, 'offline');
          continue;
        }
        if (!hasCapability(state, capability)) {
          report(entry.id, 'unsupported');
          continue;
        }
        const sendMedia = (session as DeviceSession & {
          sendMedia?: (payload: Record<string, unknown>) => boolean;
        }).sendMedia;
        const sent =
          typeof sendMedia === 'function' && sendMedia.call(session, options);
        report(entry.id, sent ? 'sent' : 'failed');
        ok = ok || sent;
      }
      return ok;
    },
  } as unknown as DeviceSession;
  const subscribe = (listener: () => void) => {
    const unsubs = new Set<() => void>();
    const add = (off: (() => void) | undefined) => {
      if (typeof off === 'function') {
        unsubs.add(off);
      }
    };
    add(base.subscribe(listener));
    for (const entry of entries) {
      const session = sessionFor(entry);
      if (typeof session.subscribe === 'function') {
        add(session.subscribe(listener));
      }
      const controller = mediaControllerFor(session);
      if (typeof controller.subscribe === 'function') {
        add(controller.subscribe(listener));
      }
    }
    return () => {
      for (const off of unsubs) {
        off();
      }
    };
  };
  type RecordingFormat = Parameters<MediaController['downloadRecording']>[1];
  const facade = {
    deviceId: base.deviceId,
    subscribe,
    getSnapshot: (): MediaSnapshot => {
      const snapshot = base.getSnapshot();
      if (snapshot.connected || !sendable()) {
        return snapshot;
      }
      return { ...snapshot, connected: true };
    },
    getSession: () => batchSession,
    bindCanvas: (node: HTMLCanvasElement | null) => base.bindCanvas(node),
    bindPreview: noop,
    setError: (message: string | null) => base.setError(message),
    readSpectrum: () => [],
    getSessionEntry: () => base.getSession().getEntry(),
    setDeviceVolume: (volume: number) =>
      broadcastVolume(entries, volume, report),
    setRemote: noop,
    setDeviceVideo: (next: boolean) => {
      withTargets(
        entries,
        'camera',
        (controller) => controller.setDeviceVideo(next),
        report,
      );
    },
    setVideoTier: (next: Parameters<MediaController['setVideoTier']>[0]) => {
      withTargets(
        entries,
        'camera',
        (controller) => controller.setVideoTier(next),
        report,
      );
    },
    setRemoteTier: noop,
    setCameraSettings: (patch: Parameters<MediaController['setCameraSettings']>[0]) => {
      withTargets(
        entries,
        'camera',
        (controller) => controller.setCameraSettings(patch),
        report,
      );
    },
    setRemoteSettings: noop,
    setListening: (next: boolean) => {
      withTargets(
        entries,
        'audio',
        (controller) => controller.setListening(next),
        report,
      );
    },
    setTalking: (next: boolean) => {
      withTargets(
        entries,
        'audio',
        (controller) => controller.setTalking(next),
        report,
      );
    },
    setAudioConfig: (config: Parameters<MediaController['setAudioConfig']>[0]) => {
      withTargets(
        entries,
        'audio',
        (controller) => controller.setAudioConfig(config),
        report,
      );
    },
    setPlayVolume: (percent: number) => {
      withTargets(
        entries,
        'audio',
        (controller) => controller.setPlayVolume(percent),
        report,
      );
    },
    setPlayMode: noop,
    setCapture: (next: boolean) => {
      withTargets(
        entries,
        'recording',
        (controller) => controller.setCapture(next),
        report,
      );
    },
    stopCapture: () => {
      withTargets(
        entries,
        'recording',
        (controller) => controller.stopCapture(),
        report,
      );
    },
    startRecording: () =>
      withTargets(
        entries,
        'recording',
        (controller) => controller.startRecording(),
        report,
      ),
    stopRecording: () =>
      withTargets(
        entries,
        'recording',
        (controller) => controller.stopRecording(),
        report,
      ),
    toggleRecording: () =>
      withTargets(
        entries,
        'recording',
        (controller) =>
          controller.getSnapshot().deviceRecording
            ? controller.stopRecording()
            : controller.startRecording(),
        report,
      ),
    startCameraRecording: () => false,
    stopCameraRecording: noop,
    downloadCameraClip: noop,
    refreshRecordings: () =>
      withTargets(
        entries,
        'recording',
        (controller) => controller.refreshRecordings(),
        report,
      ),
    playRecording: (id: number) =>
      withTargets(
        entries,
        'recording',
        (controller) => controller.playRecording(id),
        report,
      ),
    stopRecordingPlayback: () =>
      withTargets(
        entries,
        'recording',
        (controller) => controller.stopRecordingPlayback(),
        report,
      ),
    playRecordingLocal: () => false,
    stopRecordingLocalPlayback: noop,
    deleteRecording: (id: number) =>
      withTargets(
        entries,
        'recording',
        (controller) => controller.deleteRecording(id),
        report,
      ),
    downloadRecording: (
      _id: number,
      _format?: RecordingFormat,
    ) => false,
    clearDownloadedRecording: noop,
    addFiles: () => ({ added: 0, ignored: 0 }),
    addPickedSelection: () => ({ added: 0, ignored: 0 }),
    authorizeTrack: async () => false,
    canStepTrack: () => false,
    stepTrack: noop,
    playTrack: noop,
    selectTrack: noop,
    removeTrack: noop,
    clearFile: noop,
    stopFile: () => {
      withTargets(
        entries,
        'playback',
        (controller) => controller.stopFile(),
        report,
      );
    },
    toggleFile: async () => undefined,
    seekFile: noop,
    fileAnalysis: () => null,
    forgetPlaylist: noop,
    stopAllTasks: () => {
      reportAll(stopBatchTasks(entries, capability), report);
    },
    stopTask: (task: MediaTask) => {
      withTargets(
        entries,
        capabilityForTask(task),
        (controller) => controller.stopTask(task),
        report,
      );
    },
    dispose: noop,
  } as unknown as MediaController;
  return facade;
}

export type { BatchAction, CapabilityId };
