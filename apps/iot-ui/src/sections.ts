import { BACKED, ROLE_LAMP, ROLE_SCREEN, type DeviceState } from './schemas';
import type { ResolvedManifest } from './manifest';

/** Functional sections that can be shown temporarily or pinned inside a device card. */
export type SectionId =
  | 'basic-info'
  | 'display-screen'
  | 'display-lamps'
  | 'media-playback'
  | 'media-prompt'
  | 'media-capture'
  | 'media-recordings'
  | 'media-device-camera'
  | 'media-browser-camera'
  | 'attitude'
  | 'system-network'
  | 'system-device'
  | 'system-cert'
  | 'system-api';

export type SectionGroup = 'basic' | 'display' | 'media' | 'attitude' | 'system';

const SECTION_GROUP: Record<SectionId, SectionGroup> = {
  'basic-info': 'basic',
  'display-screen': 'display',
  'display-lamps': 'display',
  'media-playback': 'media',
  'media-prompt': 'media',
  'media-capture': 'media',
  'media-recordings': 'media',
  'media-device-camera': 'media',
  'media-browser-camera': 'media',
  attitude: 'attitude',
  'system-network': 'system',
  'system-device': 'system',
  'system-cert': 'system',
  'system-api': 'system',
};

const SECTION_ALIASES: Record<string, SectionId | null> = {
  'display-backlight': 'display-screen',
  'display-glow': 'display-screen',
  'media-local': 'media-playback',
  'media-file': 'media-playback',
  'media-speaker': 'media-playback',
  'media-advanced': null,
  'attitude-input': 'attitude',
  'attitude-motion': 'attitude',
  'attitude-history': 'attitude',
};

export function isSectionId(value: unknown): value is SectionId {
  return typeof value === 'string' && value in SECTION_GROUP;
}

/** Maps retired section ids from persisted card prefs onto the merged set. */
export function migrateSectionId(value: unknown): SectionId | null {
  if (typeof value !== 'string') {
    return null;
  }
  if (isSectionId(value)) {
    return value;
  }
  if (Object.prototype.hasOwnProperty.call(SECTION_ALIASES, value)) {
    return SECTION_ALIASES[value] ?? null;
  }
  return null;
}

export function groupOfSection(id: SectionId): SectionGroup {
  return SECTION_GROUP[id];
}

export function availableSections(resolved: ResolvedManifest, state: DeviceState | null): SectionId[] {
  if (!state) {
    return [];
  }
  const views = new Set(resolved.supported ? resolved.views : []);
  const canAudio = views.has('audio') && (state.backed & BACKED.audio) !== 0;
  const playback = views.has('audio') && (state.backed & BACKED.playback) !== 0;
  const canCamera = views.has('camera') && (state.backed & BACKED.camera) !== 0;
  const canRecord = views.has('audio') && (state.backed & BACKED.recording) !== 0;
  const hasScreen = state.roles.includes(ROLE_SCREEN);
  const hasLamp = state.roles.includes(ROLE_LAMP);
  const sections: SectionId[] = ['basic-info'];

  if (hasScreen && (views.has('display') || views.has('rgb'))) {
    sections.push('display-screen');
  }
  if (views.has('rgb') && hasLamp) {
    sections.push('display-lamps');
  }
  if (canAudio || playback) {
    sections.push('media-playback');
  }
  if (playback) {
    sections.push('media-prompt');
  }
  if (canAudio) {
    sections.push('media-capture');
  }
  if (canRecord) {
    sections.push('media-recordings');
  }
  if (canCamera) {
    sections.push('media-device-camera', 'media-browser-camera');
  }
  if (views.has('attitude')) {
    sections.push('attitude');
  }
  if (views.has('network')) {
    sections.push('system-network');
  }
  if (views.has('system')) {
    sections.push('system-device', 'system-cert', 'system-api');
  }
  return sections;
}

/** Maps a card section onto the console route selection used by "Open full console". */
export function selectionForSection(id: SectionId | null): string {
  if (!id) {
    return 'overview';
  }
  if (id === 'display-screen' || id === 'display-lamps') {
    return 'display';
  }
  if (id === 'attitude') {
    return 'attitude';
  }
  if (id === 'system-network') {
    return 'network';
  }
  if (id.startsWith('system-')) {
    return 'system';
  }
  return 'overview';
}
