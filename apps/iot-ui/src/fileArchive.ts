/** Plans selected files/folders through the device listing API and builds one browser ZIP. */

import type { FileEntry } from './fileProtocol';
import type { FileClient } from './files';
import { isVlrFile, prepareDownload } from './files';
import {
  ZIP_MAX_BYTES,
  ZIP_MAX_ENTRIES,
  ZipLimitError,
  ZipWriter,
} from './zipArchive';

export interface ArchiveProgress {
  phase: 'listing' | 'fetching' | 'converting' | 'packing';
  name: string;
  item: string;
  index: number;
  count: number;
  loaded: number;
  total: number;
}

export interface ArchiveOptions {
  convertRecordings: boolean;
  signal: AbortSignal;
  onProgress: (progress: ArchiveProgress) => void;
  /** Reuses a plan already shown to the user instead of listing the device again. */
  plan?: ArchivePlan;
}

export interface ArchiveResult {
  blob: Blob;
  name: string;
}

interface PlannedDirectory {
  path: string;
  modified?: string;
}

interface PlannedFile {
  entry: FileEntry;
  path: string;
}

export interface ArchivePlan {
  directories: PlannedDirectory[];
  files: PlannedFile[];
  totalBytes: number;
  convertibleCount: number;
}

function validEntryName(name: string): boolean {
  return (
    name.length > 0 &&
    name !== '.' &&
    name !== '..' &&
    !name.includes('/') &&
    !name.includes('\\')
  );
}

async function listAll(
  client: FileClient,
  path: string,
  signal: AbortSignal,
): Promise<FileEntry[]> {
  const entries: FileEntry[] = [];
  let cursor: number | undefined = 0;
  for (;;) {
    if (signal.aborted) {
      throw new DOMException('Aborted', 'AbortError');
    }
    const page = await client.list(path, cursor ?? 0, 100);
    entries.push(...page.entries);
    if (page.next === undefined || page.next === null) {
      return entries;
    }
    if (page.next === cursor) {
      throw new Error('the device returned a repeated directory cursor');
    }
    cursor = page.next;
  }
}

export async function planArchive(
  client: FileClient,
  targets: FileEntry[],
  signal: AbortSignal,
): Promise<ArchivePlan> {
  const plan: ArchivePlan = {
    directories: [],
    files: [],
    totalBytes: 0,
    convertibleCount: 0,
  };
  const seenFiles = new Set<string>();
  const seenDirs = new Set<string>();

  const addDirectory = (entry: FileEntry) => {
    if (seenDirs.has(entry.path)) {
      return;
    }
    seenDirs.add(entry.path);
    plan.directories.push({ path: entry.path, modified: entry.modified });
  };

  const addFile = (entry: FileEntry) => {
    if (seenFiles.has(entry.path)) {
      return;
    }
    seenFiles.add(entry.path);
    plan.files.push({ entry, path: entry.path });
    if (isVlrFile(entry.name)) {
      plan.convertibleCount += 1;
    }
    plan.totalBytes += entry.size;
    if (plan.totalBytes > ZIP_MAX_BYTES) {
      throw new ZipLimitError('too_large');
    }
  };

  const walk = async (entry: FileEntry, outer: boolean): Promise<void> => {
    if (!validEntryName(entry.name)) {
      throw new Error(`invalid file name from device: ${entry.name}`);
    }
    if (entry.dir) {
      addDirectory(entry);
      const children = await listAll(client, entry.path, signal);
      for (const child of children) {
        if (!validEntryName(child.name)) {
          throw new Error(`invalid file name from device: ${child.name}`);
        }
        if (child.dir) {
          if (seenDirs.has(child.path)) {
            throw new Error(`directory loop at ${child.path}`);
          }
          await walk(child, false);
        } else {
          addFile(child);
        }
      }
      return;
    }
    if (outer || !entry.dir) {
      addFile(entry);
    }
  };

  for (const target of targets) {
    await walk(target, true);
  }
  if (plan.directories.length + plan.files.length > ZIP_MAX_ENTRIES) {
    throw new ZipLimitError('too_many_entries');
  }
  return plan;
}

