import { describe, expect, it } from 'vitest';
import {
  anyLampActive,
  backlightAction,
  glowAction,
  hsvColor,
  lampAction,
  lampActive,
  lampOffActions,
  lightActions,
  lightsLit,
  screenBacklightActive,
  screenGlowActive,
  screenGlowOffAction,
  screenLit,
} from '../src/deviceActions';
import { state } from './fixtures';

describe('lighting actions', () => {
  it('turns the screen glow and backlight on and off together', () => {
    const screen = {
      ...state,
      roles: [1, 0],
      glow: { ...state.glow, scope: 0, pattern: 2, period: 2000, hue: 40, saturation: 0, peak: 0 },
    };
    expect(lightActions(screen, true)).toEqual([
      {
        op: 'glow',
        scope: 2,
        pattern: 2,
        period: 2000,
        hue: 40,
        saturation: 0,
        peak: 0,
      },
      backlightAction(100),
    ]);
    expect(lightActions(screen, false)).toEqual([
      {
        op: 'glow',
        scope: 0,
        pattern: 2,
        period: 2000,
        hue: 40,
        saturation: 0,
        peak: 0,
      },
      backlightAction(0),
    ]);
  });

  it('preserves saturation and black/white values on lamp actions', () => {
    const lampState = {
      ...state,
      roles: [2, 0],
      lights: [
        { ...state.lights[0], mode: 2, brightness: 255, hue: 0, saturation: 0 },
        state.lights[1],
      ],
    };
    expect(lightActions(lampState, false)).toEqual([
      {
        op: 'lamp',
        instance: 0,
        mode: 'off',
        brightness: 255,
        hue: 0,
        saturation: 0,
        period: 3000,
        effect: 0,
      },
    ]);
    expect(
      lampAction(0, lampState.lights[0], { mode: 'solid', brightness: 0, saturation: 255 }),
    ).toEqual({
      op: 'lamp',
      instance: 0,
      mode: 'solid',
      brightness: 0,
      hue: 0,
      saturation: 255,
      period: 3000,
      effect: 0,
    });
    expect(
      lightActions(
        {
          ...lampState,
          lights: [
            { ...lampState.lights[0], mode: 0, brightness: 0, saturation: 0 },
            lampState.lights[1],
          ],
        },
        true,
      ),
    ).toEqual([
      {
        op: 'lamp',
        instance: 0,
        mode: 'solid',
        brightness: 0,
        hue: 0,
        saturation: 255,
        period: 3000,
        effect: 0,
      },
    ]);
    expect(
      lightActions(
        {
          ...lampState,
          lights: [
            { ...lampState.lights[0], mode: 2, brightness: 0, saturation: 0 },
            lampState.lights[1],
          ],
        },
        true,
      ),
    ).toEqual([
      {
        op: 'lamp',
        instance: 0,
        mode: 'solid',
        brightness: 0,
        hue: 0,
        saturation: 255,
        period: 3000,
        effect: 0,
      },
    ]);
    expect(
      lightActions(
        {
          ...lampState,
          lights: [
            { ...lampState.lights[0], mode: 0, brightness: 80, saturation: 0 },
            lampState.lights[1],
          ],
        },
        true,
      ),
    ).toEqual([
      {
        op: 'lamp',
        instance: 0,
        mode: 'solid',
        brightness: 80,
        hue: 0,
        saturation: 255,
        period: 3000,
        effect: 0,
      },
    ]);
  });

  it('treats brightness zero as dark and keeps it across non-brightness controls', () => {
    const black = {
      ...state.lights[0],
      mode: 2,
      brightness: 0,
      hue: 120,
      saturation: 200,
    };
    const lampState = {
      ...state,
      roles: [2, 0],
      lights: [black, state.lights[1]],
    };
    expect(lampActive(lampState, 0)).toBe(false);
    expect(anyLampActive(lampState)).toBe(false);
    expect(
      lampAction(0, black, { hue: 80 }),
    ).toMatchObject({
      mode: 'solid',
      brightness: 0,
      hue: 80,
      saturation: 200,
    });
    expect(
      lampAction(0, black, { mode: 'breath', effect: 2 }),
    ).toMatchObject({
      mode: 'breath',
      brightness: 0,
      effect: 2,
    });
    expect(
      lampAction(0, black, { brightness: 42 }),
    ).toMatchObject({
      mode: 'solid',
      brightness: 42,
    });
    expect(
      lampAction(
        0,
        { ...state.lights[0], mode: 0, brightness: 0, hue: 0, saturation: 0 },
        { mode: 'solid' },
      ),
    ).toMatchObject({
      mode: 'solid',
      brightness: 0,
    });
    expect(
      lampAction(0, black, { mode: 'off' }),
    ).toMatchObject({
      mode: 'off',
      brightness: 0,
    });
    expect(
      lampAction(0, { ...black, brightness: 77 }, { mode: 'breath', effect: 2 }),
    ).toMatchObject({
      mode: 'breath',
      brightness: 77,
    });
  });

  it('builds glow configure payloads with saturation and value', () => {
    expect(
      glowAction(state.glow, { saturation: 0, peak: 255, hue: 128 }),
    ).toEqual({
      op: 'glow',
      scope: 0,
      pattern: 0,
      period: 1000,
      hue: 128,
      saturation: 0,
      peak: 255,
    });
  });

  it('derives lit screens from backlight and glow active on the current page', () => {
    const screen = {
      ...state,
      roles: [1, 0],
      page: { code: 0, name: 'home' },
      lights: [{ ...state.lights[0], mode: 0 }, state.lights[1]],
      backlight: 0,
      glow: { ...state.glow, scope: 0, peak: 0 },
    };
    expect(screenLit(screen)).toBe(false);
    expect(screenBacklightActive(screen)).toBe(false);
    expect(screenLit({ ...screen, backlight: 12 })).toBe(true);
    expect(screenBacklightActive({ ...screen, backlight: 12 })).toBe(true);

    const pageGlow = { ...screen, glow: { ...screen.glow, scope: 1, peak: 0 } };
    expect(screenGlowActive(pageGlow)).toBe(false);
    expect(screenLit(pageGlow)).toBe(false);
    expect(screenGlowActive({ ...pageGlow, page: { code: 23, name: 'lighting' } })).toBe(true);
    expect(screenLit({ ...pageGlow, page: { code: 23, name: 'lighting' } })).toBe(true);

    const everywhere = { ...screen, glow: { ...screen.glow, scope: 2, peak: 0 } };
    expect(screenGlowActive(everywhere)).toBe(true);
    expect(screenLit(everywhere)).toBe(true);
    expect(screenGlowActive({ ...everywhere, roles: [0, 2] })).toBe(false);
  });

  it('counts any active lamp as lit independently of the screen', () => {
    const lamp = {
      ...state,
      roles: [2, 0],
      lights: [{ ...state.lights[0], mode: 2, brightness: 180 }, state.lights[1]],
      backlight: 0,
    };
    expect(lightsLit(lamp)).toBe(true);
    expect(lightsLit({ ...lamp, lights: [{ ...lamp.lights[0], mode: 0 }, lamp.lights[1]] })).toBe(
      false,
    );
    expect(
      lightsLit({ ...lamp, lights: [{ ...lamp.lights[0], mode: 2, brightness: 0 }, lamp.lights[1]] }),
    ).toBe(false);
  });

  it('hsvColor keeps white and black distinct from saturated colours', () => {
    expect(hsvColor(0, 0, 255)).toBe('hsl(0 0% 100%)');
    expect(hsvColor(128, 255, 0)).toBe('hsl(181 0% 0%)');
    expect(hsvColor(0, 255, 255)).toBe('hsl(0 100% 50%)');
  });

  it('stops lamps and screen glow with the surface settings preserved', () => {
    const lit = {
      ...state,
      roles: [1, 2],
      lights: [
        state.lights[0],
        { ...state.lights[1], mode: 1, brightness: 80, hue: 90, saturation: 200 },
      ],
      glow: { ...state.glow, scope: 2, peak: 128 },
    };
    expect(lampOffActions(lit)).toEqual([
      {
        op: 'lamp',
        instance: 1,
        mode: 'off',
        brightness: 80,
        hue: 90,
        saturation: 200,
        period: 3000,
        effect: 0,
      },
    ]);
    expect(screenGlowOffAction(lit)).toEqual({
      op: 'glow',
      scope: 0,
      pattern: 0,
      period: 1000,
      hue: 0,
      saturation: 160,
      peak: 128,
    });
    expect(screenGlowOffAction({ ...lit, glow: { ...lit.glow, scope: 0 } })).toBeNull();
  });
});
