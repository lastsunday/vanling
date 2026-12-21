import {
  EFFECT_STEADY,
  LIGHTING_CONTROL,
  LIGHT_MODES,
  ROLE_LAMP,
  ROLE_SCREEN,
  type Action,
  type DeviceState,
  type Glow,
  type Light,
} from './schemas';

export type ActionFeedback =
  | 'sent'
  | 'skipped'
  | 'offline'
  | 'unsupported'
  | 'failed'
  | 'none'
  | 'stopped';

export function hsvColor(hue: number, saturation: number, brightness: number): string {
  const h = Math.round((hue / 255) * 360);
  const s = saturation / 255;
  const v = brightness / 255;
  const l = v * (1 - s / 2);
  const sl = l === 0 || l === 1 ? 0 : (v - l) / Math.min(l, 1 - l);
  return `hsl(${h} ${Math.round(sl * 100)}% ${Math.round(l * 100)}%)`;
}

export function lampActive(state: DeviceState, instance: number): boolean {
  const light = state.lights[instance];
  return (
    state.roles[instance] === ROLE_LAMP &&
    (light?.mode ?? 0) !== 0 &&
    (light?.brightness ?? 0) > 0
  );
}

export function anyLampActive(state: DeviceState): boolean {
  return state.roles.some((role, instance) => role === ROLE_LAMP && lampActive(state, instance));
}

export function screenGlowActive(state: DeviceState): boolean {
  if (!state.roles.includes(ROLE_SCREEN)) {
    return false;
  }
  return (
    state.glow.scope === 2 ||
    (state.glow.scope === 1 && state.page.name === 'lighting')
  );
}

export function screenBacklightActive(state: DeviceState): boolean {
  return state.roles.includes(ROLE_SCREEN) && state.backlight > 0;
}

export function screenLit(state: DeviceState): boolean {
  return screenBacklightActive(state) || screenGlowActive(state);
}

export function lightsLit(state: DeviceState): boolean {
  return screenLit(state) || anyLampActive(state);
}

export function backlightAction(pct: number): Action {
  return { op: 'lighting', control: LIGHTING_CONTROL.backlight, pct };
}

export function glowAction(glow: Glow, patch: Partial<Glow> = {}): Action {
  const next = { ...glow, ...patch };
  return {
    op: 'glow',
    scope: next.scope,
    pattern: next.pattern,
    period: next.period || 3000,
    hue: next.hue,
    saturation: next.saturation,
    peak: next.peak,
  };
}

export function lampOffActions(state: DeviceState): Action[] {
  return state.roles.flatMap((role, instance) => {
    if (role !== ROLE_LAMP) {
      return [];
    }
    const light = state.lights[instance];
    if (!light || light.mode === 0) {
      return [];
    }
    return [lampAction(instance, light, { mode: 'off' })];
  });
}

export function screenGlowOffAction(state: DeviceState): Action | null {
  if (!state.roles.includes(ROLE_SCREEN) || state.glow.scope === 0) {
    return null;
  }
  return glowAction(state.glow, { scope: 0 });
}

export function lightActions(state: DeviceState, on: boolean): Action[] {
  const actions: Action[] = [];
  state.roles.forEach((role, instance) => {
    if (role === ROLE_LAMP) {
      const light = state.lights[instance];
      const lit = light !== undefined && light.mode !== 0 && light.brightness > 0;
      actions.push({
        op: 'lamp',
        instance,
        mode: on ? 'solid' : 'off',
        brightness: light?.brightness ?? 0,
        hue: light?.hue ?? 0,
        saturation: on ? (lit ? light.saturation : 255) : (light?.saturation ?? 255),
        period: light?.period || 3000,
        effect: light?.effect ?? 0,
      });
    } else if (role === ROLE_SCREEN) {
      actions.push(
        glowAction(state.glow, {
          scope: on ? (state.glow.scope > 0 ? state.glow.scope : 2) : 0,
        }),
      );
      actions.push(backlightAction(on ? 100 : 0));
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
    saturation: next.saturation,
    period: next.period || 3000,
    effect: mode === 'breath' && next.effect === EFFECT_STEADY ? 1 : next.effect,
  };
}
