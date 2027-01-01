import { describe, expect, it } from 'vitest';
import { resolveManifest } from '../src/manifest';
import { BACKED, type DeviceState } from '../src/schemas';
import {
  availableSections,
  consoleTabs,
  migrateSectionId,
  selectionForSection,
} from '../src/sections';
import { manifest, state } from './fixtures';

describe('card sections', () => {
  it('always offers basic info first even without manifest views', () => {
    const resolved = resolveManifest({ ...manifest, version: 9 }, state);
    expect(resolved.supported).toBe(false);
    expect(availableSections(resolved, state)).toEqual(['basic-info']);
    expect(selectionForSection('basic-info')).toBe('overview');
  });

  it('returns no sections before the device reports state', () => {
    const resolved = resolveManifest(null, state);
    expect(availableSections(resolved, null)).toEqual([]);
  });

  it('maps retired media section ids onto the merged groups', () => {
    expect(migrateSectionId('media-prompt')).toBe('media-playback');
    expect(migrateSectionId('media-capture')).toBe('media-mic');
    expect(migrateSectionId('media-recordings')).toBe('media-mic');
    expect(migrateSectionId('media-device-camera')).toBe('media-video');
    expect(migrateSectionId('media-browser-camera')).toBe('media-video');
    expect(migrateSectionId('media-advanced')).toBeNull();
    expect(migrateSectionId('media-mic')).toBe('media-mic');
  });

  it('keeps network and api sections and migrates retired system ids into system', () => {
    expect(migrateSectionId('system-network')).toBe('system-network');
    expect(migrateSectionId('system-api')).toBe('server');
    expect(migrateSectionId('system-device')).toBe('system');
    expect(migrateSectionId('system-cert')).toBe('system');
    expect(migrateSectionId('system')).toBe('system');
    expect(selectionForSection('system-network')).toBe('system');
    expect(selectionForSection('system')).toBe('system');
    expect(selectionForSection('server')).toBe('system');
    expect(selectionForSection('media-playback')).toBe('media');
    expect(selectionForSection('media-mic')).toBe('media');
    expect(selectionForSection('media-video')).toBe('media');
  });

  it('offers network, system and api sections by available views', () => {
    const withModules = (...types: string[]): typeof manifest => ({
      ...manifest,
      modules: manifest.modules.filter((module) => types.includes(module.type)),
    });
    const networkOnly = resolveManifest(withModules('network'), state);
    const systemOnly = resolveManifest(withModules('system'), state);
    const systemIds = (views: typeof networkOnly) =>
      availableSections(views, state).filter((id) => id.startsWith('system'));
    expect(systemIds(networkOnly)).toEqual(['system-network']);
    expect(systemIds(systemOnly)).toEqual(['system']);
    expect(systemIds(resolveManifest(withModules('network', 'system'), state))).toEqual([
      'system-network',
      'system',
    ]);
    expect(systemIds(resolveManifest(withModules(), state))).toEqual([]);
  });

  it('offers the server section left of system and only when the device reports server state', () => {
    const resolved = resolveManifest(manifest, state);
    const ids = availableSections(resolved, state);
    expect(ids).toContain('server');
    expect(ids.indexOf('server')).toBeLessThan(ids.indexOf('system'));
    expect(availableSections(resolved, { ...state, server: undefined })).not.toContain('server');
    expect(availableSections(resolveManifest({ ...manifest, version: 9 }, state), state)).toEqual([
      'basic-info',
    ]);
    expect(selectionForSection('server')).toBe('system');
    expect(migrateSectionId('server')).toBe('server');
  });

  it('offers environment and clock sections from availability codes only on supported devices', () => {
    const resolved = resolveManifest(manifest, state);
    expect(availableSections(resolved, state)).not.toContain('environment');
    expect(availableSections(resolved, state)).not.toContain('clock');

    const absent = { ...state, env_availability: 1, clock_availability: 2 };
    const ids = availableSections(resolved, absent);
    expect(ids).toContain('environment');
    expect(ids).toContain('clock');
    expect(ids.indexOf('environment')).toBeLessThan(ids.indexOf('clock'));
    expect(migrateSectionId('environment')).toBe('environment');
    expect(migrateSectionId('clock')).toBe('clock');
    expect(selectionForSection('environment')).toBe('overview');
    expect(selectionForSection('clock')).toBe('overview');

    const unsupported = resolveManifest({ ...manifest, version: 9 }, absent);
    expect(availableSections(unsupported, absent)).toEqual(['basic-info']);
  });

  it('offers remote view sections only for resolved remote modules', () => {
    const withRemote = (...types: string[]): typeof manifest => ({
      ...manifest,
      modules: [
        ...manifest.modules,
        ...types.map((type) => ({
          type,
          instance: 0,
          version: '1.0',
          fields: ['screen'],
          groups: [],
          actions: [],
          assets: [],
        })),
      ],
    });
    const remoteIds = (resolved: ReturnType<typeof resolveManifest>) =>
      availableSections(resolved, state).filter(
        (id) => id === 'mirror' || id === 'scene',
      );
    expect(remoteIds(resolveManifest(manifest, state))).toEqual([]);
    expect(remoteIds(resolveManifest(withRemote('remote-mirror'), state))).toEqual([
      'mirror',
    ]);
    expect(
      remoteIds(
        resolveManifest(
          withRemote('remote-scene', 'remote-mirror'),
          state,
        ),
      ),
    ).toEqual(['mirror', 'scene']);
    expect(selectionForSection('mirror')).toBe('mirror');
    expect(selectionForSection('scene')).toBe('scene');
  });

  it('keeps lamp controls and scene available on a panel-less lamp device without mirror', () => {
    const c6 = {
      ...state,
      roles: [2, 0] as DeviceState['roles'],
      backed: 0,
      display: { policy: 1, panelPresent: false },
    };
    const c6Manifest: typeof manifest = {
      ...manifest,
      modules: [
        ...manifest.modules.filter((module) =>
          ['system', 'lights'].includes(module.type),
        ),
        {
          type: 'remote-scene',
          instance: 0,
          version: '1.0',
          fields: ['screen'],
          groups: ['remote'],
          actions: [],
          assets: ['/ws/scene'],
        },
      ],
    };
    const resolved = resolveManifest(c6Manifest, c6);
    const sections = availableSections(resolved, c6);
    expect(sections).not.toContain('display-screen');
    expect(sections).toContain('display-lamps');
    expect(sections).toContain('scene');
    expect(sections).not.toContain('mirror');
    const tabs = consoleTabs(resolved, c6).map((tab) => tab.id);
    expect(tabs).toContain('display');
    expect(tabs).toContain('scene');
    expect(tabs).not.toContain('mirror');
  });

  it('hides screen sections even if a manifest still advertises display on a lamp-only device', () => {
    const lampOnly = {
      ...state,
      roles: [2, 0] as DeviceState['roles'],
      backed: 0,
      display: { policy: 1, panelPresent: false },
    };
    const resolved = resolveManifest(manifest, lampOnly);
    const sections = availableSections(resolved, lampOnly);
    expect(sections).not.toContain('display-screen');
    expect(sections).toContain('display-lamps');
  });

  it('offers the files section and console tab only with the files view and capability', () => {
    const withFiles = resolveManifest(null, { ...state, backed: 31 | 64 });
    expect(availableSections(withFiles, { ...state, backed: 31 | 64 })).toContain('files');
    const tabs = consoleTabs(withFiles, { ...state, backed: 31 | 64 }).map((tab) => tab.id);
    expect(tabs.indexOf('files')).toBeLessThan(tabs.indexOf('system'));
    expect(tabs).toContain('files');
    expect(migrateSectionId('files')).toBe('files');
    expect(selectionForSection('files')).toBe('files');

    expect(availableSections(withFiles, state)).not.toContain('files');
    expect(consoleTabs(withFiles, state).map((tab) => tab.id)).not.toContain('files');

    const manifestWithoutFiles = resolveManifest(manifest, { ...state, backed: 31 | 64 });
    expect(availableSections(manifestWithoutFiles, { ...state, backed: 31 | 64 })).not.toContain(
      'files',
    );
    const unsupported = resolveManifest({ ...manifest, version: 9 }, { ...state, backed: 31 | 64 });
    expect(availableSections(unsupported, { ...state, backed: 31 | 64 })).not.toContain('files');
  });

  it('gates merged media sections by backed capabilities', () => {
    const resolved = resolveManifest(manifest, state);
    const media = (backed: number) =>
      availableSections(resolved, { ...state, backed }).filter((id) => id.startsWith('media-'));

    expect(media(0)).toEqual([]);
    expect(media(BACKED.audio)).toEqual(['media-mic']);
    expect(media(BACKED.playback)).toEqual(['media-playback']);
    expect(media(BACKED.recording)).toEqual(['media-mic']);
    expect(media(BACKED.camera)).toEqual(['media-video']);
    expect(
      media(BACKED.audio | BACKED.playback | BACKED.recording | BACKED.camera),
    ).toEqual(['media-playback', 'media-mic', 'media-video']);
  });
});
