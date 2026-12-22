import { beforeEach, describe, expect, it } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import {
  loadAudioSourceCollapsed,
  loadAudioSourcePrefs,
  loadCardSectionPrefs,
  loadDeviceViewPrefs,
  loadSidebarCollapsed,
  saveAudioSourceCollapsed,
  saveAudioSourcePrefs,
  saveCardSectionPrefs,
  useSidebarCollapsed,
} from '../src/layout';
import { deviceId as deviceA } from './fixtures';

describe('device view prefs', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('defaults to cards with compact list columns', () => {
    expect(loadDeviceViewPrefs()).toEqual({ columns: 'auto', view: 'cards', listColumns: [] });
  });

  it('keeps valid columns, view and list columns including new diagnostics', () => {
    localStorage.setItem(
      'vanling.device-view',
      JSON.stringify({
        columns: '3',
        view: 'list',
        listColumns: ['capabilities', 'motion', 'health', 'network', 'activity'],
      }),
    );
    expect(loadDeviceViewPrefs()).toEqual({
      columns: '3',
      view: 'list',
      listColumns: ['health', 'network', 'activity', 'capabilities', 'motion'],
    });
  });

  it('falls back for invalid or corrupt prefs', () => {
    localStorage.setItem(
      'vanling.device-view',
      JSON.stringify({ columns: '9', view: 'table', listColumns: ['bogus'] }),
    );
    expect(loadDeviceViewPrefs()).toEqual({ columns: 'auto', view: 'cards', listColumns: [] });
    localStorage.setItem('vanling.device-view', '{');
    expect(loadDeviceViewPrefs()).toEqual({ columns: 'auto', view: 'cards', listColumns: [] });
  });
});

describe('sidebar collapse prefs', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('defaults to expanded and persists toggles', () => {
    expect(loadSidebarCollapsed()).toBe(false);
    const { result } = renderHook(() => useSidebarCollapsed());
    expect(result.current.collapsed).toBe(false);
    act(() => result.current.toggle());
    expect(result.current.collapsed).toBe(true);
    expect(localStorage.getItem('vanling.sidebar-collapsed')).toBe('true');
    expect(loadSidebarCollapsed()).toBe(true);
    act(() => result.current.toggle());
    expect(result.current.collapsed).toBe(false);
    expect(localStorage.getItem('vanling.sidebar-collapsed')).toBe('false');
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
