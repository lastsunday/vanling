import { beforeEach, describe, expect, it } from 'vitest';
import { loadGridPrefs } from '../src/layout';

describe('grid prefs', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('drops legacy card sizes while keeping the column mode', () => {
    localStorage.setItem(
      'vanling.device-grid',
      JSON.stringify({ columns: '3', sizes: { 'http://device.local': 'wide' } }),
    );
    expect(loadGridPrefs()).toEqual({ columns: '3' });
  });

  it('falls back to auto for invalid or missing prefs', () => {
    localStorage.setItem('vanling.device-grid', JSON.stringify({ columns: '9' }));
    expect(loadGridPrefs()).toEqual({ columns: 'auto' });
    localStorage.removeItem('vanling.device-grid');
    expect(loadGridPrefs()).toEqual({ columns: 'auto' });
  });
});
