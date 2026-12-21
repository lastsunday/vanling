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
import { deviceId as deviceA } from './fixtures';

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
  const deviceId = deviceA;

  beforeEach(() => {
    localStorage.clear();
  });

  it('pins basic info for new devices', () => {
    expect(loadCardSectionPrefs(deviceId)).toEqual({
      pinned: ['basic-info'],
      collapsed: [],
      hidden: false,
    });
  });

  it('keeps an explicit empty pin list', () => {
    saveCardSectionPrefs(deviceId, { pinned: [], collapsed: [], hidden: false });
    expect(loadCardSectionPrefs(deviceId)).toEqual({ pinned: [], collapsed: [], hidden: false });
  });

  it('falls back to the default for corrupt entries', () => {
    localStorage.setItem('vanling.card-sections', JSON.stringify({ [deviceId]: 'bogus' }));
    expect(loadCardSectionPrefs(deviceId)).toEqual({
      pinned: ['basic-info'],
      collapsed: [],
      hidden: false,
    });
  });

  it('migrates retired section ids and deduplicates persisted lists', () => {
    localStorage.setItem(
      'vanling.card-sections',
      JSON.stringify({
        [deviceId]: {
          pinned: ['system-network', 'system-device', 'system', 'system-cert', 'system-api'],
          collapsed: ['system-device', 'system-cert', 'system-api'],
          hidden: false,
        },
      }),
    );
    expect(loadCardSectionPrefs(deviceId)).toEqual({
      pinned: ['system-network', 'system', 'system-api'],
      collapsed: ['system', 'system-api'],
      hidden: false,
    });
  });
});

describe('audio source prefs', () => {
  const deviceId = deviceA;
  const otherId = 'a'.repeat(64);

  beforeEach(() => {
    localStorage.clear();
  });

  it('defaults to the file source and persists per-device source cards', () => {
    expect(loadAudioSourcePrefs(deviceId)).toEqual(['file']);
    saveAudioSourcePrefs(deviceId, ['file', 'mic', 'tone']);
    expect(loadAudioSourcePrefs(deviceId)).toEqual(['file', 'mic', 'tone']);
    saveAudioSourcePrefs(deviceId, []);
    expect(loadAudioSourcePrefs(deviceId)).toEqual([]);
    expect(loadAudioSourcePrefs(otherId)).toEqual(['file']);
  });

  it('persists collapsed source cards independently from source order', () => {
    expect(loadAudioSourceCollapsed(deviceId)).toEqual([]);
    saveAudioSourceCollapsed(deviceId, ['file', 'tone']);
    expect(loadAudioSourceCollapsed(deviceId)).toEqual(['file', 'tone']);
    expect(loadAudioSourceCollapsed(otherId)).toEqual([]);
    saveAudioSourceCollapsed(deviceId, ['bogus' as never]);
    expect(loadAudioSourceCollapsed(deviceId)).toEqual([]);
  });

  it('deduplicates and drops unknown or corrupt source ids', () => {
    localStorage.setItem(
      'vanling.media-sources',
      JSON.stringify({ [deviceId]: ['mic', 'mic', 'bogus'] }),
    );
    expect(loadAudioSourcePrefs(deviceId)).toEqual(['mic']);

    localStorage.setItem(
      'vanling.media-sources',
      JSON.stringify({ [deviceId]: ['bogus'] }),
    );
    expect(loadAudioSourcePrefs(deviceId)).toEqual(['file']);

    localStorage.setItem(
      'vanling.media-sources',
      JSON.stringify({ [deviceId]: 'mic' }),
    );
    expect(loadAudioSourcePrefs(deviceId)).toEqual(['file']);

    localStorage.setItem('vanling.media-sources', '{not-json');
    expect(loadAudioSourcePrefs(deviceId)).toEqual(['file']);
  });
});
