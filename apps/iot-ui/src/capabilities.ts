import { anyLampActive, screenLit } from './deviceActions';
import type { MediaSnapshot } from './mediaController';
import { BACKED, ROLE_LAMP, ROLE_SCREEN, type DeviceState } from './schemas';

export type CapabilityId =
  | 'screen'
  | 'lamp'
  | 'motion'
  | 'audio'
  | 'playback'
  | 'camera'
  | 'network'
  | 'recording'
  | 'files'
  | 'server'
  | 'environment'
  | 'clock';

export const CAPABILITY_IDS: readonly CapabilityId[] = [
  'screen',
  'lamp',
  'motion',
  'audio',
  'playback',
  'camera',
  'network',
  'recording',
  'files',
  'server',
  'environment',
  'clock',
];

export function hasCapability(state: DeviceState | null, id: CapabilityId): boolean {
  if (!state) {
    return false;
  }
  if (id === 'screen') {
    return state.roles.includes(ROLE_SCREEN);
  }
  if (id === 'lamp') {
    return state.roles.includes(ROLE_LAMP);
  }
  if (id === 'server') {
    return state.server !== undefined;
  }
  if (id === 'environment') {
    return state.env_availability > 0;
  }
  if (id === 'clock') {
    return state.clock_availability > 0;
  }
  return (state.backed & BACKED[id]) !== 0;
}

/** Live activity behind a capability icon, so active features stand out at a glance. */
export function capabilityActive(
  state: DeviceState | null,
  media: MediaSnapshot | undefined,
  id: CapabilityId,
): boolean {
  if (!state) {
    return false;
  }
  const audio = state.audio === 1 || Boolean(media?.listening) || Boolean(media?.talking);
  const deviceRecordingPlayback = media?.recordingPlayback != null;
  const localRecordingPlayback = media?.localRecordingPlayback != null;
  const recording =
    state.audio === 1 ||
    Boolean(media?.deviceRecording) ||
    deviceRecordingPlayback ||
    localRecordingPlayback;
  switch (id) {
    case 'screen':
      return screenLit(state);
    case 'lamp':
      return anyLampActive(state);
    case 'motion':
      return state.motion.valid;
    case 'audio':
      return audio;
    case 'playback':
      return (
        state.playback === 1 ||
        Boolean(media?.filePlaying) ||
        Boolean(media?.filePreparing) ||
        deviceRecordingPlayback ||
        localRecordingPlayback
      );
    case 'camera':
      return Boolean(media?.deviceVideo) || Boolean(media?.remote) || Boolean(media?.cameraRecording);
    case 'network':
      return state.link.phase === 3;
    case 'recording':
      return recording;
    case 'files':
      return false;
    case 'server':
      return Boolean(state.server?.serving);
    case 'environment':
      return state.env_availability === 3;
    case 'clock':
      return state.clock_availability === 3;
  }
}

export function capabilitiesOf(state: DeviceState | null): CapabilityId[] {
  return CAPABILITY_IDS.filter((id) => hasCapability(state, id));
}

export function capabilityLabelKey(id: CapabilityId): string {
  if (id === 'screen' || id === 'lamp') {
    return `overview.roles.${id}`;
  }
  return `overview.caps.${id}`;
}

/** Whether a supported capability currently has usable hardware/data. */
export function capabilityUsable(state: DeviceState | null, id: CapabilityId): boolean {
  if (!state) return false;
  if (id === 'environment') return state.env_availability === 3;
  if (id === 'clock') return state.clock_availability === 3;
  return hasCapability(state, id);
}

/** Live availability for a sensor-backed capability: 0 unsupported, 1 absent, 2 invalid, 3 ready. */
export function capabilityAvailability(
  state: DeviceState | null,
  id: CapabilityId,
): number {
  if (!state) return 0;
  if (id === 'environment') return state.env_availability;
  if (id === 'clock') return state.clock_availability;
  return 0;
}

export function capabilityStateKey(state: DeviceState | null, id: CapabilityId): string | null {
  if (!state) return null;
  const code = capabilityAvailability(state, id);
  if (code === 1) return 'overview.sensorState.noHardware';
  if (code === 2) return 'overview.sensorState.invalid';
  if (code === 3) return 'overview.sensorState.ready';
  return null;
}
