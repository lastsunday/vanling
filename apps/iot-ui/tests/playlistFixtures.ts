import {
  PlaylistConflictError,
  type ContentRecord,
  type PayloadRecord,
  type PlaylistAddInput,
  type PlaylistMetaInput,
  PlaylistRecord,
  type PlaylistStorage,
  type RootRecord,
  type StoragePlan,
} from '../src/playlistStore';

function clonePlaylist(record: PlaylistRecord): PlaylistRecord {
  return {
    ...record,
    tracks: record.tracks.map((track) => ({ ...track })),
  };
}

export class MemoryPlaylistStorage implements PlaylistStorage {
  readonly playlists = new Map<string, PlaylistRecord>();
  readonly contents = new Map<string, ContentRecord>();
  readonly payloads = new Map<string, PayloadRecord>();
  readonly roots = new Map<string, RootRecord>();

  async readPlaylist(deviceId: string): Promise<PlaylistRecord | null> {
    const record = this.playlists.get(deviceId);
    return record ? clonePlaylist(record) : null;
  }

  async readContents(
    ids: readonly string[],
  ): Promise<Array<ContentRecord | undefined>> {
    return ids.map((id) => {
      const record = this.contents.get(id);
      return record ? { ...record } : undefined;
    });
  }

  async readPayloads(
    ids: readonly string[],
  ): Promise<Array<PayloadRecord | undefined>> {
    return ids.map((id) => {
      const record = this.payloads.get(id);
      return record ? { ...record } : undefined;
    });
  }

  async readRoots(
    ids: readonly string[],
  ): Promise<Array<RootRecord | undefined>> {
    return ids.map((id) => {
      const record = this.roots.get(id);
      return record ? { ...record } : undefined;
    });
  }

  async listDedupe(): Promise<{
    contents: ContentRecord[];
    handlePayloads: PayloadRecord[];
    roots: RootRecord[];
  }> {
    return {
      contents: [...this.contents.values()].map((record) => ({ ...record })),
      handlePayloads: [...this.payloads.values()]
        .filter((record) => record.kind === 'handle')
        .map((record) => ({ ...record })),
      roots: [...this.roots.values()].map((record) => ({ ...record })),
    };
  }

  async commit(plan: StoragePlan): Promise<void> {
    const current = this.playlists.get(plan.deviceId);
    if ((current?.revision ?? 0) !== plan.expectedRevision) {
      throw new PlaylistConflictError();
    }
    if (plan.playlist) {
      this.playlists.set(plan.deviceId, clonePlaylist(plan.playlist));
    } else {
      this.playlists.delete(plan.deviceId);
    }
    for (const record of plan.putContents ?? []) {
      this.contents.set(record.id, { ...record });
    }
    for (const id of plan.deleteContents ?? []) {
      this.contents.delete(id);
    }
    for (const record of plan.putPayloads ?? []) {
      this.payloads.set(record.id, { ...record });
    }
    for (const id of plan.deletePayloads ?? []) {
      this.payloads.delete(id);
    }
    for (const record of plan.putRoots ?? []) {
      this.roots.set(record.id, { ...record });
    }
    for (const id of plan.deleteRoots ?? []) {
      this.roots.delete(id);
    }
  }
}

export class FakeFileHandle {
  readonly kind = 'file';
  readonly queryCalls: Array<{ mode?: string } | undefined> = [];
  readonly requestCalls: Array<{ mode?: string } | undefined> = [];

  constructor(
    readonly identity: string,
    readonly name: string,
    readonly content: File | Error,
    public permission: PermissionState = 'granted',
    private readonly grantOnRequest = true,
  ) {}

  async isSameEntry(other: unknown): Promise<boolean> {
    return other instanceof FakeFileHandle && other.identity === this.identity;
  }

  async getFile(): Promise<File> {
    if (this.content instanceof Error) {
      throw this.content;
    }
    return this.content;
  }

  async queryPermission(descriptor?: { mode?: 'read' | 'readwrite' }) {
    this.queryCalls.push(descriptor);
    return this.permission;
  }

  async requestPermission(descriptor?: { mode?: 'read' | 'readwrite' }) {
    this.requestCalls.push(descriptor);
    if (this.grantOnRequest) {
      this.permission = 'granted';
    }
    return this.permission;
  }
}

export class FakeDirectoryHandle {
  readonly kind = 'directory';
  readonly queryCalls: Array<{ mode?: string } | undefined> = [];
  readonly requestCalls: Array<{ mode?: string } | undefined> = [];

  constructor(
    readonly identity: string,
    readonly name: string,
    readonly children: Record<string, FakeDirectoryHandle | FakeFileHandle>,
    public permission: PermissionState = 'granted',
    private readonly grantOnRequest = true,
  ) {}

  async isSameEntry(other: unknown): Promise<boolean> {
    return (
      other instanceof FakeDirectoryHandle && other.identity === this.identity
    );
  }

  async queryPermission(descriptor?: { mode?: 'read' | 'readwrite' }) {
    this.queryCalls.push(descriptor);
    return this.permission;
  }

  async requestPermission(descriptor?: { mode?: 'read' | 'readwrite' }) {
    this.requestCalls.push(descriptor);
    if (this.grantOnRequest) {
      this.permission = 'granted';
    }
    return this.permission;
  }

  async getDirectoryHandle(name: string): Promise<FakeDirectoryHandle> {
    const child = this.children[name];
    if (!(child instanceof FakeDirectoryHandle)) {
      throw new Error(`missing directory ${name}`);
    }
    return child;
  }

  async getFileHandle(name: string): Promise<FakeFileHandle> {
    const child = this.children[name];
    if (!(child instanceof FakeFileHandle)) {
      throw new Error(`missing file ${name}`);
    }
    return child;
  }

  async *entries(): AsyncGenerator<
    [string, FakeDirectoryHandle | FakeFileHandle]
  > {
    for (const entry of Object.entries(this.children)) {
      yield entry;
    }
  }
}

export function asFileHandle(handle: FakeFileHandle): FileSystemFileHandle {
  return handle as unknown as FileSystemFileHandle;
}

export function asDirectoryHandle(
  handle: FakeDirectoryHandle,
): FileSystemDirectoryHandle {
  return handle as unknown as FileSystemDirectoryHandle;
}

export function makeFile(
  name: string,
  content: string,
  lastModified = 10,
): File {
  return new File([content], name, {
    type: 'audio/mpeg',
    lastModified,
  });
}

export function makeMeta(
  overrides: Partial<PlaylistMetaInput> = {},
): PlaylistMetaInput {
  return {
    nextTrackId: 100,
    playMode: 'order',
    currentTrackId: null,
    selectedTrackId: null,
    ...overrides,
  };
}

export function addInput(
  id: number,
  name: string,
  content: string | File,
  options: {
    path?: string;
    handle?: FileSystemFileHandle;
    root?: { handle: FileSystemDirectoryHandle; relativePath: string };
  } = {},
): PlaylistAddInput {
  const file = typeof content === 'string' ? makeFile(name, content) : content;
  return {
    id,
    name,
    path: options.path ?? name,
    file,
    ...(options.handle ? { handle: options.handle } : {}),
    ...(options.root ? { root: options.root } : {}),
  };
}
