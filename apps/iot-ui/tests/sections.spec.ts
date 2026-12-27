import { describe, expect, it } from 'vitest';
import { resolveManifest } from '../src/manifest';
import { BACKED } from '../src/schemas';
import { availableSections, migrateSectionId, selectionForSection } from '../src/sections';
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
        (id) => id === 'mirror' || id === 'semantic' || id === 'scene',
      );
    expect(remoteIds(resolveManifest(manifest, state))).toEqual([]);
    expect(remoteIds(resolveManifest(withRemote('remote-mirror'), state))).toEqual([
      'mirror',
    ]);
    expect(
      remoteIds(
        resolveManifest(
          withRemote('remote-scene', 'remote-semantic', 'remote-mirror'),
          state,
        ),
      ),
    ).toEqual(['mirror', 'semantic', 'scene']);
    expect(selectionForSection('mirror')).toBe('mirror');
    expect(selectionForSection('semantic')).toBe('semantic');
    expect(selectionForSection('scene')).toBe('scene');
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
