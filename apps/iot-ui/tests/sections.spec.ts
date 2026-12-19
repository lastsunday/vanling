import { describe, expect, it } from 'vitest';
import { resolveManifest } from '../src/manifest';
import { availableSections, selectionForSection } from '../src/sections';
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
});
