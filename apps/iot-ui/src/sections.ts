import { BACKED, ROLE_LAMP, ROLE_SCREEN, type DeviceState } from './schemas';
import { normalizeSelection, type ResolvedManifest } from './manifest';

/** Functional sections that can be shown temporarily or pinned inside a device card. */
export type SectionId =
  | 'basic-info'
  | 'display-screen'
  | 'display-lamps'
  | 'media-playback'
  | 'media-mic'
  | 'media-video'
  | 'attitude'
  | 'system-network'
  | 'system'
  | 'server'
  | 'environment'
  | 'clock'
  | 'files'
  | 'mirror'
  | 'scene';

export type SectionGroup =
  | 'basic'
  | 'display'
  | 'media'
  | 'attitude'
  | 'system'
  | 'sensor'
  | 'files'
  | 'remote';

const SECTION_GROUP: Record<SectionId, SectionGroup> = {
  'basic-info': 'basic',
  'display-screen': 'display',
  'display-lamps': 'display',
  'media-playback': 'media',
  'media-mic': 'media',
  'media-video': 'media',
  attitude: 'attitude',
  'system-network': 'system',
  system: 'system',
  server: 'system',
  environment: 'sensor',
  clock: 'sensor',
  files: 'files',
  mirror: 'remote',
  scene: 'remote',
};

const SECTION_ALIASES: Record<string, SectionId | null> = {
  'display-backlight': 'display-screen',
  'display-glow': 'display-screen',
  'media-local': 'media-playback',
  'media-file': 'media-playback',
  'media-speaker': 'media-playback',
  'media-prompt': 'media-playback',
  'media-capture': 'media-mic',
  'media-recordings': 'media-mic',
  'media-device-camera': 'media-video',
  'media-browser-camera': 'media-video',
  'media-advanced': null,
  'attitude-input': 'attitude',
  'attitude-motion': 'attitude',
  'attitude-history': 'attitude',
  'system-device': 'system',
  'system-cert': 'system',
  'system-api': 'server',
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

  if (views.has('display') && hasScreen) {
    sections.push('display-screen');
  }
  if (views.has('rgb') && hasLamp) {
    sections.push('display-lamps');
  }
  if (playback) {
    sections.push('media-playback');
  }
  if (canAudio || canRecord) {
    sections.push('media-mic');
  }
  if (canCamera) {
    sections.push('media-video');
  }
  if (views.has('attitude')) {
    sections.push('attitude');
  }
  if (views.has('network')) {
    sections.push('system-network');
  }
  if (resolved.supported && state.server) {
    sections.push('server');
  }
  if (resolved.supported && state.env_availability > 0) {
    sections.push('environment');
  }
  if (resolved.supported && state.clock_availability > 0) {
    sections.push('clock');
  }
  if (views.has('system')) {
    sections.push('system');
  }
  if (views.has('files') && (state.backed & BACKED.files) !== 0) {
    sections.push('files');
  }
  if (views.has('mirror')) {
    sections.push('mirror');
  }
  if (views.has('scene')) {
    sections.push('scene');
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
  if (id === 'media-playback' || id === 'media-mic' || id === 'media-video') {
    return 'media';
  }
  if (id === 'attitude') {
    return 'attitude';
  }
  if (id === 'system-network' || id === 'system' || id === 'server') {
    return 'system';
  }
  if (id === 'files') {
    return 'files';
  }
  if (id === 'environment' || id === 'clock') {
    return 'overview';
  }
  if (id === 'mirror' || id === 'scene') {
    return id;
  }
  return 'overview';
}

export type ConsoleTabId =
  | 'overview'
  | 'monitor'
  | 'display'
  | 'media'
  | 'attitude'
  | 'mirror'
  | 'scene'
  | 'files'
  | 'system'
  | 'modules';
export type ConsoleTabGroup = 'home' | 'control' | 'system' | 'other';

export interface ConsoleTabInfo {
  id: ConsoleTabId;
  group: ConsoleTabGroup;
  labelKey: string;
  selection: string;
}

const TAB_LABEL: Record<ConsoleTabId, string> = {
  overview: 'device.tabs.overview',
  monitor: 'device.tabs.monitor',
  display: 'device.tabs.display',
  media: 'device.tabs.media',
  attitude: 'device.tabs.attitude',
  mirror: 'device.tabs.mirror',
  scene: 'device.tabs.scene',
  files: 'device.tabs.files',
  system: 'device.tabs.system',
  modules: 'device.tabs.modules',
};

const TAB_GROUP: Record<ConsoleTabId, ConsoleTabGroup> = {
  overview: 'home',
  monitor: 'home',
  display: 'control',
  media: 'control',
  attitude: 'control',
  mirror: 'control',
  scene: 'control',
  files: 'control',
  system: 'system',
  modules: 'other',
};

/** Visible console tabs in fixed order, gated by manifest views and live capabilities. */
export function consoleTabs(
  resolved: ResolvedManifest,
  state: DeviceState | null,
): ConsoleTabInfo[] {
  const tab = (id: ConsoleTabId, selection: string = id): ConsoleTabInfo => ({
    id,
    group: TAB_GROUP[id],
    labelKey: TAB_LABEL[id],
    selection,
  });
  if (!resolved.supported) {
    return [tab('overview')];
  }
  const tabs: ConsoleTabInfo[] = [tab('overview'), tab('monitor')];
  const present = new Set(availableSections(resolved, state));
  if (present.has('display-screen') || present.has('display-lamps')) {
    tabs.push(tab('display'));
  }
  if (
    present.has('media-playback') ||
    present.has('media-mic') ||
    present.has('media-video')
  ) {
    tabs.push(tab('media'));
  }
  if (present.has('attitude')) {
    tabs.push(tab('attitude'));
  }
  if (resolved.views.includes('mirror')) {
    tabs.push(tab('mirror'));
  }
  if (resolved.views.includes('scene')) {
    tabs.push(tab('scene'));
  }
  if (present.has('files')) {
    tabs.push(tab('files'));
  }
  if (present.has('system-network') || present.has('system')) {
    tabs.push(tab('system'));
  }
  const firstGeneric = resolved.modules.find((item) => item.generic);
  if (firstGeneric) {
    tabs.push(tab('modules', `module:${firstGeneric.key}`));
  }
  return tabs;
}

/** Maps a normalized route selection onto its console tab. */
export function tabForSelection(selection: string): ConsoleTabId | null {
  const normalized = normalizeSelection(selection);
  if (normalized.startsWith('module:')) {
    return 'modules';
  }
  switch (normalized) {
    case 'overview':
    case 'monitor':
    case 'display':
    case 'media':
    case 'attitude':
    case 'mirror':
    case 'scene':
    case 'files':
    case 'system':
    case 'modules':
      return normalized;
    default:
      return null;
  }
}
