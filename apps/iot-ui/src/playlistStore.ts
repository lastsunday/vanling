import { sha256 } from '@noble/hashes/sha2.js';
import { isAudioName } from './playlistFiles';

export type PlayMode = 'order' | 'repeat-all' | 'repeat-one' | 'shuffle';
export type TrackAvailability = 'ready' | 'needs-permission' | 'missing';

export interface PlaylistAddInput {
  id: number;
  name: string;
  path: string;
  file: File;
  handle?: FileSystemFileHandle;
  root?: { handle: FileSystemDirectoryHandle; relativePath: string };
}

export interface PlaylistMetaInput {
  nextTrackId: number;
  playMode: PlayMode;
  currentTrackId: number | null;
  selectedTrackId: number | null;
}

export interface StoredPlaylistTrack {
  id: number;
  name: string;
  path: string;
  contentId: string;
  rootId?: string;
  relativePath?: string;
}

export interface LoadedTrack extends StoredPlaylistTrack {
  availability: TrackAvailability;
  file: File | null;
}

export interface LoadedPlaylist extends PlaylistMetaInput {
  revision: number;
  tracks: LoadedTrack[];
}

export interface ResolvedTrack {
  availability: TrackAvailability;
  file: File | null;
}

export interface PlaylistPersistence {
  readonly available: boolean;
  load(deviceId: string): Promise<LoadedPlaylist>;
  add(
    deviceId: string,
    expectedRevision: number,
    meta: PlaylistMetaInput,
    inputs: readonly PlaylistAddInput[],
  ): Promise<number>;
  updateMeta(
    deviceId: string,
    expectedRevision: number,
    meta: PlaylistMetaInput,
  ): Promise<number>;
  removeTrack(
    deviceId: string,
    expectedRevision: number,
    trackId: number,
    meta: PlaylistMetaInput,
  ): Promise<number>;
  /** `expectedRevision: null` forces removal, used when the device itself is removed. */
  clear(deviceId: string, expectedRevision: number | null): Promise<number>;
  authorize(deviceId: string, trackId: number): Promise<ResolvedTrack>;
}

export class PlaylistConflictError extends Error {
  constructor() {
    super('playlist changed in another tab');
    this.name = 'PlaylistConflictError';
  }
}

export interface PlaylistRecord extends PlaylistMetaInput {
  deviceId: string;
  version: 2;
  revision: number;
  tracks: StoredPlaylistTrack[];
}

export interface ContentRecord {
  id: string;
  kind: 'handle' | 'blob';
  refs: number;
  size: number;
  lastModified: number;
  type: string;
}

export interface PayloadRecord {
  id: string;
  kind: 'handle' | 'blob';
  handle?: FileSystemFileHandle;
  blob?: Blob;
}

export interface RootRecord {
  id: string;
  refs: number;
  handle: FileSystemDirectoryHandle;
}

export interface StoragePlan {
  deviceId: string;
  expectedRevision: number;
  playlist: PlaylistRecord | null;
  putContents?: ContentRecord[];
  putPayloads?: PayloadRecord[];
  putRoots?: RootRecord[];
  deleteContents?: string[];
  deletePayloads?: string[];
  deleteRoots?: string[];
}

export interface PlaylistStorage {
  readPlaylist(deviceId: string): Promise<PlaylistRecord | null>;
  readContents(ids: readonly string[]): Promise<Array<ContentRecord | undefined>>;
  readPayloads(ids: readonly string[]): Promise<Array<PayloadRecord | undefined>>;
  readRoots(ids: readonly string[]): Promise<Array<RootRecord | undefined>>;
  listDedupe(): Promise<{
    contents: ContentRecord[];
    handlePayloads: PayloadRecord[];
    roots: RootRecord[];
  }>;
  commit(plan: StoragePlan): Promise<void>;
}

const DB_NAME = 'vanling-iot-playlist-v2';
const DB_VERSION = 2;
const STORES = ['playlists', 'contents', 'payloads', 'roots'] as const;
const LOCK_NAME = 'vanling-iot-playlist-v2';
const EMPTY_META: PlaylistMetaInput = {
  nextTrackId: 1,
  playMode: 'order',
  currentTrackId: null,
  selectedTrackId: null,
};

