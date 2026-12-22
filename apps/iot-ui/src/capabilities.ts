import { BACKED, ROLE_LAMP, ROLE_SCREEN, type DeviceState } from './schemas';

export type CapabilityId =
  | 'screen'
  | 'lamp'
  | 'motion'
  | 'audio'
  | 'playback'
  | 'camera'
  | 'network'
  | 'recording';

export const CAPABILITY_IDS: readonly CapabilityId[] = [
  'screen',
  'lamp',
  'motion',
  'audio',
  'playback',
  'camera',
  'network',
  'recording',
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
  return (state.backed & BACKED[id]) !== 0;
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
