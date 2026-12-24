import { hasCapability, type CapabilityId } from './capabilities';
import { lightActions, type ActionFeedback } from './deviceActions';
import { canHoldServerStop } from './serverInfo';
import type { DeviceEntry } from './devices';
import { sessionFor } from './hub';
import {
  activeMediaTasks,
  mediaControllerFor,
  type MediaSnapshot,
} from './mediaController';
import { BACKED, type Action, type DeviceState } from './schemas';

export type BatchAction = 'mute' | 'unmute' | 'lightsOn' | 'lightsOff' | 'stop';

/** Whether a device has any live media task worth stopping. */
export function hasActiveMediaTasks(
  media: MediaSnapshot | undefined,
  state: DeviceState | null,
): boolean {
  return Boolean(media && state && activeMediaTasks(media, state).length > 0);
}

/** Broadcasts one device verb to selected devices that both support it and are online. */
export function batchSendAction(
  entries: readonly DeviceEntry[],
  capability: CapabilityId | null,
  action: Action,
): Record<string, ActionFeedback> {
  const feedback: Record<string, ActionFeedback> = {};
  for (const entry of entries) {
    const session = sessionFor(entry);
    const snapshot = session.getSnapshot();
    const state = snapshot.state;
    if (snapshot.status !== 'open' || !state) {
      feedback[entry.id] = 'offline';
      continue;
    }
    if (capability && !hasCapability(state, capability)) {
      feedback[entry.id] = 'unsupported';
      continue;
    }
    const target =
      action.op === 'web' && action.action === 'stop' && !canHoldServerStop(state)
        ? ({ op: 'web', action: 'pause' } as const)
        : action;
    try {
      feedback[entry.id] = session.sendAction(target) ? 'sent' : 'failed';
    } catch {
      feedback[entry.id] = 'failed';
    }
  }
  return feedback;
}

/** Stops tasks on supported online targets; offline and unsupported targets stay explicit. */
export function stopBatchTasks(
  entries: readonly DeviceEntry[],
  capability?: CapabilityId | null,
): Record<string, ActionFeedback> {
  const feedback: Record<string, ActionFeedback> = {};
  for (const entry of entries) {
    const session = sessionFor(entry);
    const snapshot = session.getSnapshot();
    const state = snapshot.state;
    if (snapshot.status !== 'open' || !state) {
      feedback[entry.id] = 'offline';
      continue;
    }
    if (capability && !hasCapability(state, capability)) {
      feedback[entry.id] = 'unsupported';
      continue;
    }
    const controller = mediaControllerFor(session);
    if (!hasActiveMediaTasks(controller.getSnapshot(), state)) {
      feedback[entry.id] = 'none';
      continue;
    }
    feedback[entry.id] = controller.stopAllTasks();
  }
  return feedback;
}

export function applyBatch(
  entries: readonly DeviceEntry[],
  action: BatchAction,
): Record<string, ActionFeedback> {
  const feedback: Record<string, ActionFeedback> = {};
  for (const entry of entries) {
    const session = sessionFor(entry);
    const snapshot = session.getSnapshot();
    const state = snapshot.state;
    if (snapshot.status !== 'open' || !state) {
      feedback[entry.id] = 'offline';
      continue;
    }
    if (action === 'stop') {
      Object.assign(feedback, stopBatchTasks([entry]));
      continue;
    }
    if (action === 'mute' || action === 'unmute') {
      if ((state.backed & BACKED.playback) === 0) {
        feedback[entry.id] = 'unsupported';
        continue;
      }
      feedback[entry.id] = session.sendAction({
        op: 'playback',
        action: 'mute',
        muted: action === 'mute',
      })
        ? 'sent'
        : 'failed';
      continue;
    }
    const actions = lightActions(state, action === 'lightsOn');
    if (actions.length === 0) {
      feedback[entry.id] = 'unsupported';
      continue;
    }
    let ok = true;
    for (const next of actions) {
      ok = session.sendAction(next) && ok;
    }
    feedback[entry.id] = ok ? 'sent' : 'failed';
  }
  return feedback;
}
