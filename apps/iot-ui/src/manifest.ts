import type { DeviceState, Manifest, ManifestModule } from './schemas';
import { BACKED, ROLE_LAMP, ROLE_SCREEN } from './schemas';

/** Known module views. Manifest modules map onto these; everything else stays generic. */
export const VIEWS = [
  'overview',
  'attitude',
  'audio',
  'camera',
  'display',
  'rgb',
  'network',
  'system',
  'files',
  'mirror',
  'scene',
] as const;
export type View = (typeof VIEWS)[number];
/** Old hash selections land on the consolidated tab that now owns them. */
export function normalizeSelection(selection: string): string {
  if (selection === 'state') {
    return 'attitude';
  }
  if (selection === 'rgb') {
    return 'display';
  }
  if (selection === 'network') {
    return 'system';
  }
  if (
    selection === 'media' ||
    selection === 'audio' ||
    selection === 'camera' ||
    selection === 'playback'
  ) {
    return 'media';
  }
  if (selection === 'remote-mirror') {
    return 'mirror';
  }
  if (selection === 'remote-scene') {
    return 'scene';
  }
  return selection;
}

export const MANIFEST_VERSION = 1;
export const MANIFEST_API = '/api/v1/manifest';

export const KNOWN_FIELDS = [
  'page',
  'link',
  'roles',
  'backed',
  'lights',
  'display',
  'backlight',
  'glow',
  'audio',
  'playback',
  'muted',
  'dropped',
  'health',
  'input',
  'motion',
  'level',
  'volume',
  'recordings',
  'server',
  'sensors',
  'local_media',
] as const;

const MODULE_VIEW: Record<string, View> = {
  system: 'system',
  network: 'network',
  display: 'display',
  lights: 'rgb',
  motion: 'attitude',
  audio: 'audio',
  playback: 'audio',
  camera: 'camera',
  recording: 'audio',
  files: 'files',
  'remote-mirror': 'mirror',
  'remote-scene': 'scene',
};

export const VIEW_LABEL: Record<View, string> = {
  overview: 'nav.overview',
  attitude: 'nav.attitude',
  audio: 'nav.audio',
  camera: 'nav.camera',
  display: 'nav.display',
  rgb: 'nav.rgb',
  network: 'nav.network',
  system: 'nav.system',
  files: 'nav.files',
  mirror: 'nav.mirror',
  scene: 'nav.scene',
};

export const REMOTE_FIELDS = ['screen'] as const;

export const VIEW_FIELDS: Record<View, string[] | null> = {
  overview: null,
  attitude: ['backed', 'input', 'motion'],
  audio: ['backed', 'audio', 'level', 'playback', 'muted', 'volume', 'recordings'],
  camera: ['backed'],
  display: ['page', 'roles', 'display', 'backlight', 'glow'],
  rgb: ['roles', 'lights'],
  network: ['link'],
  system: ['health', 'dropped', 'page', 'server', 'roles', 'backed'],
  files: ['backed', 'sensors', 'local_media'],
  mirror: [...REMOTE_FIELDS],
  scene: [...REMOTE_FIELDS],
};

export type GenericReason = 'unknown' | 'version' | 'api';

export interface ResolvedModule {
  module: ManifestModule;
  /** Unique route key: `type:instance`. */
  key: string;
  view: View | null;
  generic: boolean;
  reason?: GenericReason;
  labelKey?: string;
}

export interface ResolvedManifest {
  version: number;
  supported: boolean;
  reason?: GenericReason;
  modules: ResolvedModule[];
  views: View[];
  viewLabels: Partial<Record<View, string>>;
}