function bytesToHex(bytes: Uint8Array): string {
  let hex = '';
  for (const byte of bytes) {
    hex += byte.toString(16).padStart(2, '0');
  }
  return hex;
}

/** Streams the file through incremental SHA-256 without buffering the whole payload. */
export async function sha256Blob(file: Blob): Promise<string> {
  const hash = sha256.create();
  if (typeof file.stream === 'function') {
    const reader = file.stream().getReader();
    try {
      for (;;) {
        const { done, value } = await reader.read();
        if (done) {
          break;
        }
        if (value) {
          hash.update(value);
        }
      }
    } finally {
      reader.releaseLock();
    }
  } else {
    hash.update(new Uint8Array(await file.arrayBuffer()));
  }
  return bytesToHex(hash.digest());
}

function newId(prefix: string): string {
  const random =
    typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID()
      : `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`;
  return `${prefix}-${random}`;
}

async function sameEntry(
  left: FileSystemHandle,
  right: FileSystemHandle,
): Promise<boolean> {
  try {
    return await left.isSameEntry(right);
  } catch {
    return false;
  }
}

interface PermissionDescription {
  mode: 'read';
}

interface PermissionHandle {
  queryPermission?: (
    descriptor?: PermissionDescription,
  ) => Promise<PermissionState>;
  requestPermission?: (
    descriptor?: PermissionDescription,
  ) => Promise<PermissionState>;
}

async function queryReadPermission(
  handle: FileSystemHandle,
): Promise<PermissionState> {
  const support = handle as FileSystemHandle & PermissionHandle;
  if (typeof support.queryPermission !== 'function') {
    return 'granted';
  }
  try {
    return await support.queryPermission({ mode: 'read' });
  } catch {
    return 'denied';
  }
}

async function requestReadPermission(
  handle: FileSystemHandle,
): Promise<boolean> {
  const support = handle as FileSystemHandle & PermissionHandle;
  if (typeof support.requestPermission !== 'function') {
    return true;
  }
  try {
    return (await support.requestPermission({ mode: 'read' })) === 'granted';
  } catch {
    return false;
  }
}

async function resolveDirectoryFile(
  root: FileSystemDirectoryHandle,
  relativePath: string,
): Promise<File> {
  const parts = relativePath.split('/').filter((part) => part.length > 0);
  if (parts.length === 0) {
    throw new Error('playlist entry has an empty relative path');
  }
  let directory = root;
  for (let index = 0; index < parts.length - 1; index += 1) {
    directory = await directory.getDirectoryHandle(parts[index]!);
  }
  const handle = await directory.getFileHandle(parts[parts.length - 1]!);
  return handle.getFile();
}

function fileFromBlob(track: StoredPlaylistTrack, content: ContentRecord, blob: Blob): File {
  return new File([blob], track.name, {
    type: content.type || (isAudioName(track.name) ? 'audio/*' : ''),
    lastModified: content.lastModified,
  });
}

function accessHandleFor(
  track: StoredPlaylistTrack,
  content: ContentRecord,
  payload: PayloadRecord | undefined,
  root: RootRecord | undefined,
): FileSystemHandle | null {
  if (content.kind === 'blob') {
    return null;
  }
  if (track.rootId) {
    return root?.handle ?? null;
  }
  return payload?.kind === 'handle' ? (payload.handle ?? null) : null;
}

interface TrackData {
  content: ContentRecord;
  payload: PayloadRecord | undefined;
  root: RootRecord | undefined;
}

