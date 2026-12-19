import { describe, expect, it } from 'vitest';
import {
  consoleViews,
  fieldsForModule,
  fieldsForView,
  groupViews,
  MANIFEST_API,
  normalizeSelection,
  resolveManifest,
  VIEWS,
} from '../src/manifest';
import { manifest, state } from './fixtures';

describe('manifest resolution', () => {
  it('maps known modules to deduplicated views in manifest order', () => {
    const resolved = resolveManifest(manifest, state);
    expect(resolved.supported).toBe(true);
    expect(resolved.version).toBe(1);
    expect(resolved.views).toEqual([
      'system',
      'network',
      'display',
      'rgb',
      'attitude',
      'audio',
      'camera',
    ]);
    expect(resolved.viewLabels.attitude).toBe('nav.attitude');
    expect(resolved.viewLabels.audio).toBe('nav.audio');
    expect(resolved.modules.every((item) => !item.generic)).toBe(true);
    for (const view of VIEWS) {
      if (resolved.views.includes(view)) {
        expect(VIEWS).toContain(view);
      }
    }
  });

  it('degrades every module to generic on a version or API mismatch', () => {
    for (const bad of [
      { ...manifest, version: 9 },
      { ...manifest, api: '/api/v2/manifest' },
    ]) {
      const resolved = resolveManifest(bad, state);
      expect(resolved.supported).toBe(false);
      expect(resolved.views).toEqual([]);
      expect(resolved.modules.every((item) => item.generic)).toBe(true);
      expect(resolved.reason).toBe(bad.version === 9 ? 'version' : 'api');
    }
  });

  it('keeps known modules and flags unknown types as generic', () => {
    const resolved = resolveManifest(
      {
        ...manifest,
        modules: [
          ...manifest.modules,
          {
            type: 'lidar',
            instance: 1,
            version: '2.0',
            fields: ['health', 'not_a_field'],
            groups: [],
            actions: [],
            assets: [],
          },
        ],
      },
      state,
    );
    expect(resolved.supported).toBe(true);
    const lidar = resolved.modules.find((item) => item.module.type === 'lidar');
    expect(lidar).toMatchObject({ key: 'lidar:1', generic: true, reason: 'unknown', view: null });
    expect(fieldsForModule(lidar!.module)).toEqual(['health']);
    expect(
      fieldsForModule({ ...lidar!.module, fields: ['not_a_field'] }),
    ).toBeNull();
  });

  it('synthesizes modules from firmware features when no manifest arrived', () => {
    const resolved = resolveManifest(null, state);
    expect(resolved.supported).toBe(true);
    expect(resolved.views).toEqual([
      'system',
      'network',
      'display',
      'rgb',
      'attitude',
      'audio',
      'camera',
    ]);
    expect(resolveManifest(null, null).views).toEqual([]);
    expect(
      resolveManifest(null, {
        ...state,
        roles: [1],
        backed: 0,
        link: { ...state.link, phase: 0 },
      }).views,
    ).toEqual(['system', 'display', 'rgb']);
  });

  it('exposes explicit field subscriptions per view', () => {
    expect(fieldsForView('overview')).toBeNull();
    expect(fieldsForView('attitude')).toEqual(['backed', 'input', 'motion']);
    expect(fieldsForView('audio')).toEqual([
      'backed',
      'audio',
      'level',
      'playback',
      'muted',
      'volume',
      'recordings',
    ]);
    expect(MANIFEST_API).toBe('/api/v1/manifest');
  });

  it('groups views in sidebar order and keeps legacy selections routable', () => {
    // Manifest module order can list a later media pane first; sidebar order stays canonical.
    const sections = groupViews([
      'system',
      'network',
      'camera',
      'rgb',
      'audio',
      'attitude',
      'display',
      'overview',
    ]);
    expect(sections.map((section) => section.group)).toEqual([
      'overview',
      'sense',
      'control',
      'media',
      'link',
      'system',
    ]);
    expect(sections.find((section) => section.group === 'control')?.views).toEqual([
      'display',
      'rgb',
    ]);
    expect(sections.find((section) => section.group === 'media')?.views).toEqual([
      'audio',
      'camera',
    ]);
    expect(groupViews(['overview']).map((section) => section.group)).toEqual(['overview']);
    expect(consoleViews(['overview', 'attitude', 'audio', 'camera', 'display'])).toEqual([
      'overview',
      'attitude',
      'display',
    ]);
    expect(normalizeSelection('state')).toBe('attitude');
    expect(normalizeSelection('media')).toBe('overview');
    expect(normalizeSelection('audio')).toBe('overview');
    expect(normalizeSelection('playback')).toBe('overview');
    expect(normalizeSelection('camera')).toBe('overview');
    expect(normalizeSelection('attitude')).toBe('attitude');
  });
});
