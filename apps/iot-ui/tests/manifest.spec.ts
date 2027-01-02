import { describe, expect, it } from 'vitest';
import {
  fieldsForModule,
  fieldsForView,
  MANIFEST_API,
  normalizeSelection,
  resolveManifest,
  VIEWS,
} from '../src/manifest';
import { consoleTabs, tabForSelection } from '../src/sections';
import type { DeviceState } from '../src/schemas';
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
    ).toEqual(['system', 'display']);
  });

  it('maps the files module and synthesizes it from the storage capability', () => {
    expect(fieldsForView('files')).toEqual(['backed', 'sensors', 'local_media']);
    const withFiles = resolveManifest(
      {
        ...manifest,
        modules: [
          ...manifest.modules,
          {
            type: 'files',
            instance: 0,
            version: '1.0',
            fields: ['backed', 'sensors', 'local_media'],
            groups: ['files'],
            actions: ['files'],
            assets: [],
          },
        ],
      },
      state,
    );
    expect(withFiles.views).toContain('files');
    expect(withFiles.viewLabels.files).toBe('nav.files');
    const files = withFiles.modules.find((item) => item.module.type === 'files');
    expect(files).toMatchObject({ key: 'files:0', view: 'files', generic: false });

    const synthesized = resolveManifest(null, { ...state, backed: 31 | 64 });
    expect(synthesized.views).toContain('files');
    const module = synthesized.modules.find((item) => item.module.type === 'files');
    expect(module?.module.fields).toEqual(['backed', 'sensors', 'local_media']);
    expect(module?.module.groups).toEqual(['files']);
    expect(module?.module.actions).toEqual(['files']);
    expect(resolveManifest(null, { ...state, backed: 31 }).views).not.toContain('files');
  });

  it('exposes explicit field subscriptions per view', () => {
    expect(fieldsForView('system')).toContain('server');
    expect(fieldsForView('display')).toContain('display');
    expect(
      fieldsForModule({
        ...manifest.modules.find((module) => module.type === 'display')!,
        fields: ['display'],
      }),
    ).toEqual(['display']);
    expect(fieldsForModule({ ...manifest.modules[0]!, fields: ['server'] })).toEqual(['server']);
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

  it('shows remote and display entries from the manifest without panel presence', () => {
    const remoteModules = [
      ...manifest.modules,
      ...(['remote-mirror', 'remote-scene'] as const).map((type) => ({
        type,
        instance: 0,
        version: '1.0',
        fields: ['screen'],
        groups: ['remote'],
        actions: [],
        assets: [],
      })),
    ];
    const detached = {
      ...state,
      roles: [1, 0] as DeviceState['roles'],
      display: { policy: 1, panelPresent: false },
    };
    const resolved = resolveManifest({ ...manifest, modules: remoteModules }, detached);
    expect(resolved.views).toEqual([
      'system',
      'network',
      'display',
      'rgb',
      'attitude',
      'audio',
      'camera',
      'mirror',
      'scene',
    ]);
    expect(consoleTabs(resolved, detached).map((tab) => tab.id)).toEqual([
      'overview',
      'monitor',
      'display',
      'media',
      'attitude',
      'mirror',
      'scene',
      'system',
    ]);
  });

  it('normalizes legacy selections and orders console tabs by group', () => {
    expect(normalizeSelection('state')).toBe('attitude');
    expect(normalizeSelection('rgb')).toBe('display');
    expect(normalizeSelection('network')).toBe('system');
    for (const legacy of ['media', 'audio', 'camera', 'playback']) {
      expect(normalizeSelection(legacy)).toBe('media');
    }
    expect(normalizeSelection('attitude')).toBe('attitude');

    const resolved = resolveManifest(manifest, state);
    const tabs = consoleTabs(resolved, state);
    expect(tabs.map((tab) => tab.id)).toEqual([
      'overview',
      'monitor',
      'display',
      'media',
      'attitude',
      'system',
    ]);
    expect(tabs.filter((tab) => tab.group === 'control').map((tab) => tab.id)).toEqual([
      'display',
      'media',
      'attitude',
    ]);
    expect(tabForSelection('module:lidar:1')).toBe('modules');
    expect(tabForSelection('audio')).toBe('media');
    expect(consoleTabs(resolveManifest({ ...manifest, version: 9 }, state), state).map(
      (tab) => tab.id,
    )).toEqual(['overview']);
  });
});