async function resolveTrack(
  track: StoredPlaylistTrack,
  data: TrackData,
  permission: PermissionState,
): Promise<ResolvedTrack> {
  if (data.content.kind === 'blob') {
    if (data.payload?.kind !== 'blob' || !data.payload.blob) {
      return { availability: 'missing', file: null };
    }
    try {
      return {
        availability: 'ready',
        file: fileFromBlob(track, data.content, data.payload.blob),
      };
    } catch {
      return { availability: 'missing', file: null };
    }
  }
  if (permission !== 'granted') {
    return { availability: 'needs-permission', file: null };
  }
  try {
    if (track.rootId) {
      if (!data.root || !track.relativePath) {
        return { availability: 'missing', file: null };
      }
      return {
        availability: 'ready',
        file: await resolveDirectoryFile(data.root.handle, track.relativePath),
      };
    }
    if (data.payload?.kind !== 'handle' || !data.payload.handle) {
      return { availability: 'missing', file: null };
    }
    return { availability: 'ready', file: await data.payload.handle.getFile() };
  } catch {
    return { availability: 'missing', file: null };
  }
}

function metaOf(record: PlaylistMetaInput): PlaylistMetaInput {
  return {
    nextTrackId: record.nextTrackId,
    playMode: record.playMode,
    currentTrackId: record.currentTrackId,
    selectedTrackId: record.selectedTrackId,
  };
}

function sameMeta(left: PlaylistMetaInput, right: PlaylistMetaInput): boolean {
  return (
    left.nextTrackId === right.nextTrackId &&
    left.playMode === right.playMode &&
    left.currentTrackId === right.currentTrackId &&
    left.selectedTrackId === right.selectedTrackId
  );
}

export class PlaylistRepository implements PlaylistPersistence {
  readonly available = true;
  private localQueue: Promise<unknown> = Promise.resolve();

  constructor(private readonly storage: PlaylistStorage) {}

  private withLock<T>(work: () => Promise<T>): Promise<T> {
    const locks =
      typeof navigator !== 'undefined'
        ? (navigator as Navigator & {
            locks?: {
              request?: (
                name: string,
                callback: () => Promise<T>,
              ) => Promise<T>;
            };
          }).locks
        : undefined;
    if (typeof locks?.request === 'function') {
      return locks.request(LOCK_NAME, work);
    }
    const next = this.localQueue.then(work, work);
    this.localQueue = next.catch(() => undefined);
    return next;
  }

  private async assertRevision(
    deviceId: string,
    expectedRevision: number,
  ): Promise<PlaylistRecord | null> {
    const existing = await this.storage.readPlaylist(deviceId);
    if ((existing?.revision ?? 0) !== expectedRevision) {
      throw new PlaylistConflictError();
    }
    return existing;
  }

  private async readTrackData(
    track: StoredPlaylistTrack,
  ): Promise<TrackData | null> {
    const [content] = await this.storage.readContents([track.contentId]);
    if (!content) {
      return null;
    }
    const [payload] = await this.storage.readPayloads([track.contentId]);
    const rootId = track.rootId;
    const root = rootId
      ? (await this.storage.readRoots([rootId]))[0]
      : undefined;
    return { content, payload, root };
  }