function syntheticModules(state: DeviceState | null): ManifestModule[] {
  if (!state) {
    return [];
  }
  const modules: ManifestModule[] = [
    {
      type: 'system',
      instance: 0,
      version: '1.0',
      fields: ['health', 'dropped', 'page', 'server'],
      groups: ['system'],
      actions: ['page', 'settings', 'cert', 'reboot', 'web', 'web-config'],
      assets: [],
    },
  ];
  if ((state.backed & BACKED.network) !== 0 || state.link.phase !== 0) {
    modules.push({
      type: 'network',
      instance: 0,
      version: '1.0',
      fields: ['link'],
      groups: ['network'],
      actions: ['network', 'cert'],
      assets: [],
    });
  }
  const screen = state.roles.includes(ROLE_SCREEN);
  const lamp = state.roles.includes(ROLE_LAMP);
  if (screen) {
    modules.push({
      type: 'display',
      instance: 0,
      version: '1.0',
      fields: ['page', 'roles', 'display', 'backlight', 'glow'],
      groups: ['display'],
      actions: ['page', 'display', 'lighting', 'glow'],
      assets: [],
    });
  }
  if (lamp) {
    modules.push({
      type: 'lights',
      instance: 0,
      version: '1.0',
      fields: ['roles', 'lights'],
      groups: ['rgb'],
      actions: ['light', 'lamp'],
      assets: [],
    });
  }
  if ((state.backed & BACKED.motion) !== 0) {
    modules.push({
      type: 'motion',
      instance: 0,
      version: '1.0',
      fields: ['motion'],
      groups: ['state'],
      actions: [],
      assets: [],
    });
  }
  if ((state.backed & BACKED.audio) !== 0) {
    modules.push({
      type: 'audio',
      instance: 0,
      version: '1.0',
      fields: ['audio', 'level'],
      groups: ['media'],
      actions: ['audio'],
      assets: [],
    });
  }
  if ((state.backed & BACKED.playback) !== 0) {
    modules.push({
      type: 'playback',
      instance: 0,
      version: '1.0',
      fields: ['playback', 'muted', 'volume'],
      groups: ['media'],
      actions: ['playback', 'media'],
      assets: [],
    });
  }
  if ((state.backed & BACKED.camera) !== 0) {
    modules.push({
      type: 'camera',
      instance: 0,
      version: '1.0',
      fields: ['backed'],
      groups: ['media'],
      actions: ['media'],
      assets: ['/ws/video'],
    });
  }
  if ((state.backed & BACKED.recording) !== 0) {
    modules.push({
      type: 'recording',
      instance: 0,
      version: '1.0',
      fields: ['recordings'],
      groups: ['media'],
      actions: ['recording'],
      assets: [],
    });
  }
  if ((state.backed & BACKED.files) !== 0) {
    modules.push({
      type: 'files',
      instance: 0,
      version: '1.0',
      fields: ['backed', 'sensors', 'local_media'],
      groups: ['files'],
      actions: ['files'],
      assets: [],
    });
  }
  return modules;
}

/** Turns any manifest into views; version/API mismatch and unknown types degrade instead of failing. */
export function resolveManifest(manifest: Manifest | null, state: DeviceState | null): ResolvedManifest {
  const version = manifest?.version ?? 0;
  let reason: GenericReason | undefined;
  if (manifest) {
    if (manifest.version !== MANIFEST_VERSION) {
      reason = 'version';
    } else if (manifest.api !== MANIFEST_API) {
      reason = 'api';
    }
  }
  const supported = manifest === null ? true : reason === undefined;
  const raw = manifest?.modules ?? syntheticModules(state);
  const seen = new Map<string, number>();
  const modules: ResolvedModule[] = raw.map((module) => {
    const base = `${module.type}:${module.instance}`;
    const count = seen.get(base) ?? 0;
    seen.set(base, count + 1);
    const key = count === 0 ? base : `${base}#${count}`;
    const view = supported ? (MODULE_VIEW[module.type] ?? null) : null;
    if (view !== null) {
      return { module, key, view, generic: false, labelKey: VIEW_LABEL[view] };
    }
    return {
      module,
      key,
      view: null,
      generic: true,
      ...(supported ? { reason: 'unknown' as const } : reason ? { reason } : undefined),
    };
  });
  const views: View[] = [];
  const viewLabels: Partial<Record<View, string>> = {};
  for (const item of modules) {
    if (item.view && !views.includes(item.view)) {
      views.push(item.view);
      viewLabels[item.view] = VIEW_LABEL[item.view];
    }
  }
  return {
    version,
    supported,
    ...(reason ? { reason } : {}),
    modules,
    views,
    viewLabels,
  };
}

/** Whether the resolved modules advertise a given action on any instance of a module type. */
export function supportsAction(
  resolved: ResolvedManifest,
  type: string,
  action: string,
): boolean {
  return resolved.modules.some(
    (item) => item.module.type === type && item.module.actions.includes(action),
  );
}

/** Fields a collapsed device row needs for its live summary and compact controls. */
export const SUMMARY_FIELDS = [
  'page',
  'link',
  'roles',
  'backed',
  'lights',
  'display',
  'backlight',
  'glow',
  'audio',
  'playback',
  'muted',
  'dropped',
  'health',
  'input',
  'motion',
  'level',
  'volume',
  'recordings',
  'server',
  'sensors',
] as const;

export function fieldsForModule(module: ManifestModule): string[] | null {
  const known = new Set<string>([...KNOWN_FIELDS, ...REMOTE_FIELDS]);
  const fields = module.fields.filter((field) => known.has(field));
  return fields.length > 0 ? fields : null;
}

export function fieldsForView(view: View): string[] | null {
  return VIEW_FIELDS[view];
}
