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