  private async loadRecord(record: PlaylistRecord | null): Promise<LoadedPlaylist> {
    if (!record) {
      return {
        revision: 0,
        tracks: [],
        ...EMPTY_META,
      };
    }
    const contentIds = [...new Set(record.tracks.map((track) => track.contentId))];
    const rootIds = [
      ...new Set(
        record.tracks
          .map((track) => track.rootId)
          .filter((id): id is string => typeof id === 'string'),
      ),
    ];
    const [contents, payloads, roots] = await Promise.all([
      this.storage.readContents(contentIds),
      this.storage.readPayloads(contentIds),
      this.storage.readRoots(rootIds),
    ]);
    const contentMap = new Map(contentIds.map((id, index) => [id, contents[index]]));
    const payloadMap = new Map(contentIds.map((id, index) => [id, payloads[index]]));
    const rootMap = new Map(rootIds.map((id, index) => [id, roots[index]]));
    const permissionCache = new Map<string, PermissionState>();
    const fileCache = new Map<string, File | null>();
    const tracks: LoadedTrack[] = [];
    for (const track of record.tracks) {
      const content = contentMap.get(track.contentId);
      if (!content) {
        tracks.push({ ...track, availability: 'missing', file: null });
        continue;
      }
      const payload = payloadMap.get(track.contentId);
      const root = track.rootId ? rootMap.get(track.rootId) : undefined;
      if (content.kind === 'blob') {
        const resolved = await resolveTrack(
          track,
          { content, payload, root },
          'granted',
        );
        tracks.push({ ...track, ...resolved });
        continue;
      }
      const access = accessHandleFor(track, content, payload, root);
      if (!access) {
        tracks.push({ ...track, availability: 'missing', file: null });
        continue;
      }
      const permissionKey = track.rootId
        ? `root:${track.rootId}`
        : `content:${track.contentId}`;
      let permission = permissionCache.get(permissionKey);
      if (!permission) {
        permission = await queryReadPermission(access);
        permissionCache.set(permissionKey, permission);
      }
      if (permission !== 'granted') {
        tracks.push({ ...track, availability: 'needs-permission', file: null });
        continue;
      }
      const fileKey = `${track.contentId}:${track.relativePath ?? ''}`;
      if (fileCache.has(fileKey)) {
        const file = fileCache.get(fileKey) ?? null;
        tracks.push({
          ...track,
          availability: file ? 'ready' : 'missing',
          file,
        });
        continue;
      }
      const resolved = await resolveTrack(
        track,
        { content, payload, root },
        permission,
      );
      fileCache.set(fileKey, resolved.file);
      tracks.push({ ...track, ...resolved });
    }
    return {
      revision: record.revision,
      ...metaOf(record),
      tracks,
    };
  }

  async load(deviceId: string): Promise<LoadedPlaylist> {
    return this.withLock(async () => {
      const record = await this.storage.readPlaylist(deviceId);
      return this.loadRecord(record);
    });
  }

  async add(
    deviceId: string,
    expectedRevision: number,
    meta: PlaylistMetaInput,
    inputs: readonly PlaylistAddInput[],
  ): Promise<number> {
    if (inputs.length === 0) {
      return expectedRevision;
    }
    const hashes = await Promise.all(
      inputs.map((input) =>
        input.handle ? Promise.resolve(null) : sha256Blob(input.file),
      ),
    );
    return this.withLock(async () => {
      const existing = await this.assertRevision(deviceId, expectedRevision);
      const dedupe = await this.storage.listDedupe();
      const contents = new Map(
        dedupe.contents.map((content) => [content.id, { ...content }]),
      );
      const roots = new Map(
        dedupe.roots.map((root) => [root.id, { ...root }]),
      );
      const payloads = new Map(
        dedupe.handlePayloads.map((payload) => [payload.id, payload]),
      );
      const dirtyContents = new Set<string>();
      const dirtyRoots = new Set<string>();
      const putPayloads = new Map<string, PayloadRecord>();
      const handleCandidates = dedupe.handlePayloads
        .filter((payload) => payload.handle)
        .map((payload) => ({ id: payload.id, handle: payload.handle! }));
      const rootCandidates = dedupe.roots.map((root) => ({
        id: root.id,
        handle: root.handle,
      }));
      const newTracks: StoredPlaylistTrack[] = [];

      for (let index = 0; index < inputs.length; index += 1) {
        const input = inputs[index]!;
        let contentId: string;
        if (input.handle) {
          let matched: string | undefined;
          for (const candidate of handleCandidates) {
            if (await sameEntry(input.handle, candidate.handle)) {
              matched = candidate.id;
              break;
            }
          }
          if (matched) {
            contentId = matched;
            if (!payloads.has(matched)) {
              putPayloads.set(matched, {
                id: matched,
                kind: 'handle',
                handle: input.handle,
              });
              payloads.set(matched, {
                id: matched,
                kind: 'handle',
                handle: input.handle,
              });
            }
          } else {
            contentId = newId('handle');
            handleCandidates.push({ id: contentId, handle: input.handle });
            contents.set(contentId, {
              id: contentId,
              kind: 'handle',
              refs: 0,
              size: input.file.size,
              lastModified: input.file.lastModified,
              type: input.file.type,
            });
            const payload: PayloadRecord = {
              id: contentId,
              kind: 'handle',
              handle: input.handle,
            };
            payloads.set(contentId, payload);
            putPayloads.set(contentId, payload);
          }
        } else {
          const hash = hashes[index];
          if (!hash) {
            throw new Error('missing blob hash');
          }
          contentId = `sha256-${hash}`;
          if (!contents.has(contentId)) {
            contents.set(contentId, {
              id: contentId,
              kind: 'blob',
              refs: 0,
              size: input.file.size,
              lastModified: input.file.lastModified,
              type: input.file.type,
            });
            putPayloads.set(contentId, {
              id: contentId,
              kind: 'blob',
              blob: input.file,
            });
          }
        }
        const content = contents.get(contentId)!;
        content.refs += 1;
        dirtyContents.add(contentId);

        let rootId: string | undefined;
        if (input.root) {
          for (const candidate of rootCandidates) {
            if (await sameEntry(input.root.handle, candidate.handle)) {
              rootId = candidate.id;
              break;
            }
          }
          if (!rootId) {
            rootId = newId('root');
            rootCandidates.push({ id: rootId, handle: input.root.handle });
            roots.set(rootId, {
              id: rootId,
              refs: 0,
              handle: input.root.handle,
            });
          }
          const root = roots.get(rootId)!;
          root.refs += 1;
          dirtyRoots.add(rootId);
        }

        newTracks.push({
          id: input.id,
          name: input.name,
          path: input.path,
          contentId,
          ...(rootId
            ? { rootId, relativePath: input.root!.relativePath }
            : {}),
        });
      }

      const record: PlaylistRecord = {
        deviceId,
        version: 2,
        revision: (existing?.revision ?? 0) + 1,
        ...meta,
        tracks: [...(existing?.tracks ?? []), ...newTracks],
      };
      await this.storage.commit({
        deviceId,
        expectedRevision,
        playlist: record,
        putContents: [...dirtyContents].map((id) => contents.get(id)!),
        putPayloads: [...putPayloads.values()],
        putRoots: [...dirtyRoots].map((id) => roots.get(id)!),
      });
      return record.revision;
    });
  }

