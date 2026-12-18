import { EFFECT_STEADY, LIGHT_MODES, ROLE_LAMP, ROLE_SCREEN, type Action, type DeviceState, type Light } from './schemas';

export type ActionFeedback =
  | 'sent'
  | 'skipped'
  | 'offline'
  | 'unsupported'
  | 'failed'
  | 'none'
  | 'stopped';

export function lightActions(state: DeviceState, on: boolean): Action[] {
  const actions: Action[] = [];
  state.roles.forEach((role, instance) => {
    if (role === ROLE_LAMP) {
      const light = state.lights[instance];
      const brightness = on ? (light?.brightness ?? 0) || 180 : light?.brightness ?? 0;
      actions.push({
        op: 'lamp',
        instance,
        mode: on ? 'solid' : 'off',
        brightness,
        hue: light?.hue ?? 0,
        period: light?.period || 3000,
        effect: light?.effect ?? 0,
      });
    } else if (role === ROLE_SCREEN) {
      actions.push({
        op: 'glow',
        scope: on ? (state.glow.scope > 0 ? state.glow.scope : 2) : 0,
        pattern: state.glow.pattern,
        period: state.glow.period || 3000,
        hue: state.glow.hue,
        peak: on ? state.glow.peak || 128 : state.glow.peak,
      });
    }
  });
  return actions;
}

export type LampPatch = Partial<Omit<Light, 'mode'>> & { mode?: 'off' | 'breath' | 'solid' };

export function lampAction(instance: number, light: Light, patch: LampPatch): Action {
  const next = { ...light, ...patch };
  const mode = patch.mode ?? LIGHT_MODES[light.mode] ?? 'off';
  return {
    op: 'lamp',
    instance,
    mode,
    brightness: next.brightness,
    hue: next.hue,
    period: next.period || 3000,
    effect: mode === 'breath' && next.effect === EFFECT_STEADY ? 1 : next.effect,
  };
}
