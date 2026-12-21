const AUDIO_EXTENSIONS = new Set([
  'aac',
  'aif',
  'aiff',
  'caf',
  'flac',
  'm4a',
  'm4b',
  'mp3',
  'oga',
  'ogg',
  'opus',
  'wav',
  'weba',
  'webm',
]);

export interface HandlePermission {
  queryPermission?: (descriptor?: {
    mode?: 'read' | 'readwrite';
  }) => Promise<PermissionState>;
  requestPermission?: (descriptor?: {
    mode?: 'read' | 'readwrite';
  }) => Promise<PermissionState>;
}

export type PermissionHandle = FileSystemHandle & HandlePermission;

export interface PickedHandleFile {
  file: File;
  handle: FileSystemFileHandle;
  root?: { handle: FileSystemDirectoryHandle; relativePath: string };
}

export interface PickedSelection {
  files: PickedHandleFile[];
  ignored: number;
}

export function pickedPath(entry: PickedHandleFile): string {
  return entry.root
    ? `${entry.root.handle.name}/${entry.root.relativePath}`
    : entry.file.name;
}

interface PickerWindow {
  showOpenFilePicker?: (options?: {
    multiple?: boolean;
  }) => Promise<FileSystemFileHandle[]>;
  showDirectoryPicker?: (options?: {
    mode?: 'read' | 'readwrite';
  }) => Promise<FileSystemDirectoryHandle>;
}

function pickerWindow(): PickerWindow {
  return window as unknown as PickerWindow;
}

export function supportsFilePicker(): boolean {
  return (
    window.isSecureContext !== false &&
    typeof pickerWindow().showOpenFilePicker === 'function'
  );
}

export function supportsDirectoryPicker(): boolean {
  return (
    window.isSecureContext !== false &&
    typeof pickerWindow().showDirectoryPicker === 'function'
  );
}

export function isAudioName(name: string): boolean {
  const extension = name.split('.').pop()?.toLowerCase() ?? '';
  return AUDIO_EXTENSIONS.has(extension);
}

/** Folder pickers may leave `type` empty, so the extension is the second signal. */
export function isAudioFile(file: File): boolean {
  return file.type.startsWith('audio/') || isAudioName(file.name);
}

export function trackPath(file: File): string {
  const relative = (file as File & { webkitRelativePath?: string })
    .webkitRelativePath;
  return relative || file.name;
}

export function compareTracks(
  left: { path: string },
  right: { path: string },
): number {
  return left.path.localeCompare(right.path, undefined, {
    numeric: true,
    sensitivity: 'base',
  });
}

export function isPickerAbort(error: unknown): boolean {
  return (
    typeof error === 'object' &&
    error !== null &&
    'name' in error &&
    (error as { name?: unknown }).name === 'AbortError'
  );
}

async function walkDirectory(
  root: FileSystemDirectoryHandle,
  dir: FileSystemDirectoryHandle,
  prefix: string,
  entries: PickedHandleFile[],
  ignored: { count: number },
): Promise<void> {
  for await (const [name, entry] of dir.entries()) {
    const relativePath = prefix === '' ? name : `${prefix}/${name}`;
    if (entry.kind === 'directory') {
      await walkDirectory(
        root,
        entry as FileSystemDirectoryHandle,
        relativePath,
        entries,
        ignored,
      );
      continue;
    }
    if (!isAudioName(name)) {
      ignored.count += 1;
      continue;
    }
    const handle = entry as FileSystemFileHandle;
    try {
      const file = await handle.getFile();
      entries.push({
        file,
        handle,
        root: { handle: root, relativePath },
      });
    } catch {
      ignored.count += 1;
    }
  }
}

/** Picks audio files through File System Access; null when cancelled or unsupported. */
export async function pickAudioFiles(): Promise<PickedSelection | null> {
  const picker = pickerWindow().showOpenFilePicker;
  if (!picker) {
    return null;
  }
  try {
    const handles = await picker({ multiple: true });
    const files: PickedHandleFile[] = [];
    let ignored = 0;
    for (const handle of handles) {
      if (!isAudioName(handle.name)) {
        ignored += 1;
        continue;
      }
      const file = await handle.getFile();
      files.push({ file, handle });
    }
    files.sort((left, right) =>
      compareTracks({ path: pickedPath(left) }, { path: pickedPath(right) }),
    );
    return { files, ignored };
  } catch (error) {
    if (isPickerAbort(error)) {
      return null;
    }
    throw error;
  }
}

/** Picks a folder through File System Access; null when cancelled or unsupported. */
export async function pickAudioDirectory(): Promise<PickedSelection | null> {
  const picker = pickerWindow().showDirectoryPicker;
  if (!picker) {
    return null;
  }
  try {
    const root = await picker({ mode: 'read' });
    const entries: PickedHandleFile[] = [];
    const ignored = { count: 0 };
    await walkDirectory(root, root, '', entries, ignored);
    entries.sort((left, right) =>
      compareTracks({ path: pickedPath(left) }, { path: pickedPath(right) }),
    );
    return { files: entries, ignored: ignored.count };
  } catch (error) {
    if (isPickerAbort(error)) {
      return null;
    }
    throw error;
  }
}