  async updateMeta(
    deviceId: string,
    expectedRevision: number,
    meta: PlaylistMetaInput,
  ): Promise<number> {
    return this.withLock(async () => {
      const existing = await this.assertRevision(deviceId, expectedRevision);
      if (!existing) {
        return 0;
      }
      if (sameMeta(existing, meta)) {
        return existing.revision;
      }
      const next: PlaylistRecord = {
        ...existing,
        ...meta,
        revision: existing.revision + 1,
      };
      await this.storage.commit({
        deviceId,
        expectedRevision,
        playlist: next,
      });
      return next.revision;
    });
  }

  async removeTrack(
    deviceId: string,
    expectedRevision: number,
    trackId: number,
    meta: PlaylistMetaInput,
  ): Promise<number> {
    return this.withLock(async () => {
      const existing = await this.assertRevision(deviceId, expectedRevision);
      if (!existing) {
        return 0;
      }
      const track = existing.tracks.find((item) => item.id === trackId);
      if (!track) {
        return existing.revision;
      }
      const [content] = await this.storage.readContents([track.contentId]);
      const putContents: ContentRecord[] = [];
      const putPayloads: PayloadRecord[] = [];
      const deleteContents: string[] = [];
      const deletePayloads: string[] = [];
      if (content) {
        const refs = content.refs - 1;
        if (refs > 0) {
          putContents.push({ ...content, refs });
        } else {
          deleteContents.push(content.id);
          deletePayloads.push(content.id);
        }
      }
      const putRoots: RootRecord[] = [];
      const deleteRoots: string[] = [];
      if (track.rootId) {
        const [root] = await this.storage.readRoots([track.rootId]);
        if (root) {
          const refs = root.refs - 1;
          if (refs > 0) {
            putRoots.push({ ...root, refs });
          } else {
            deleteRoots.push(root.id);
          }
        }
      }
      const tracks = existing.tracks.filter((item) => item.id !== trackId);
      if (tracks.length === 0) {
        await this.storage.commit({
          deviceId,
          expectedRevision,
          playlist: null,
          putContents,
          putPayloads,
          putRoots,
          deleteContents,
          deletePayloads,
          deleteRoots,
        });
        return 0;
      }
      const next: PlaylistRecord = {
        ...existing,
        ...meta,
        revision: existing.revision + 1,
        tracks,
      };
      await this.storage.commit({
        deviceId,
        expectedRevision,
        playlist: next,
        putContents,
        putPayloads,
        putRoots,
        deleteContents,
        deletePayloads,
        deleteRoots,
      });
      return next.revision;
    });
  }

