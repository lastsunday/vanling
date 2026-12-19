import { beforeEach, describe, expect, it } from 'vitest';
import {
  WAVEFORM_STYLES,
  WAVEFORM_STYLE_KEY,
  isLiveWaveform,
  readWaveformStyle,
  saveWaveformStyle,
} from '../src/components/Waveform';

beforeEach(() => {
  localStorage.clear();
});

describe('the waveform style preference', () => {
  it('defaults to the live spectrum and retires bars/mirror', () => {
    expect(readWaveformStyle()).toBe('spectrum');
    for (const retired of ['bars', 'mirror', 'bogus']) {
      localStorage.setItem(WAVEFORM_STYLE_KEY, retired);
      expect(readWaveformStyle()).toBe('spectrum');
    }
  });

  it('persists off and every variant', () => {
    for (const style of WAVEFORM_STYLES) {
      saveWaveformStyle(style);
      expect(readWaveformStyle()).toBe(style);
    }
  });

  it('keeps the live styles and retires the mirror', () => {
    expect(WAVEFORM_STYLES.filter(isLiveWaveform)).toEqual([
      'spectrum',
      'oscilloscope',
      'blocks',
      'dots',
      'ribbon',
    ]);
    expect(WAVEFORM_STYLES).not.toContain('mirror');
  });
});
