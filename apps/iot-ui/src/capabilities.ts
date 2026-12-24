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
  | 'server';

export const CAPABILITY_IDS: readonly CapabilityId[] = [
  'screen',
  'lamp',
  'motion',
  'audio',
  'playback',
  'camera',
  'network',
  'recording',
  'server',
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
    case 'server':
      return Boolean(state.server?.serving);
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