  async clear(
    deviceId: string,
    expectedRevision: number | null,
  ): Promise<number> {
    return this.withLock(async () => {
      for (;;) {
        const existing = await this.storage.readPlaylist(deviceId);
        if (!existing) {
          return 0;
        }
        if (
          expectedRevision !== null &&
          existing.revision !== expectedRevision
        ) {
          throw new PlaylistConflictError();
        }
        const contentIds = [
          ...new Set(existing.tracks.map((track) => track.contentId)),
        ];
        const rootIds = [
          ...new Set(
            existing.tracks
              .map((track) => track.rootId)
              .filter((id): id is string => typeof id === 'string'),
          ),
        ];
        const [contents, roots] = await Promise.all([
          this.storage.readContents(contentIds),
          this.storage.readRoots(rootIds),
        ]);
        const contentMap = new Map(
          contentIds.map((id, index) => [id, contents[index]]),
        );
        const rootMap = new Map(
          rootIds.map((id, index) => [id, roots[index]]),
        );
        const putContents: ContentRecord[] = [];
        const deleteContents: string[] = [];
        const deletePayloads: string[] = [];
        const putRoots: RootRecord[] = [];
        const deleteRoots: string[] = [];
        for (const track of existing.tracks) {
          const content = contentMap.get(track.contentId);
          if (!content) {
            continue;
          }
          content.refs -= 1;
          if (content.refs <= 0) {
            if (!deleteContents.includes(content.id)) {
              deleteContents.push(content.id);
              deletePayloads.push(content.id);
            }
          }
        }
        for (const content of contentMap.values()) {
          if (content && content.refs > 0) {
            putContents.push({ ...content });
          }
        }
        for (const track of existing.tracks) {
          if (!track.rootId) {
            continue;
          }
          const root = rootMap.get(track.rootId);
          if (!root) {
            continue;
          }
          root.refs -= 1;
          if (root.refs <= 0) {
            if (!deleteRoots.includes(root.id)) {
              deleteRoots.push(root.id);
            }
          }
        }
        for (const root of rootMap.values()) {
          if (root && root.refs > 0) {
            putRoots.push({ ...root });
          }
        }
        try {
          await this.storage.commit({
            deviceId,
            expectedRevision: existing.revision,
            playlist: null,
            putContents,
            putPayloads: [],
            putRoots,
            deleteContents,
            deletePayloads,
            deleteRoots,
          });
          return 0;
        } catch (error) {
          if (
            expectedRevision === null &&
            error instanceof PlaylistConflictError
          ) {
            continue;
          }
          throw error;
        }
      }
    });
  }

  async authorize(deviceId: string, trackId: number): Promise<ResolvedTrack> {
    const record = await this.storage.readPlaylist(deviceId);
    const track = record?.tracks.find((item) => item.id === trackId);
    if (!track) {
      return { availability: 'missing', file: null };
    }
    const data = await this.readTrackData(track);
    if (!data) {
      return { availability: 'missing', file: null };
    }
    if (data.content.kind === 'blob') {
      return resolveTrack(track, data, 'granted');
    }
    const access = accessHandleFor(track, data.content, data.payload, data.root);
    if (!access) {
      return { availability: 'missing', file: null };
    }
    let permission = await queryReadPermission(access);
    if (permission !== 'granted') {
      permission = (await requestReadPermission(access))
        ? 'granted'
        : 'denied';
    }
    if (permission !== 'granted') {
      return { availability: 'needs-permission', file: null };
    }
    return resolveTrack(track, data, 'granted');
  }
}