export function archiveNameFor(targets: FileEntry[]): string {
  if (targets.length === 1 && targets[0]?.dir) {
    return `${targets[0].name}.zip`;
  }
  return 'files.zip';
}

function commonParent(targets: FileEntry[]): string {
  const parents = targets.map((target) => {
    const slash = target.path.lastIndexOf('/');
    return slash >= 0 ? target.path.slice(0, slash) : '';
  });
  const first = parents[0] ?? '';
  return parents.every((parent) => parent === first) ? first : '';
}

export async function buildArchive(
  client: FileClient,
  targets: FileEntry[],
  options: ArchiveOptions,
): Promise<ArchiveResult> {
  const archiveName = archiveNameFor(targets);
  const singleDir = targets.length === 1 && targets[0]?.dir ? targets[0] : null;
  const rootPrefix = singleDir ? singleDir.name : '';
  const baseDir = singleDir
    ? singleDir.path
    : targets.length > 1
      ? commonParent(targets)
      : '';
  let plan = options.plan;
  if (!plan) {
    options.onProgress({
      phase: 'listing',
      name: archiveName,
      item: '',
      index: 0,
      count: targets.length,
      loaded: 0,
      total: 0,
    });
    plan = await planArchive(client, targets, options.signal);
  }
  const count = plan.files.length;
  const zip = new ZipWriter();
  const relativeTo = (sourcePath: string): string => {
    if (baseDir && sourcePath.startsWith(`${baseDir}/`)) {
      return sourcePath.slice(baseDir.length + 1);
    }
    return sourcePath;
  };
  const archivePath = (relative: string): string =>
    rootPrefix ? `${rootPrefix}/${relative}` : relative;

  for (const directory of plan.directories) {
    if (singleDir && directory.path === singleDir.path) {
      zip.addDirectory(rootPrefix, directory.modified);
      continue;
    }
    zip.addDirectory(
      archivePath(relativeTo(directory.path)),
      directory.modified,
    );
  }

  let loaded = 0;
  for (let index = 0; index < plan.files.length; index += 1) {
    const file = plan.files[index]!;
    const item = archivePath(relativeTo(file.path));
    options.onProgress({
      phase: 'fetching',
      name: archiveName,
      item,
      index: index + 1,
      count,
      loaded,
      total: plan.totalBytes,
    });
    const result = await client.download(
      file.entry.path,
      (fileLoaded) => {
        options.onProgress({
          phase: 'fetching',
          name: archiveName,
          item,
          index: index + 1,
          count,
          loaded: Math.min(plan.totalBytes, loaded + fileLoaded),
          total: plan.totalBytes,
        });
      },
      options.signal,
    );
    let bytes = result.bytes;
    let targetPath = item;
    if (options.convertRecordings && isVlrFile(file.entry.name)) {
      options.onProgress({
        phase: 'converting',
        name: archiveName,
        item,
        index: index + 1,
        count,
        loaded,
        total: plan.totalBytes,
      });
      let converted;
      try {
        converted = prepareDownload(file.entry.name, bytes);
      } catch (error) {
        throw new Error(
          `cannot convert ${file.entry.path}: ${
            error instanceof Error ? error.message : String(error)
          }`,
        );
      }
      bytes = converted.bytes;
      const slash = item.lastIndexOf('/');
      targetPath = `${slash >= 0 ? item.slice(0, slash + 1) : ''}${converted.name}`;
    }
    await zip.addFile(targetPath, bytes, {
      modified: file.entry.modified,
      signal: options.signal,
    });
    loaded += result.bytes.length;
    options.onProgress({
      phase: 'fetching',
      name: archiveName,
      item: targetPath,
      index: index + 1,
      count,
      loaded: Math.min(plan.totalBytes, loaded),
      total: plan.totalBytes,
    });
  }
  options.onProgress({
    phase: 'packing',
    name: archiveName,
    item: '',
    index: count,
    count,
    loaded: plan.totalBytes,
    total: plan.totalBytes,
  });
  return { blob: zip.finish(), name: archiveName };
}
