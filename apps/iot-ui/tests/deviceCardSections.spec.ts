import { describe, expect, it } from 'vitest';
import { sectionRunning } from '../src/components/DeviceCardSections';
import type { MediaSnapshot } from '../src/mediaController';
import { state } from './fixtures';

const media = {} as MediaSnapshot;

describe('card section running indicators', () => {
  it('lights the lamp section dot when any lamp is active', () => {
    const lampOn = {
      ...state,
      roles: [1, 2],
      lights: [
        state.lights[0],
        { ...state.lights[1], mode: 2, brightness: 120 },
      ],
    };
    expect(sectionRunning('display-lamps', lampOn, media)).toBe(true);
    expect(sectionRunning('display-lamps', state, media)).toBe(false);
    expect(
      sectionRunning(
        'display-lamps',
        {
          ...lampOn,
          lights: [
            lampOn.lights[0],
            { ...lampOn.lights[1], mode: 2, brightness: 0 },
          ],
        },
        media,
      ),
    ).toBe(false);
  });

  it('lights the screen section dot for backlight or active glow', () => {
    const screen = {
      ...state,
      roles: [1, 0],
      page: { code: 0, name: 'home' },
      backlight: 0,
      glow: { ...state.glow, scope: 0, peak: 0 },
    };
    expect(sectionRunning('display-screen', screen, media)).toBe(false);
    expect(sectionRunning('display-screen', { ...screen, backlight: 40 }, media)).toBe(
      true,
    );
    expect(
      sectionRunning(
        'display-screen',
        { ...screen, glow: { ...screen.glow, scope: 1, peak: 128 } },
        media,
      ),
    ).toBe(false);
    expect(
      sectionRunning(
        'display-screen',
        {
          ...screen,
          page: { code: 23, name: 'lighting' },
          glow: { ...screen.glow, scope: 1, peak: 0 },
        },
        media,
      ),
    ).toBe(true);
    expect(
      sectionRunning(
        'display-screen',
        { ...screen, glow: { ...screen.glow, scope: 2, peak: 0 } },
        media,
      ),
    ).toBe(true);
  });
});