class IdbPlaylistStorage implements PlaylistStorage {
  private readonly dbPromise: Promise<IDBDatabase>;

  constructor() {
    this.dbPromise = this.open();
  }

  private open(): Promise<IDBDatabase> {
    return new Promise((resolve, reject) => {
      const open = indexedDB.open(DB_NAME, DB_VERSION);
      open.onupgradeneeded = () => {
        const db = open.result;
        if (!db.objectStoreNames.contains('playlists')) {
          db.createObjectStore('playlists', { keyPath: 'deviceId' });
        }
        if (!db.objectStoreNames.contains('contents')) {
          db.createObjectStore('contents', { keyPath: 'id' });
        }
        if (!db.objectStoreNames.contains('payloads')) {
          db.createObjectStore('payloads', { keyPath: 'id' });
        }
        if (!db.objectStoreNames.contains('roots')) {
          db.createObjectStore('roots', { keyPath: 'id' });
        }
      };
      open.onsuccess = () => resolve(open.result);
      open.onerror = () =>
        reject(open.error ?? new Error('playlist database failed to open'));
    });
  }

  private async db(): Promise<IDBDatabase> {
    return this.dbPromise;
  }

  private request<T>(request: IDBRequest<T>): Promise<T> {
    return new Promise((resolve, reject) => {
      request.onsuccess = () => resolve(request.result);
      request.onerror = () =>
        reject(request.error ?? new Error('playlist request failed'));
    });
  }

  private done(tx: IDBTransaction): Promise<void> {
    return new Promise((resolve, reject) => {
      tx.oncomplete = () => resolve();
      tx.onabort = () =>
        reject(tx.error ?? new Error('playlist transaction aborted'));
      tx.onerror = () =>
        reject(tx.error ?? new Error('playlist transaction failed'));
    });
  }

  async readPlaylist(deviceId: string): Promise<PlaylistRecord | null> {
    const db = await this.db();
    const tx = db.transaction('playlists', 'readonly');
    const [record] = await Promise.all([
      this.request(
        tx.objectStore('playlists').get(deviceId) as IDBRequest<
          PlaylistRecord | undefined
        >,
      ),
      this.done(tx),
    ]);
    return record ?? null;
  }

  private async readIds<T>(
    store: 'contents' | 'payloads' | 'roots',
    ids: readonly string[],
  ): Promise<Array<T | undefined>> {
    if (ids.length === 0) {
      return [];
    }
    const db = await this.db();
    const tx = db.transaction(store, 'readonly');
    const objectStore = tx.objectStore(store);
    const values = await Promise.all([
      ...ids.map((id) => this.request(objectStore.get(id) as IDBRequest<T | undefined>)),
      this.done(tx).then(() => undefined),
    ]);
    return values.slice(0, ids.length) as Array<T | undefined>;
  }

  async readContents(ids: readonly string[]): Promise<Array<ContentRecord | undefined>> {
    return this.readIds<ContentRecord>('contents', ids);
  }

  async readPayloads(ids: readonly string[]): Promise<Array<PayloadRecord | undefined>> {
    return this.readIds<PayloadRecord>('payloads', ids);
  }

  async readRoots(ids: readonly string[]): Promise<Array<RootRecord | undefined>> {
    return this.readIds<RootRecord>('roots', ids);
  }

