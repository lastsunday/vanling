import { beforeEach, describe, expect, it } from 'vitest';
import {
  loadAudioSourceCollapsed,
  loadAudioSourcePrefs,
  loadCardSectionPrefs,
  loadGridPrefs,
  saveAudioSourceCollapsed,
  saveAudioSourcePrefs,
  saveCardSectionPrefs,
} from '../src/layout';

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

describe('card section prefs', () => {
  const address = 'http://192.168.4.1';

  beforeEach(() => {
    localStorage.clear();
  });

  it('pins basic info for new devices', () => {
    expect(loadCardSectionPrefs(address)).toEqual({
      pinned: ['basic-info'],
      collapsed: [],
      hidden: false,
    });
  });

  it('keeps an explicit empty pin list', () => {
    saveCardSectionPrefs(address, { pinned: [], collapsed: [], hidden: false });
    expect(loadCardSectionPrefs(address)).toEqual({ pinned: [], collapsed: [], hidden: false });
  });

  it('falls back to the default for corrupt entries', () => {
    localStorage.setItem('vanling.card-sections', JSON.stringify({ [address]: 'bogus' }));
    expect(loadCardSectionPrefs(address)).toEqual({
      pinned: ['basic-info'],
      collapsed: [],
      hidden: false,
    });
  });

  it('migrates retired section ids and deduplicates persisted lists', () => {
    localStorage.setItem(
      'vanling.card-sections',
      JSON.stringify({
        [address]: {
          pinned: ['system-network', 'system-device', 'system', 'system-cert', 'system-api'],
          collapsed: ['system-device', 'system-cert', 'system-api'],
          hidden: false,
        },
      }),
    );
    expect(loadCardSectionPrefs(address)).toEqual({
      pinned: ['system-network', 'system', 'system-api'],
      collapsed: ['system', 'system-api'],
      hidden: false,
    });
  });
});

describe('audio source prefs', () => {
  const address = 'http://192.168.4.1';

  beforeEach(() => {
    localStorage.clear();
  });

  it('defaults to the file source and persists per-device source cards', () => {
    expect(loadAudioSourcePrefs(address)).toEqual(['file']);
    saveAudioSourcePrefs(address, ['file', 'mic', 'tone']);
    expect(loadAudioSourcePrefs(address)).toEqual(['file', 'mic', 'tone']);
    saveAudioSourcePrefs(address, []);
    expect(loadAudioSourcePrefs(address)).toEqual([]);
    expect(loadAudioSourcePrefs('http://192.168.4.2')).toEqual(['file']);
  });

  it('persists collapsed source cards independently from source order', () => {
    expect(loadAudioSourceCollapsed(address)).toEqual([]);
    saveAudioSourceCollapsed(address, ['file', 'tone']);
    expect(loadAudioSourceCollapsed(address)).toEqual(['file', 'tone']);
    expect(loadAudioSourceCollapsed('http://192.168.4.2')).toEqual([]);
    saveAudioSourceCollapsed(address, ['bogus' as never]);
    expect(loadAudioSourceCollapsed(address)).toEqual([]);
  });

  it('deduplicates and drops unknown or corrupt source ids', () => {
    localStorage.setItem(
      'vanling.media-sources',
      JSON.stringify({ [address]: ['mic', 'mic', 'bogus'] }),
    );
    expect(loadAudioSourcePrefs(address)).toEqual(['mic']);

    localStorage.setItem(
      'vanling.media-sources',
      JSON.stringify({ [address]: ['bogus'] }),
    );
    expect(loadAudioSourcePrefs(address)).toEqual(['file']);

    localStorage.setItem(
      'vanling.media-sources',
      JSON.stringify({ [address]: 'mic' }),
    );
    expect(loadAudioSourcePrefs(address)).toEqual(['file']);

    localStorage.setItem('vanling.media-sources', '{not-json');
    expect(loadAudioSourcePrefs(address)).toEqual(['file']);
  });
});