  async listDedupe(): Promise<{
    contents: ContentRecord[];
    handlePayloads: PayloadRecord[];
    roots: RootRecord[];
  }> {
    const db = await this.db();
    const tx = db.transaction(['contents', 'roots'], 'readonly');
    const contentsRequest = tx.objectStore('contents').getAll() as IDBRequest<
      ContentRecord[]
    >;
    const rootsRequest = tx.objectStore('roots').getAll() as IDBRequest<
      RootRecord[]
    >;
    const [contents, roots] = await Promise.all([
      this.request(contentsRequest),
      this.request(rootsRequest),
      this.done(tx).then(() => undefined),
    ]);
    const handleIds = contents
      .filter((content) => content.kind === 'handle')
      .map((content) => content.id);
    const payloads = await this.readPayloads(handleIds);
    return {
      contents,
      handlePayloads: payloads.filter(
        (payload): payload is PayloadRecord =>
          payload !== undefined && payload.kind === 'handle',
      ),
      roots,
    };
  }

  async commit(plan: StoragePlan): Promise<void> {
    const db = await this.db();
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction([...STORES], 'readwrite');
      let settled = false;
      const fail = (error: unknown) => {
        if (!settled) {
          settled = true;
          reject(error);
        }
      };
      const succeed = () => {
        if (!settled) {
          settled = true;
          resolve();
        }
      };
      tx.oncomplete = succeed;
      tx.onabort = () => {
        if (settled) {
          return;
        }
        fail(
          conflict
            ? new PlaylistConflictError()
            : (tx.error ?? new Error('playlist transaction aborted')),
        );
      };
      tx.onerror = () => {
        // Individual request errors abort the transaction; onabort reports them.
      };
      let conflict = false;
      const playlists = tx.objectStore('playlists');
      const check = playlists.get(plan.deviceId) as IDBRequest<
        PlaylistRecord | undefined
      >;
      check.onerror = () => {
        try {
          tx.abort();
        } catch {
          // Transaction may already be inactive.
        }
        fail(check.error ?? new Error('playlist revision check failed'));
      };
      check.onsuccess = () => {
        const actual = check.result?.revision ?? 0;
        if (actual !== plan.expectedRevision) {
          conflict = true;
          try {
            tx.abort();
          } catch {
            // Transaction may already be inactive.
          }
          fail(new PlaylistConflictError());
          return;
        }
        try {
          if (plan.playlist) {
            playlists.put(plan.playlist);
          } else {
            playlists.delete(plan.deviceId);
          }
          const contents = tx.objectStore('contents');
          for (const record of plan.putContents ?? []) {
            contents.put(record);
          }
          for (const id of plan.deleteContents ?? []) {
            contents.delete(id);
          }
          const payloads = tx.objectStore('payloads');
          for (const record of plan.putPayloads ?? []) {
            payloads.put(record);
          }
          for (const id of plan.deletePayloads ?? []) {
            payloads.delete(id);
          }
          const roots = tx.objectStore('roots');
          for (const record of plan.putRoots ?? []) {
            roots.put(record);
          }
          for (const id of plan.deleteRoots ?? []) {
            roots.delete(id);
          }
        } catch (error) {
          fail(error);
          try {
            tx.abort();
          } catch {
            // Transaction may already be inactive.
          }
        }
      };
    });
  }
}

class UnavailablePlaylistPersistence implements PlaylistPersistence {
  readonly available = false;

  async load(): Promise<LoadedPlaylist> {
    return { revision: 0, tracks: [], ...EMPTY_META };
  }

  async add(
    _deviceId: string,
    expectedRevision: number,
  ): Promise<number> {
    return expectedRevision;
  }

  async updateMeta(
    _deviceId: string,
    expectedRevision: number,
  ): Promise<number> {
    return expectedRevision;
  }

  async removeTrack(
    _deviceId: string,
    expectedRevision: number,
  ): Promise<number> {
    return expectedRevision;
  }

  async clear(): Promise<number> {
    return 0;
  }

  async authorize(): Promise<ResolvedTrack> {
    return { availability: 'missing', file: null };
  }
}

let defaultStore: PlaylistPersistence | null = null;

export function defaultPlaylistPersistence(): PlaylistPersistence {
  if (!defaultStore) {
    defaultStore =
      typeof indexedDB === 'undefined'
        ? new UnavailablePlaylistPersistence()
        : new PlaylistRepository(new IdbPlaylistStorage());
  }
  return defaultStore;
}
