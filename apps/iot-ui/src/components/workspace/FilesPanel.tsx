import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
  type DragEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type TouchEvent as ReactTouchEvent,
} from 'react';
import {
  ActionIcon,
  Alert,
  Button,
  Center,
  Checkbox,
  Group,
  Loader,
  Modal,
  Progress,
  Stack,
  Text,
  TextInput,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../../action';
import {
  BACKED,
  LOCAL_MEDIA_PHASES,
  type DeviceState,
} from '../../schemas';
import type { DeviceSession } from '../../session';
import {
  FILE_LIST_LIMIT,
  type FileEntry,
  type FileSpace,
} from '../../fileProtocol';
import {
  FileClient,
  fileMimeType,
  formatBytes,
  isAbortError,
  isAudioName,
  isImageName,
  isMusicName,
  isTextName,
  isVideoName,
  isVlrFile,
  joinPath,
  parentPath,
  parseVlrPayload,
  prepareDownload,
  prepareOriginalDownload,
  previewText,
} from '../../files';
import {
  buildArchive,
  planArchive,
  type ArchivePlan,
  type ArchiveProgress,
} from '../../fileArchive';
import { ZipLimitError } from '../../zipArchive';
import { recordingOgg, recordingWav } from '../../media';
import {
  ChevronDownIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  ChevronUpIcon,
  CloseIcon,
  DownloadIcon,
  EditIcon,
  EyeIcon,
  FileIcon,
  FolderIcon,
  GridIcon,
  ImageIcon,
  ListIcon,
  MoreIcon,
  MusicIcon,
  PauseIcon,
  PlayIcon,
  PlusIcon,
  RecordIcon,
  RefreshIcon,
  StopIcon,
  TrashIcon,
  UploadIcon,
  VideoIcon,
} from '../Icons';

const LONG_PRESS_MS = 550;
const VIEW_KEY = 'vanling.files.view';

type FilesView = 'list' | 'grid';
type PreviewKind = 'image' | 'audio' | 'text' | 'vlr' | 'other';
type UploadStatus = 'queued' | 'uploading' | 'done' | 'error' | 'cancelled';

type PanelError = { key: string } | { message: string };

const LOCAL_MEDIA_ERROR_KEYS = [
  'mediaErrorNone',
  'mediaErrorUnavailable',
  'mediaErrorNotFound',
  'mediaErrorUnsupported',
  'mediaErrorTooLarge',
  'mediaErrorDecode',
  'mediaErrorIo',
  'mediaErrorBusy',
  'mediaErrorNoOutput',
  'mediaErrorInvalidText',
] as const;

interface UploadItem {
  id: number;
  file: File;
  dir: string;
  name: string;
  total: number;
  loaded: number;
  status: UploadStatus;
  error?: string;
  overwrite: boolean;
  conflict?: boolean;
  controller?: AbortController;
}

type DownloadPhase = 'file' | ArchiveProgress['phase'];

interface DownloadState {
  name: string;
  item?: string;
  index?: number;
  count?: number;
  phase: DownloadPhase;
  loaded: number;
  total: number;
  controller: AbortController;
}

type DownloadFormat = 'original' | 'converted';

interface ArchivePromptState {
  targets: FileEntry[];
  plan: ArchivePlan;
}

interface PreviewState {
  entry: FileEntry;
  kind: PreviewKind;
  status: 'loading' | 'ready' | 'error';
  error?: string;
  url?: string;
  binary?: boolean;
  text?: { text: string; truncated: boolean };
}

interface MenuState {
  entry: FileEntry;
  x: number;
  y: number;
}

interface RenameState {
  path: string;
  original: string;
  name: string;
}

interface TouchPress {
  timer: number;
  x: number;
  y: number;
  path: string;
  entry: FileEntry;
}

function readView(): FilesView {
  try {
    return localStorage.getItem(VIEW_KEY) === 'grid' ? 'grid' : 'list';
  } catch {
    return 'list';
  }
}

function writeView(view: FilesView): void {
  try {
    localStorage.setItem(VIEW_KEY, view);
  } catch {
    // Private modes still keep the in-memory preference for this session.
  }
}

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function compareEntries(left: FileEntry, right: FileEntry): number {
  if (left.dir !== right.dir) {
    return left.dir ? -1 : 1;
  }
  const folded = left.name.toLowerCase().localeCompare(right.name.toLowerCase());
  return folded !== 0 ? folded : left.name.localeCompare(right.name);
}

function sortEntries(entries: FileEntry[]): FileEntry[] {
  return [...entries].sort(compareEntries);
}

function validateName(name: string): boolean {
  if (!name || name === '.' || name === '..') {
    return false;
  }
  if (name.startsWith('.') || name.includes('/') || name.includes('\\')) {
    return false;
  }
  return ![...name].some((character) => character.charCodeAt(0) < 32);
}

function previewKindOf(entry: FileEntry): PreviewKind {
  if (isVlrFile(entry.name)) {
    return 'vlr';
  }
  if (isImageName(entry.name)) {
    return 'image';
  }
  if (isAudioName(entry.name)) {
    return 'audio';
  }
  if (isTextName(entry.name)) {
    return 'text';
  }
  return 'other';
}

function makeObjectUrl(blob: Blob): string {
  if (typeof URL.createObjectURL !== 'function') {
    return '';
  }
  return URL.createObjectURL(blob);
}

function revokeObjectUrl(url: string | undefined): void {
  if (url && typeof URL.revokeObjectURL === 'function') {
    URL.revokeObjectURL(url);
  }
}

function saveBlob(blob: Blob, name: string): void {
  if (typeof URL.createObjectURL !== 'function') {
    return;
  }
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = name;
  link.style.display = 'none';
  document.body.appendChild(link);
  link.click();
  link.remove();
  window.setTimeout(() => {
    if (typeof URL.revokeObjectURL === 'function') {
      URL.revokeObjectURL(url);
    }
  }, 1_000);
}

function saveBytes(bytes: Uint8Array, name: string, mime: string): void {
  saveBlob(
    new Blob([bytes as unknown as BlobPart], { type: mime }),
    name,
  );
}

function entryIcon(entry: FileEntry) {
  if (entry.dir) {
    return <FolderIcon size={16} />;
  }
  if (isVlrFile(entry.name)) {
    return <RecordIcon size={16} />;
  }
  if (isImageName(entry.name)) {
    return <ImageIcon size={16} />;
  }
  if (isAudioName(entry.name)) {
    return <MusicIcon size={16} />;
  }
  return <FileIcon size={16} />;
}

/** TF card file manager over the device `files` verbs and windowed binary lanes. */
export function FilesPanel({
  session,
  online,
  compact = false,
  state,
  send,
}: {
  session: DeviceSession;
  online: boolean;
  compact?: boolean;
  state?: DeviceState;
  send?: ActionSender;
}) {
  const { t } = useTranslation();
  const [client, setClient] = useState<FileClient | null>(null);
  useEffect(() => {
    const instance = new FileClient(session);
    setClient(instance);
    return () => instance.dispose();
  }, [session]);

  const [path, setPath] = useState('');
  const pathRef = useRef('');
  const [entries, setEntries] = useState<FileEntry[]>([]);
  const entriesRef = useRef<FileEntry[]>([]);
  const [selection, setSelection] = useState<Set<string>>(new Set());
  const selectionRef = useRef<Set<string>>(new Set());
  const anchorRef = useRef<string | null>(null);
  const [focusedPath, setFocusedPath] = useState<string | null>(null);
  const rowRefs = useRef(new Map<string, HTMLElement>());

  const [loading, setLoading] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [total, setTotal] = useState(0);
  const [nextCursor, setNextCursor] = useState<number | null>(null);
  const nextCursorRef = useRef<number | null>(null);
  const [space, setSpace] = useState<FileSpace | null>(null);
  const [error, setError] = useState<PanelError | null>(null);
  const loadSeq = useRef(0);
  const onlineRef = useRef(online);
  useEffect(() => {
    onlineRef.current = online;
  }, [online]);

  const commitEntries = useCallback(
    (updater: FileEntry[] | ((previous: FileEntry[]) => FileEntry[])) => {
      setEntries((previous) => {
        const next =
          typeof updater === 'function' ? updater(previous) : updater;
        entriesRef.current = next;
        return next;
      });
    },
    [],
  );

  const commitSelection = useCallback((next: Set<string>) => {
    selectionRef.current = next;
    setSelection(next);
  }, []);

  const [view, setView] = useState<FilesView>(readView);
  const chooseView = (next: FilesView) => {
    writeView(next);
    setView(next);
  };

  const [renaming, setRenaming] = useState<RenameState | null>(null);
  const renamingRef = useRef<RenameState | null>(null);
  useEffect(() => {
    renamingRef.current = renaming;
  }, [renaming]);
  const [creating, setCreating] = useState<string | null>(null);
  const creatingRef = useRef<string | null>(null);
  useEffect(() => {
    creatingRef.current = creating;
  }, [creating]);

  const [menu, setMenu] = useState<MenuState | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<FileEntry[] | null>(null);

  const [uploads, setUploads] = useState<UploadItem[]>([]);
  const uploadsRef = useRef<UploadItem[]>([]);
  const [queueOpen, setQueueOpen] = useState(true);
  const nextUploadId = useRef(1);
  const processingRef = useRef(false);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const dragDepth = useRef(0);
  const [dragOver, setDragOver] = useState(false);

  const [download, setDownload] = useState<DownloadState | null>(null);
  const [openingText, setOpeningText] = useState<string | null>(null);
  const openingTextRef = useRef(false);
  const [mediaPending, setMediaPending] = useState(false);
  const mediaPendingRef = useRef(false);
  const [archivePrompt, setArchivePrompt] = useState<ArchivePromptState | null>(
    null,
  );
  const downloadRef = useRef<AbortController | null>(null);
  const transferLockRef = useRef(0);
  const nextLockId = useRef(1);
  const acquireTransfer = useCallback((): number => {
    if (transferLockRef.current !== 0) {
      return 0;
    }
    const token = nextLockId.current++;
    transferLockRef.current = token;
    return token;
  }, []);
  const releaseTransfer = useCallback((token: number) => {
    if (transferLockRef.current === token) {
      transferLockRef.current = 0;
    }
  }, []);

  const [preview, setPreview] = useState<PreviewState | null>(null);
  const previewTokenRef = useRef(0);
  const previewAbortRef = useRef<AbortController | null>(null);
  const previewUrlRef = useRef<string | undefined>(undefined);
  const previewCloseRef = useRef<HTMLButtonElement | null>(null);

  const clearLongPressRef = useRef<() => void>(() => undefined);

  const patchUpload = useCallback((id: number, patch: Partial<UploadItem>) => {
    const next = uploadsRef.current.map((item) =>
      item.id === id ? { ...item, ...patch } : item,
    );
    uploadsRef.current = next;
    setUploads(next);
  }, []);

  const loadDir = useCallback(
    async (target: string, append = false, preserveSelection = false) => {
      if (!onlineRef.current || !client) {
        return;
      }
      const seq = ++loadSeq.current;
      if (append) {
        setLoadingMore(true);
      } else {
        setLoading(true);
      }
      setError(null);
      try {
        const page = await client.list(
          target,
          append ? (nextCursorRef.current ?? 0) : 0,
          FILE_LIST_LIMIT,
        );
        if (seq !== loadSeq.current) {
          return;
        }
        if (append) {
          const seen = new Set(entriesRef.current.map((item) => item.path));
          const merged = [
            ...entriesRef.current,
            ...page.entries.filter((item) => !seen.has(item.path)),
          ];
          commitEntries(merged);
        } else {
          commitEntries(page.entries);
          const remaining = new Set(page.entries.map((item) => item.path));
          if (preserveSelection) {
            commitSelection(
              new Set(
                [...selectionRef.current].filter((item) => remaining.has(item)),
              ),
            );
          } else {
            commitSelection(new Set());
            anchorRef.current = null;
            setFocusedPath(null);
          }
        }
        setTotal(page.total);
        nextCursorRef.current = page.next ?? null;
        setNextCursor(page.next ?? null);
        if (page.space) {
          setSpace(page.space);
        }
      } catch (caught) {
        if (seq !== loadSeq.current) {
          return;
        }
        setError({ message: messageOf(caught) });
      } finally {
        if (seq === loadSeq.current) {
          setLoading(false);
          setLoadingMore(false);
        }
      }
    },
    [client, commitEntries, commitSelection],
  );

  useEffect(() => {
    if (!online) {
      loadSeq.current += 1;
      setLoading(false);
      setLoadingMore(false);
      for (const item of uploadsRef.current) {
        if (item.status === 'uploading') {
          item.controller?.abort();
        }
      }
      downloadRef.current?.abort();
      setArchivePrompt(null);
      return;
    }
    if (!client) {
      return;
    }
    void loadDir(path, false, false);
    return () => {
      loadSeq.current += 1;
    };
  }, [client, online, path, loadDir]);

  const navigate = useCallback(
    (next: string) => {
      if (next === pathRef.current) {
        return;
      }
      pathRef.current = next;
      setPath(next);
      commitEntries([]);
      commitSelection(new Set());
      anchorRef.current = null;
      setFocusedPath(null);
      setError(null);
      setRenaming(null);
      setCreating(null);
      setMenu(null);
      setNextCursor(null);
      nextCursorRef.current = null;
      setTotal(0);
      dragDepth.current = 0;
      setDragOver(false);
    },
    [commitEntries, commitSelection],
  );

  const refresh = useCallback(() => {
    void loadDir(pathRef.current, false, true);
  }, [loadDir]);

  const loadMore = useCallback(() => {
    if (nextCursorRef.current === null || loadingMore) {
      return;
    }
    void loadDir(pathRef.current, true, true);
  }, [loadDir, loadingMore]);

  // ----- Upload queue -------------------------------------------------------
  const processQueue = useCallback(async () => {
    if (processingRef.current || !onlineRef.current || !client) {
      return;
    }
    processingRef.current = true;
    try {
      while (onlineRef.current) {
        const next = uploadsRef.current.find((item) => item.status === 'queued');
        if (!next) {
          break;
        }
        const controller = new AbortController();
        patchUpload(next.id, {
          status: 'uploading',
          loaded: 0,
          error: undefined,
          controller,
        });
        try {
          await client.upload(next.file, next.dir, next.name, {
            overwrite: next.overwrite,
            signal: controller.signal,
            onProgress: (loaded, totalBytes) => {
              patchUpload(next.id, { loaded, total: totalBytes });
            },
          });
          patchUpload(next.id, {
            status: 'done',
            loaded: next.total,
            total: next.total,
            controller: undefined,
          });
          if (pathRef.current === next.dir) {
            void loadDir(next.dir, false, true);
          }
        } catch (caught) {
          if (isAbortError(caught)) {
            patchUpload(next.id, { status: 'cancelled', controller: undefined });
          } else {
            const message = messageOf(caught);
            patchUpload(next.id, {
              status: 'error',
              error: message,
              conflict: /exist/i.test(message) || next.conflict === true,
              controller: undefined,
            });
          }
        }
      }
    } finally {
      processingRef.current = false;
    }
  }, [client, loadDir, patchUpload]);

  const enqueueFiles = useCallback(
    (files: FileList | File[]) => {
      if (!onlineRef.current) {
        return;
      }
      const list = Array.from(files);
      if (list.length === 0) {
        return;
      }
      const dir = pathRef.current;
      const names = new Set(
        entriesRef.current
          .filter((entry) => parentPath(entry.path) === dir)
          .map((entry) => entry.name.toLowerCase()),
      );
      for (const item of uploadsRef.current) {
        if (
          item.dir === dir &&
          (item.status === 'queued' ||
            item.status === 'uploading' ||
            item.status === 'done')
        ) {
          names.add(item.name.toLowerCase());
        }
      }
      const next = [...uploadsRef.current];
      let id = nextUploadId.current;
      for (const file of list) {
        const conflict = names.has(file.name.toLowerCase());
        names.add(file.name.toLowerCase());
        next.push({
          id: id++,
          file,
          dir,
          name: file.name,
          total: file.size,
          loaded: 0,
          overwrite: false,
          ...(conflict
            ? { status: 'error' as const, conflict: true }
            : { status: 'queued' as const }),
        });
      }
      nextUploadId.current = id;
      uploadsRef.current = next;
      setUploads(next);
      setQueueOpen(true);
      void processQueue();
    },
    [processQueue],
  );

  const cancelUpload = useCallback(
    (id: number) => {
      const item = uploadsRef.current.find((entry) => entry.id === id);
      if (!item) {
        return;
      }
      if (item.status === 'uploading') {
        item.controller?.abort();
      } else if (item.status === 'queued') {
        patchUpload(id, { status: 'cancelled' });
      }
    },
    [patchUpload],
  );

  const retryUpload = useCallback(
    (id: number) => {
      patchUpload(id, {
        status: 'queued',
        loaded: 0,
        error: undefined,
        conflict: false,
        controller: undefined,
      });
      void processQueue();
    },
    [patchUpload, processQueue],
  );

  const overwriteUpload = useCallback(
    (id: number) => {
      patchUpload(id, {
        overwrite: true,
        conflict: false,
        status: 'queued',
        loaded: 0,
        error: undefined,
        controller: undefined,
      });
      void processQueue();
    },
    [patchUpload, processQueue],
  );

  const removeUpload = useCallback(
    (id: number) => {
      const item = uploadsRef.current.find((entry) => entry.id === id);
      if (item?.status === 'uploading') {
        item.controller?.abort();
      }
      const next = uploadsRef.current.filter((entry) => entry.id !== id);
      uploadsRef.current = next;
      setUploads(next);
    },
    [],
  );

  const clearDoneUploads = useCallback(() => {
    const next = uploadsRef.current.filter((item) => item.status !== 'done');
    uploadsRef.current = next;
    setUploads(next);
  }, []);

  const onPickFiles = (event: ChangeEvent<HTMLInputElement>) => {
    if (event.target.files && event.target.files.length > 0) {
      enqueueFiles(event.target.files);
    }
    event.target.value = '';
  };

  useEffect(() => {
    const onPaste = (event: ClipboardEvent) => {
      if (!onlineRef.current) {
        return;
      }
      const files = event.clipboardData?.files;
      if (files && files.length > 0) {
        event.preventDefault();
        enqueueFiles(files);
      }
    };
    window.addEventListener('paste', onPaste);
    return () => window.removeEventListener('paste', onPaste);
  }, [enqueueFiles]);

  const dragHasFiles = (event: DragEvent<HTMLElement>): boolean =>
    Array.from(event.dataTransfer?.types ?? []).includes('Files');

  const onDragEnter = (event: DragEvent<HTMLElement>) => {
    if (!online || !dragHasFiles(event)) {
      return;
    }
    event.preventDefault();
    dragDepth.current += 1;
    setDragOver(true);
  };
  const onDragOver = (event: DragEvent<HTMLElement>) => {
    if (!online || !dragHasFiles(event)) {
      return;
    }
    event.preventDefault();
    event.dataTransfer.dropEffect = 'copy';
  };
  const onDragLeave = (event: DragEvent<HTMLElement>) => {
    if (!dragHasFiles(event)) {
      return;
    }
    dragDepth.current = Math.max(0, dragDepth.current - 1);
    if (dragDepth.current === 0) {
      setDragOver(false);
    }
  };
  const onDrop = (event: DragEvent<HTMLElement>) => {
    if (!dragHasFiles(event)) {
      return;
    }
    event.preventDefault();
    dragDepth.current = 0;
    setDragOver(false);
    if (!online) {
      return;
    }
    const files = event.dataTransfer?.files;
    if (files && files.length > 0) {
      enqueueFiles(files);
    }
  };

  // ----- Download / preview -------------------------------------------------
  const downloadOne = useCallback(
    async (
      entry: FileEntry,
      format: DownloadFormat = 'original',
    ): Promise<boolean> => {
      if (entry.dir) {
        return false;
      }
      if (!onlineRef.current || !client) {
        return false;
      }
      const token = acquireTransfer();
      if (!token) {
        setError({ key: 'files.busyDownload' });
        return false;
      }
      const controller = new AbortController();
      downloadRef.current = controller;
      setDownload({
        name: entry.name,
        phase: 'file',
        loaded: 0,
        total: entry.size,
        controller,
      });
      setError(null);
      try {
        const result = await client.download(
          entry.path,
          (loaded, totalBytes) => {
            if (downloadRef.current !== controller || controller.signal.aborted) {
              return;
            }
            setDownload((previous) =>
              previous?.controller === controller
                ? { ...previous, loaded, total: totalBytes }
                : previous,
            );
          },
          controller.signal,
        );
        if (controller.signal.aborted) {
          return false;
        }
        const exported =
          format === 'converted'
            ? prepareDownload(entry.name, result.bytes)
            : prepareOriginalDownload(entry.name, result.bytes);
        saveBytes(exported.bytes, exported.name, exported.mime);
        return true;
      } catch (caught) {
        if (!isAbortError(caught)) {
          setError({ message: messageOf(caught) });
        }
        return false;
      } finally {
        releaseTransfer(token);
        if (downloadRef.current === controller) {
          downloadRef.current = null;
          setDownload(null);
        }
      }
    },
    [acquireTransfer, client, releaseTransfer],
  );

  const startArchive = useCallback(
    async (
      targets: FileEntry[],
      convertRecordings: boolean | null,
      planned?: ArchivePlan,
    ): Promise<boolean> => {
      if (targets.length === 0) {
        return false;
      }
      if (!onlineRef.current || !client) {
        return false;
      }
      const token = acquireTransfer();
      if (!token) {
        setError({ key: 'files.busyDownload' });
        return false;
      }
      const controller = new AbortController();
      downloadRef.current = controller;
      setError(null);
      setDownload({
        name: '',
        phase: 'listing',
        loaded: 0,
        total: 0,
        controller,
      });
      try {
        const plan =
          planned ?? (await planArchive(client, targets, controller.signal));
        if (controller.signal.aborted) {
          return false;
        }
        if (convertRecordings === null && plan.convertibleCount > 0) {
          setArchivePrompt({ targets, plan });
          return true;
        }
        const result = await buildArchive(client, targets, {
          convertRecordings: convertRecordings ?? false,
          signal: controller.signal,
          plan,
          onProgress: (progress) => {
            if (
              downloadRef.current !== controller ||
              controller.signal.aborted
            ) {
              return;
            }
            setDownload({ ...progress, controller });
          },
        });
        if (controller.signal.aborted) {
          return false;
        }
        saveBlob(result.blob, result.name);
        return true;
      } catch (caught) {
        if (!isAbortError(caught)) {
          if (caught instanceof ZipLimitError) {
            setError({
              key:
                caught.code === 'too_many_entries'
                  ? 'files.archiveTooMany'
                  : 'files.archiveTooLarge',
            });
          } else {
            setError({ message: messageOf(caught) });
          }
        }
        return false;
      } finally {
        releaseTransfer(token);
        if (downloadRef.current === controller) {
          downloadRef.current = null;
          setDownload(null);
        }
      }
    },
    [acquireTransfer, client, releaseTransfer],
  );

  const downloadSelected = useCallback(() => {
    const selected = entriesRef.current.filter((entry) =>
      selectionRef.current.has(entry.path),
    );
    if (selected.length > 0) {
      void startArchive(selected, null);
    }
  }, [startArchive]);

  const cancelDownload = useCallback(() => {
    const controller = downloadRef.current;
    if (controller) {
      downloadRef.current = null;
      controller.abort();
      setDownload(null);
    }
  }, []);

  const closePreview = useCallback(() => {
    previewTokenRef.current += 1;
    previewAbortRef.current?.abort();
    previewAbortRef.current = null;
    revokeObjectUrl(previewUrlRef.current);
    previewUrlRef.current = undefined;
    setPreview(null);
  }, []);

  const openPreview = useCallback(
    async (entry: FileEntry) => {
      if (entry.dir) {
        navigate(entry.path);
        return;
      }
      closePreview();
      const kind = previewKindOf(entry);
      if (kind === 'other') {
        setPreview({ entry, kind, status: 'ready', binary: true });
        return;
      }
      if (!client) {
        return;
      }
      const token = previewTokenRef.current;
      const loadingState: PreviewState = { entry, kind, status: 'loading' };
      setPreview(loadingState);
      const controller = new AbortController();
      previewAbortRef.current = controller;
      let lock = 0;
      try {
        lock = acquireTransfer();
        if (!lock) {
          throw new Error(t('files.busyDownload'));
        }
        const result = await client.download(
          entry.path,
          undefined,
          controller.signal,
        );
        if (token !== previewTokenRef.current) {
          return;
        }
        if (kind === 'text') {
          const parsed = previewText(result.bytes);
          if (!parsed) {
            setPreview({ entry, kind, status: 'ready', binary: true });
          } else {
            setPreview({ entry, kind, status: 'ready', text: parsed });
          }
          return;
        }
        if (kind === 'image') {
          const url = makeObjectUrl(
            new Blob([result.bytes as unknown as BlobPart], {
              type: fileMimeType(entry.name),
            }),
          );
          if (!url) {
            throw new Error('preview unavailable');
          }
          previewUrlRef.current = url;
          setPreview({ entry, kind, status: 'ready', url });
          return;
        }
        if (kind === 'audio') {
          const url = makeObjectUrl(
            new Blob([result.bytes as unknown as BlobPart], {
              type: fileMimeType(entry.name),
            }),
          );
          if (!url) {
            throw new Error('preview unavailable');
          }
          previewUrlRef.current = url;
          setPreview({ entry, kind, status: 'ready', url });
          return;
        }
        const payload = parseVlrPayload(result.bytes);
        let audio: Uint8Array;
        let mime = 'audio/wav';
        try {
          audio = await recordingWav(payload);
        } catch {
          audio = recordingOgg(payload);
          mime = 'audio/ogg';
        }
        if (token !== previewTokenRef.current) {
          return;
        }
        const url = makeObjectUrl(
          new Blob([audio as unknown as BlobPart], { type: mime }),
        );
        if (!url) {
          throw new Error('preview unavailable');
        }
        previewUrlRef.current = url;
        setPreview({ entry, kind, status: 'ready', url });
      } catch (caught) {
        if (token !== previewTokenRef.current) {
          return;
        }
        if (isAbortError(caught)) {
          return;
        }
        setPreview({
          entry,
          kind,
          status: 'error',
          error: messageOf(caught),
        });
      } finally {
        if (lock) {
          releaseTransfer(lock);
        }
        if (previewAbortRef.current === controller) {
          previewAbortRef.current = null;
        }
      }
    },
    [acquireTransfer, client, closePreview, navigate, releaseTransfer, t],
  );

  useEffect(() => {
    if (preview) {
      previewCloseRef.current?.focus();
    }
  }, [preview?.entry.path]);

  useEffect(
    () => () => {
      previewTokenRef.current += 1;
      previewAbortRef.current?.abort();
      revokeObjectUrl(previewUrlRef.current);
      clearLongPressRef.current();
    },
    [],
  );

  const storageAvailable =
    state === undefined || (state.backed & BACKED.files) !== 0;
  const panelPresent =
    state === undefined || state.display?.panelPresent === true;
  const showVideoOnDevice = storageAvailable && panelPresent;
  const canOpenText =
    online && storageAvailable && !openingText;
  const canPlayMusic = online && storageAvailable && !mediaPending;
  const canPlayVideo = canPlayMusic && panelPresent;

  const openTextOnDevice = useCallback(
    async (entry: FileEntry) => {
      if (!client || !onlineRef.current || !storageAvailable || openingTextRef.current) {
        return;
      }
      openingTextRef.current = true;
      setOpeningText(entry.path);
      setMenu(null);
      setError(null);
      try {
        await client.openText(entry.path);
      } catch (caught) {
        setError({ message: messageOf(caught) });
      } finally {
        openingTextRef.current = false;
        setOpeningText(null);
      }
    },
    [client, storageAvailable],
  );

  const playMusicOnDevice = useCallback(
    async (entry: FileEntry) => {
      if (!client || !onlineRef.current || !storageAvailable || mediaPendingRef.current) {
        return;
      }
      mediaPendingRef.current = true;
      setMediaPending(true);
      setMenu(null);
      setError(null);
      try {
        await client.playMedia(entry.path);
      } catch (caught) {
        setError({ message: messageOf(caught) });
      } finally {
        mediaPendingRef.current = false;
        setMediaPending(false);
      }
    },
    [client, storageAvailable],
  );

  const stopMediaOnDevice = useCallback(async () => {
    if (!client || !onlineRef.current || mediaPendingRef.current) {
      return;
    }
    mediaPendingRef.current = true;
    setMediaPending(true);
    setError(null);
    try {
      await client.stopMedia();
    } catch (caught) {
      setError({ message: messageOf(caught) });
    } finally {
      mediaPendingRef.current = false;
      setMediaPending(false);
    }
  }, [client]);

  const pauseVideoOnDevice = useCallback(
    async (resume: boolean) => {
      if (!client || !onlineRef.current || mediaPendingRef.current) {
        return;
      }
      mediaPendingRef.current = true;
      setMediaPending(true);
      setError(null);
      try {
        await (resume ? client.resumeMedia() : client.pauseMedia());
      } catch (caught) {
        setError({ message: messageOf(caught) });
      } finally {
        mediaPendingRef.current = false;
        setMediaPending(false);
      }
    },
    [client],
  );

  // ----- Mutations ----------------------------------------------------------
  const beginRename = useCallback((entry: FileEntry) => {
    setMenu(null);
    setCreating(null);
    setRenaming({ path: entry.path, original: entry.name, name: entry.name });
  }, []);

  const commitRename = useCallback(async () => {
    const current = renamingRef.current;
    if (!current || !client) {
      return;
    }
    const name = current.name.trim();
    if (name === current.original) {
      setRenaming(null);
      return;
    }
    if (!validateName(name)) {
      setError({ key: 'files.invalidName' });
      return;
    }
    const entry = entriesRef.current.find((item) => item.path === current.path);
    if (!entry) {
      setRenaming(null);
      return;
    }
    const previousEntries = entriesRef.current;
    const previousSelection = selectionRef.current;
    const target = joinPath(parentPath(entry.path), name);
    const nextEntries = previousEntries.map((item) =>
      item.path === entry.path ? { ...item, name, path: target } : item,
    );
    commitEntries(sortEntries(nextEntries));
    if (previousSelection.has(entry.path)) {
      const nextSelection = new Set(previousSelection);
      nextSelection.delete(entry.path);
      nextSelection.add(target);
      commitSelection(nextSelection);
    }
    if (focusedPath === entry.path) {
      setFocusedPath(target);
    }
    setRenaming(null);
    setError(null);
    try {
      await client.rename(entry.path, target);
      void loadDir(pathRef.current, false, true);
    } catch (caught) {
      commitEntries(previousEntries);
      commitSelection(previousSelection);
      setError({ message: messageOf(caught) });
    }
  }, [client, commitEntries, commitSelection, focusedPath, loadDir]);

  const confirmCreate = useCallback(async () => {
    const draft = creatingRef.current;
    if (draft === null || !client) {
      return;
    }
    const name = draft.trim();
    if (!validateName(name)) {
      setError({ key: 'files.invalidName' });
      return;
    }
    if (
      entriesRef.current.some(
        (item) =>
          item.name.toLowerCase() === name.toLowerCase() &&
          parentPath(item.path) === pathRef.current,
      )
    ) {
      setError({ key: 'files.nameExists' });
      return;
    }
    const dir = pathRef.current;
    const target = joinPath(dir, name);
    const previousEntries = entriesRef.current;
    const optimistic: FileEntry = {
      name,
      path: target,
      dir: true,
      size: 0,
    };
    commitEntries(sortEntries([...previousEntries, optimistic]));
    setCreating(null);
    setError(null);
    try {
      await client.mkdir(target);
      void loadDir(dir, false, true);
    } catch (caught) {
      commitEntries(previousEntries);
      setError({ message: messageOf(caught) });
    }
  }, [client, commitEntries, loadDir]);

  const askDelete = useCallback((items: FileEntry[]) => {
    setMenu(null);
    if (items.length > 0) {
      setConfirmDelete(items);
    }
  }, []);

  const performDelete = useCallback(async () => {
    const items = confirmDelete;
    setConfirmDelete(null);
    if (!items || items.length === 0 || !onlineRef.current || !client) {
      return;
    }
    const dir = pathRef.current;
    const removed = new Set(items.map((item) => item.path));
    const previousEntries = entriesRef.current;
    const previousSelection = selectionRef.current;
    commitEntries(previousEntries.filter((item) => !removed.has(item.path)));
    commitSelection(
      new Set([...previousSelection].filter((path) => !removed.has(path))),
    );
    setError(null);
    try {
      for (const item of items) {
        await client.remove(item.path);
      }
      void loadDir(pathRef.current, false, true);
    } catch (caught) {
      commitEntries(previousEntries);
      commitSelection(previousSelection);
      setError({ message: messageOf(caught) });
      if (pathRef.current === dir) {
        void loadDir(dir, false, true);
      }
    }
  }, [client, commitEntries, commitSelection, confirmDelete, loadDir]);

  // ----- Selection / keyboard ----------------------------------------------
  const selectAllEntries = useCallback(() => {
    commitSelection(new Set(entriesRef.current.map((entry) => entry.path)));
  }, [commitSelection]);

  const toggleSelect = useCallback(
    (pathValue: string, options: { range?: boolean; additive?: boolean } = {}) => {
      const list = entriesRef.current;
      let next: Set<string>;
      if (options.range && anchorRef.current) {
        const from = list.findIndex((item) => item.path === anchorRef.current);
        const to = list.findIndex((item) => item.path === pathValue);
        if (from >= 0 && to >= 0) {
          const [low, high] = from <= to ? [from, to] : [to, from];
          next = options.additive ? new Set(selectionRef.current) : new Set();
          for (let index = low; index <= high; index += 1) {
            next.add(list[index]!.path);
          }
        } else {
          next = new Set(selectionRef.current);
        }
      } else if (options.additive) {
        next = new Set(selectionRef.current);
        if (next.has(pathValue)) {
          next.delete(pathValue);
        } else {
          next.add(pathValue);
        }
        anchorRef.current = pathValue;
      } else {
        next = new Set([pathValue]);
        anchorRef.current = pathValue;
      }
      commitSelection(next);
      setFocusedPath(pathValue);
    },
    [commitSelection],
  );

  const openEntry = useCallback(
    (entry: FileEntry) => {
      if (entry.dir) {
        navigate(entry.path);
      } else {
        void openPreview(entry);
      }
    },
    [navigate, openPreview],
  );

  const openMenuAt = useCallback((entry: FileEntry, x: number, y: number) => {
    const maxX = Math.max(8, window.innerWidth - 184);
    const maxY = Math.max(8, window.innerHeight - 168);
    setMenu({
      entry,
      x: Math.min(Math.max(8, x), maxX),
      y: Math.min(Math.max(8, y), maxY),
    });
  }, []);

  const openMenuFromButton = (
    event: ReactMouseEvent<HTMLElement>,
    entry: FileEntry,
  ) => {
    event.preventDefault();
    event.stopPropagation();
    const rect = event.currentTarget.getBoundingClientRect();
    openMenuAt(entry, rect.left, rect.bottom + 4);
  };

  useEffect(() => {
    if (!menu) {
      return;
    }
    const onPointerDown = (event: globalThis.MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(event.target as Node)) {
        setMenu(null);
      }
    };
    window.addEventListener('mousedown', onPointerDown);
    const first = menuRef.current?.querySelector<HTMLButtonElement>(
      '[role="menuitem"]',
    );
    first?.focus();
    return () => window.removeEventListener('mousedown', onPointerDown);
  }, [menu]);

  const onMenuKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Escape' || event.key === 'Tab') {
      event.preventDefault();
      setMenu(null);
      return;
    }
    if (
      event.key !== 'ArrowDown' &&
      event.key !== 'ArrowUp' &&
      event.key !== 'Home' &&
      event.key !== 'End'
    ) {
      return;
    }
    const items = Array.from(
      menuRef.current?.querySelectorAll<HTMLButtonElement>(
        '[role="menuitem"]:not([disabled])',
      ) ?? [],
    );
    if (items.length === 0) {
      return;
    }
    event.preventDefault();
    const active = items.indexOf(document.activeElement as HTMLButtonElement);
    let next = active;
    if (event.key === 'Home') {
      next = 0;
    } else if (event.key === 'End') {
      next = items.length - 1;
    } else if (event.key === 'ArrowDown') {
      next = (active + 1 + items.length) % items.length;
    } else {
      next = (active - 1 + items.length) % items.length;
    }
    items[next]?.focus();
  };

  const focusEntry = (pathValue: string) => {
    setFocusedPath(pathValue);
    rowRefs.current.get(pathValue)?.focus();
  };

  const onListKeyDown = (event: ReactKeyboardEvent<HTMLElement>) => {
    const target = event.target as HTMLElement;
    if (
      target.closest('input,textarea,select,[contenteditable="true"]') ||
      target.closest('.files-menu')
    ) {
      return;
    }
    const list = entriesRef.current;
    if (list.length === 0) {
      return;
    }
    const modifier = event.ctrlKey || event.metaKey;
    if (modifier && event.key.toLowerCase() === 'a') {
      event.preventDefault();
      selectAllEntries();
      return;
    }
    const row = target.closest<HTMLElement>('[data-path]');
    const currentPath = focusedPath ?? row?.dataset.path ?? selectionRef.current.values().next().value ?? null;
    const currentIndex = list.findIndex((item) => item.path === currentPath);
    const current = currentIndex >= 0 ? list[currentIndex] : undefined;
    if (event.key === 'Escape') {
      setMenu(null);
      if (renamingRef.current) {
        setRenaming(null);
      } else if (creatingRef.current !== null) {
        setCreating(null);
      } else if (selectionRef.current.size > 0) {
        commitSelection(new Set());
      }
      return;
    }
    if (event.key === 'F2') {
      const targetEntry =
        current ??
        list.find((item) => selectionRef.current.has(item.path));
      if (targetEntry) {
        event.preventDefault();
        beginRename(targetEntry);
      }
      return;
    }
    if (event.key === 'Delete') {
      const selected = list.filter((item) =>
        selectionRef.current.has(item.path),
      );
      if (selected.length > 0) {
        event.preventDefault();
        askDelete(selected);
      } else if (current) {
        event.preventDefault();
        askDelete([current]);
      }
      return;
    }
    if (
      (event.key === 'F10' && event.shiftKey) ||
      event.key === 'ContextMenu'
    ) {
      if (current) {
        event.preventDefault();
        const element = rowRefs.current.get(current.path);
        const rect = element?.getBoundingClientRect();
        openMenuAt(current, rect?.left ?? 24, rect?.bottom ?? 24);
      }
      return;
    }
    if (
      event.key === 'ArrowDown' ||
      event.key === 'ArrowUp' ||
      event.key === 'ArrowRight' ||
      event.key === 'ArrowLeft' ||
      event.key === 'Home' ||
      event.key === 'End'
    ) {
      event.preventDefault();
      let nextIndex = currentIndex >= 0 ? currentIndex : 0;
      if (event.key === 'ArrowDown' || event.key === 'ArrowRight') {
        nextIndex = Math.min(list.length - 1, nextIndex + 1);
      } else if (event.key === 'ArrowUp' || event.key === 'ArrowLeft') {
        nextIndex = Math.max(0, nextIndex - 1);
      } else if (event.key === 'Home') {
        nextIndex = 0;
      } else if (event.key === 'End') {
        nextIndex = list.length - 1;
      }
      const next = list[nextIndex];
      if (next) {
        focusEntry(next.path);
      }
      return;
    }
    if (event.key === 'Enter') {
      const targetEntry = current;
      if (targetEntry) {
        event.preventDefault();
        openEntry(targetEntry);
      }
      return;
    }
    if (event.key === ' ') {
      const targetEntry = current;
      if (targetEntry) {
        event.preventDefault();
        toggleSelect(targetEntry.path, { additive: true });
      }
    }
  };

  useEffect(() => {
    const onEscape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') {
        return;
      }
      if (menu) {
        setMenu(null);
        return;
      }
      if (preview) {
        closePreview();
        return;
      }
      if (renamingRef.current) {
        setRenaming(null);
        return;
      }
      if (creatingRef.current !== null) {
        setCreating(null);
      }
    };
    window.addEventListener('keydown', onEscape);
    return () => window.removeEventListener('keydown', onEscape);
  }, [closePreview, menu, preview]);

  // ----- Long press / context row handlers ---------------------------------
  const suppressClickUntil = useRef(0);
  const touchPressRef = useRef<TouchPress | null>(null);

  const clearTouchPress = useCallback(() => {
    if (touchPressRef.current) {
      window.clearTimeout(touchPressRef.current.timer);
      touchPressRef.current = null;
    }
  }, []);
  clearLongPressRef.current = clearTouchPress;

  const startLongPress = (
    event: ReactTouchEvent<HTMLElement>,
    entry: FileEntry,
  ) => {
    const touch = event.touches[0];
    if (!touch) {
      return;
    }
    clearTouchPress();
    const timer = window.setTimeout(() => {
      const press = touchPressRef.current;
      if (!press) {
        return;
      }
      touchPressRef.current = null;
      suppressClickUntil.current = Date.now() + 700;
      setFocusedPath(entry.path);
      if (!selectionRef.current.has(entry.path)) {
        commitSelection(new Set([...selectionRef.current, entry.path]));
      }
      openMenuAt(entry, press.x, press.y);
    }, LONG_PRESS_MS);
    touchPressRef.current = {
      timer,
      x: touch.clientX,
      y: touch.clientY,
      path: entry.path,
      entry,
    };
  };

  const moveLongPress = (event: ReactTouchEvent<HTMLElement>) => {
    const press = touchPressRef.current;
    const touch = event.touches[0];
    if (!press || !touch) {
      return;
    }
    if (Math.hypot(touch.clientX - press.x, touch.clientY - press.y) > 10) {
      clearTouchPress();
    }
  };

  const rowClick = (event: ReactMouseEvent<HTMLElement>, entry: FileEntry) => {
    if (Date.now() < suppressClickUntil.current) {
      event.preventDefault();
      return;
    }
    if (
      (event.target as HTMLElement).closest(
        'input,button,[role="checkbox"],.files-menu',
      )
    ) {
      return;
    }
    toggleSelect(entry.path, {
      additive: event.ctrlKey || event.metaKey,
      range: event.shiftKey,
    });
  };

  const rowDoubleClick = (
    event: ReactMouseEvent<HTMLElement>,
    entry: FileEntry,
  ) => {
    if (
      (event.target as HTMLElement).closest(
        'input,button,[role="checkbox"],.files-menu',
      )
    ) {
      return;
    }
    openEntry(entry);
  };

  const rowContextMenu = (
    event: ReactMouseEvent<HTMLElement>,
    entry: FileEntry,
  ) => {
    event.preventDefault();
    event.stopPropagation();
    if (!selectionRef.current.has(entry.path)) {
      commitSelection(new Set([entry.path]));
      anchorRef.current = entry.path;
    }
    setFocusedPath(entry.path);
    openMenuAt(entry, event.clientX, event.clientY);
  };

  // ----- Derived render values ---------------------------------------------
  const selectedEntries = useMemo(
    () => entries.filter((entry) => selection.has(entry.path)),
    [entries, selection],
  );
  const doneUploads = uploads.filter((item) => item.status === 'done').length;
  const errorText = error
    ? 'key' in error
      ? t(error.key)
      : t('files.error', { message: error.message })
    : null;
  const downloadStatusText = (state: DownloadState): string => {
    switch (state.phase) {
      case 'listing':
        return t('files.archiveListing');
      case 'fetching':
        return t('files.archiveFetching', {
          name: state.item ?? '',
          index: state.index ?? 0,
          count: state.count ?? 0,
        });
      case 'converting':
        return t('files.archiveConverting', {
          name: state.item ?? '',
          index: state.index ?? 0,
          count: state.count ?? 0,
        });
      case 'packing':
        return t('files.archivePacking');
      default:
        return t('files.downloading', { name: state.name });
    }
  };
  const segments = path ? path.split('/').filter(Boolean) : [];
  const capacityWarning =
    space !== null &&
    space.free !== null &&
    space.total > 0 &&
    space.free / space.total < 0.1;
  const localMedia = state?.local_media;
  const activeLocalMedia =
    localMedia && localMedia.kind !== 0 && localMedia.phase !== 0
      ? localMedia
      : null;
  const textMedia =
    activeLocalMedia && activeLocalMedia.kind === 1 ? activeLocalMedia : null;
  const musicMedia =
    activeLocalMedia && activeLocalMedia.kind === 2 ? activeLocalMedia : null;
  const videoMedia =
    activeLocalMedia && activeLocalMedia.kind === 3 ? activeLocalMedia : null;
  const localMediaPhase = activeLocalMedia
    ? (LOCAL_MEDIA_PHASES[activeLocalMedia.phase] ?? 'idle')
    : 'idle';
  const textMediaPhase = textMedia ? localMediaPhase : 'idle';
  const mediaErrorKey =
    LOCAL_MEDIA_ERROR_KEYS[activeLocalMedia?.error ?? 0] ??
    LOCAL_MEDIA_ERROR_KEYS[0];
  const isActiveMedia = (entryPath: string) =>
    activeLocalMedia !== null &&
    localMediaPhase !== 'failed' &&
    activeLocalMedia.path === entryPath;

  const renderRenameInput = (entry: FileEntry) => (
    <TextInput
      size="xs"
      value={renaming?.name ?? ''}
      autoFocus
      aria-label={t('files.renameInput')}
      onClick={(event) => event.stopPropagation()}
      onDoubleClick={(event) => event.stopPropagation()}
      onChange={(event) =>
        setRenaming((current) =>
          current ? { ...current, name: event.currentTarget.value } : current,
        )
      }
      onBlur={() => {
        // Clicking elsewhere commits a valid draft; Escape explicitly cancels.
        void commitRename();
      }}
      onKeyDown={(event) => {
        event.stopPropagation();
        if (event.key === 'Enter') {
          event.preventDefault();
          void commitRename();
        } else if (event.key === 'Escape') {
          event.preventDefault();
          setRenaming(null);
        }
      }}
    />
  );

  const renderNameBody = (entry: FileEntry) =>
    renaming?.path === entry.path ? (
      renderRenameInput(entry)
    ) : (
      <span className="files-name-text">{entry.name}</span>
    );

  const renderList = () => (
    <table
      className="files-table"
      role="grid"
      aria-label={t('files.items')}
      aria-rowcount={total}
      onKeyDown={onListKeyDown}
    >
      <thead>
        <tr>
          <th scope="col" className="files-col-check">
            <Checkbox
              className="files-check"
              size="xs"
              checked={entries.length > 0 && selection.size >= entries.length}
              indeterminate={
                selection.size > 0 && selection.size < entries.length
              }
              aria-label={t('files.toggleSelectAll')}
              onChange={(event) =>
                event.currentTarget.checked
                  ? selectAllEntries()
                  : commitSelection(new Set())
              }
            />
          </th>
          <th scope="col">{t('files.columnName')}</th>
          <th scope="col" className="files-col-size">
            {t('files.columnSize')}
          </th>
          <th scope="col" className="files-col-modified">
            {t('files.columnModified')}
          </th>
          <th scope="col" className="files-col-actions">
            <span className="sr-only">{t('files.more')}</span>
          </th>
        </tr>
      </thead>
      <tbody>
        {entries.map((entry, index) => {
          const selected = selection.has(entry.path);
          const tabbable =
            focusedPath === entry.path || (focusedPath === null && index === 0);
          return (
            <tr
              key={entry.path}
              data-path={entry.path}
              role="row"
              aria-selected={selected}
              tabIndex={tabbable ? 0 : -1}
              ref={(node) => {
                if (node) {
                  rowRefs.current.set(entry.path, node);
                } else {
                  rowRefs.current.delete(entry.path);
                }
              }}
              className={`files-row${selected ? ' is-selected' : ''}${entry.dir ? ' is-dir' : ''}${isActiveMedia(entry.path) ? ' is-media' : ''}`}
              onClick={(event) => rowClick(event, entry)}
              onDoubleClick={(event) => rowDoubleClick(event, entry)}
              onContextMenu={(event) => rowContextMenu(event, entry)}
              onTouchStart={(event) => startLongPress(event, entry)}
              onTouchMove={moveLongPress}
              onTouchEnd={clearTouchPress}
              onTouchCancel={clearTouchPress}
              onFocus={() => setFocusedPath(entry.path)}
            >
              <td
                className="files-col-check"
                onClick={(event) => event.stopPropagation()}
              >
                <Checkbox
                  className="files-check"
                  size="xs"
                  checked={selected}
                  aria-label={t('files.select', { name: entry.name })}
                  onChange={() => toggleSelect(entry.path, { additive: true })}
                />
              </td>
              <td className="files-col-name">
                <span className="files-name">
                  <span className="files-icon" aria-hidden>
                    {entryIcon(entry)}
                  </span>
                  {renderNameBody(entry)}
                </span>
              </td>
              <td className="files-col-size">
                {entry.dir ? '—' : formatBytes(entry.size)}
              </td>
              <td className="files-col-modified">{entry.modified ?? '—'}</td>
              <td className="files-col-actions">
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  size="sm"
                  aria-label={`${t('files.more')} ${entry.name}`}
                  className="files-row-more"
                  onClick={(event) => openMenuFromButton(event, entry)}
                >
                  <MoreIcon size={15} />
                </ActionIcon>
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );

  const renderGrid = () => (
    <div
      className="files-grid"
      role="listbox"
      aria-label={t('files.items')}
      aria-multiselectable="true"
      onKeyDown={onListKeyDown}
    >
      {entries.map((entry, index) => {
        const selected = selection.has(entry.path);
        const tabbable =
          focusedPath === entry.path || (focusedPath === null && index === 0);
        return (
          <div
            key={entry.path}
            data-path={entry.path}
            role="option"
            aria-selected={selected}
            tabIndex={tabbable ? 0 : -1}
            ref={(node) => {
              if (node) {
                rowRefs.current.set(entry.path, node);
              } else {
                rowRefs.current.delete(entry.path);
              }
            }}
            className={`files-card${selected ? ' is-selected' : ''}${entry.dir ? ' is-dir' : ''}${isActiveMedia(entry.path) ? ' is-media' : ''}`}
            onClick={(event) => rowClick(event, entry)}
            onDoubleClick={(event) => rowDoubleClick(event, entry)}
            onContextMenu={(event) => rowContextMenu(event, entry)}
            onTouchStart={(event) => startLongPress(event, entry)}
            onTouchMove={moveLongPress}
            onTouchEnd={clearTouchPress}
            onTouchCancel={clearTouchPress}
            onFocus={() => setFocusedPath(entry.path)}
          >
            <div
              className="files-card-check"
              onClick={(event) => event.stopPropagation()}
            >
              <Checkbox
                className="files-check"
                size="xs"
                checked={selected}
                aria-label={t('files.select', { name: entry.name })}
                onChange={() => toggleSelect(entry.path, { additive: true })}
              />
            </div>
            <ActionIcon
              variant="subtle"
              color="gray"
              size="sm"
              aria-label={`${t('files.more')} ${entry.name}`}
              className="files-row-more files-card-more"
              onClick={(event) => openMenuFromButton(event, entry)}
            >
              <MoreIcon size={15} />
            </ActionIcon>
            <span className="files-card-icon" aria-hidden>
              {entryIcon(entry)}
            </span>
            <div className="files-card-name">{renderNameBody(entry)}</div>
            <span className="files-card-meta">
              {entry.dir ? t('files.dir') : formatBytes(entry.size)}
            </span>
          </div>
        );
      })}
    </div>
  );

  const renderPreview = () => {
    if (!preview) {
      return null;
    }
    const kindLabel = preview.entry.dir
      ? t('files.dir')
      : preview.kind === 'image'
        ? t('files.kindImage')
        : preview.kind === 'audio' || preview.kind === 'vlr'
          ? t('files.kindAudio')
          : preview.kind === 'text'
            ? t('files.kindText')
            : t('files.kindOther');
    return (
      <div
        className="files-preview-backdrop"
        onMouseDown={(event) => {
          if (event.target === event.currentTarget) {
            closePreview();
          }
        }}
      >
        <aside
          className="files-preview"
          role="dialog"
          aria-modal="true"
          aria-label={t('files.previewTitle', {
            name: preview.entry.name,
          })}
        >
          <header className="files-preview-head">
            <Text fw={600} size="sm" truncate>
              {preview.entry.name}
            </Text>
            <ActionIcon
              ref={previewCloseRef}
              variant="subtle"
              color="gray"
              aria-label={t('files.previewClose')}
              onClick={closePreview}
            >
              <CloseIcon size={16} />
            </ActionIcon>
          </header>
          <div className="files-preview-body">
            {preview.status === 'loading' ? (
              <Center mih="30vh">
                <Stack align="center" gap="xs">
                  <Loader size="sm" />
                  <Text size="xs" c="dimmed">
                    {t('files.previewLoading')}
                  </Text>
                </Stack>
              </Center>
            ) : preview.status === 'error' ? (
              <Alert color="red">
                <Stack gap="xs" align="flex-start">
                  <Text size="xs">
                    {t('files.previewError', {
                      message: preview.error ?? '',
                    })}
                  </Text>
                  <Button
                    size="compact-xs"
                    onClick={() => void openPreview(preview.entry)}
                  >
                    {t('files.previewRetry')}
                  </Button>
                </Stack>
              </Alert>
            ) : (
              <Stack gap="sm">
                {preview.kind === 'image' && preview.url ? (
                  <img
                    className="files-preview-image"
                    src={preview.url}
                    alt={preview.entry.name}
                  />
                ) : null}
                {preview.kind === 'audio' && preview.url ? (
                  <audio
                    className="files-preview-audio"
                    controls
                    src={preview.url}
                  />
                ) : null}
                {preview.kind === 'vlr' && preview.url ? (
                  <Stack gap={4}>
                    <Text size="xs" c="dimmed">
                      {t('files.previewVlr')}
                    </Text>
                    <audio
                      className="files-preview-audio"
                      controls
                      src={preview.url}
                    />
                  </Stack>
                ) : null}
                {preview.kind === 'text' && !preview.binary && preview.text ? (
                  <Stack gap={4}>
                    <pre className="files-preview-text">
                      {preview.text.text}
                    </pre>
                    {preview.text.truncated ? (
                      <Text size="xs" c="dimmed">
                        {t('files.previewTruncated')}
                      </Text>
                    ) : null}
                  </Stack>
                ) : null}
                {(preview.binary || preview.kind === 'other') &&
                preview.kind !== 'image' &&
                preview.kind !== 'audio' &&
                preview.kind !== 'vlr' ? (
                  <Text size="sm" c="dimmed">
                    {t('files.previewBinary')}
                  </Text>
                ) : null}
                <dl className="files-meta">
                  <dt>{t('files.metaName')}</dt>
                  <dd>{preview.entry.name}</dd>
                  <dt>{t('files.metaPath')}</dt>
                  <dd>{preview.entry.path}</dd>
                  <dt>{t('files.metaType')}</dt>
                  <dd>{kindLabel}</dd>
                  <dt>{t('files.metaSize')}</dt>
                  <dd>{formatBytes(preview.entry.size)}</dd>
                  <dt>{t('files.metaModified')}</dt>
                  <dd>{preview.entry.modified ?? '—'}</dd>
                </dl>
                <Group>
                  {isTextName(preview.entry.name) ? (
                    <Button
                      size="xs"
                      variant="light"
                      leftSection={<FileIcon size={14} />}
                      disabled={!canOpenText}
                      onClick={() => void openTextOnDevice(preview.entry)}
                    >
                      {t('files.readOnDevice')}
                    </Button>
                  ) : null}
                  {isMusicName(preview.entry.name) ? (
                    <Button
                      size="xs"
                      variant="light"
                      leftSection={<PlayIcon size={14} />}
                      disabled={!canPlayMusic}
                      onClick={() => void playMusicOnDevice(preview.entry)}
                    >
                      {t('files.playOnDevice')}
                    </Button>
                  ) : null}
                  {isVideoName(preview.entry.name) && showVideoOnDevice ? (
                    <Button
                      size="xs"
                      variant="light"
                      leftSection={<VideoIcon size={14} />}
                      disabled={!canPlayVideo}
                      onClick={() => void playMusicOnDevice(preview.entry)}
                    >
                      {t('files.playOnDevice')}
                    </Button>
                  ) : null}
                  {preview.kind === 'vlr' ? (
                    <>
                      <Button
                        size="xs"
                        variant="light"
                        leftSection={<DownloadIcon size={14} />}
                        disabled={Boolean(download)}
                        onClick={() =>
                          void downloadOne(preview.entry, 'original')
                        }
                      >
                        {t('files.downloadOriginal')}
                      </Button>
                      <Button
                        size="xs"
                        leftSection={<DownloadIcon size={14} />}
                        disabled={Boolean(download)}
                        onClick={() =>
                          void downloadOne(preview.entry, 'converted')
                        }
                      >
                        {t('files.downloadConverted')}
                      </Button>
                    </>
                  ) : (
                    <Button
                      size="xs"
                      leftSection={<DownloadIcon size={14} />}
                      disabled={Boolean(download)}
                      onClick={() => void downloadOne(preview.entry, 'original')}
                    >
                      {t('files.download')}
                    </Button>
                  )}
                </Group>
              </Stack>
            )}
          </div>
        </aside>
      </div>
    );
  };

  return (
    <div
      className={`files-panel${compact ? ' is-compact' : ''}`}
      role="region"
      aria-label={t('files.title')}
      aria-busy={loading}
      onDragEnter={onDragEnter}
      onDragOver={onDragOver}
      onDragLeave={onDragLeave}
      onDrop={onDrop}
    >
      <div className="files-head">
        <Group gap={8} wrap="nowrap" className="files-head-title">
          <FolderIcon size={18} />
          <Text fw={600} size="sm">
            {t('files.title')}
          </Text>
        </Group>
        <Group gap={6} wrap="wrap" className="files-actions">
          <Button
            size="compact-xs"
            variant="light"
            leftSection={<RefreshIcon size={14} />}
            loading={loading}
            disabled={!online}
            onClick={refresh}
          >
            {t('files.refresh')}
          </Button>
          <Button
            size="compact-xs"
            variant="light"
            leftSection={<PlusIcon size={14} />}
            disabled={!online}
            onClick={() => {
              setCreating('');
              setRenaming(null);
              setError(null);
            }}
          >
            {t('files.newFolder')}
          </Button>
          <Button
            size="compact-xs"
            leftSection={<UploadIcon size={14} />}
            disabled={!online}
            onClick={() => fileInputRef.current?.click()}
          >
            {t('files.upload')}
          </Button>
          <input
            ref={fileInputRef}
            type="file"
            multiple
            className="files-file-input"
            onChange={onPickFiles}
          />
          <Group gap={4} className="files-selection-actions" role="group">
            <Button
              size="compact-xs"
              variant="subtle"
              disabled={selection.size === 0}
              onClick={() => commitSelection(new Set())}
            >
              {t('files.clearSelection')}
            </Button>
            <Button
              size="compact-xs"
              variant="light"
              leftSection={<DownloadIcon size={14} />}
              disabled={
                selectedEntries.length === 0 || Boolean(download) || !online
              }
              onClick={() => downloadSelected()}
            >
              {t('files.batchDownload')}
            </Button>
            <Button
              size="compact-xs"
              color="red"
              variant="light"
              leftSection={<TrashIcon size={14} />}
              disabled={selection.size === 0 || !online}
              onClick={() => askDelete(selectedEntries)}
            >
              {t('files.batchDelete')}
            </Button>
          </Group>
          <Group gap={2} className="files-view-toggle" role="group">
            <ActionIcon
              variant={view === 'list' ? 'filled' : 'subtle'}
              color={view === 'list' ? 'blue' : 'gray'}
              size="sm"
              aria-label={t('files.listView')}
              aria-pressed={view === 'list'}
              onClick={() => chooseView('list')}
            >
              <ListIcon size={15} />
            </ActionIcon>
            <ActionIcon
              variant={view === 'grid' ? 'filled' : 'subtle'}
              color={view === 'grid' ? 'blue' : 'gray'}
              size="sm"
              aria-label={t('files.gridView')}
              aria-pressed={view === 'grid'}
              onClick={() => chooseView('grid')}
            >
              <GridIcon size={15} />
            </ActionIcon>
          </Group>
        </Group>
      </div>

      <div className="files-nav">
        <nav className="files-breadcrumbs" aria-label={t('files.breadcrumb')}>
          <button
            type="button"
            className="files-crumb"
            onClick={() => navigate('')}
          >
            {t('files.root')}
          </button>
          {segments.map((segment, index) => {
            const target = segments.slice(0, index + 1).join('/');
            return (
              <span className="files-crumb-part" key={target}>
                <ChevronRightIcon size={13} />
                <button
                  type="button"
                  className="files-crumb"
                  onClick={() => navigate(target)}
                >
                  {segment}
                </button>
              </span>
            );
          })}
        </nav>
        <Group gap={8} className="files-nav-meta">
          {path ? (
            <Button
              size="compact-xs"
              variant="subtle"
              leftSection={<ChevronLeftIcon size={14} />}
              onClick={() => navigate(parentPath(path))}
            >
              {t('files.up')}
            </Button>
          ) : null}
          <Text size="xs" c="dimmed" className="files-capacity">
            {space
              ? space.free === null
                ? t('files.capacityUnknown')
                : t('files.capacity', {
                    free: formatBytes(space.free),
                    total: formatBytes(space.total),
                  })
              : t('files.capacityUnknown')}
          </Text>
        </Group>
      </div>

      {space ? (
        <div
          className={`files-capacity-track${capacityWarning ? ' is-warning' : ''}`}
          aria-hidden
        >
          <span
            style={{
              width: `${Math.min(
                100,
                Math.max(
                  0,
                  space.free === null
                    ? 0
                    : (space.free / Math.max(1, space.total)) * 100,
                ),
              )}%`,
            }}
          />
        </div>
      ) : null}
      {capacityWarning && space && space.free !== null ? (
        <Alert color="yellow" className="files-warning">
          {t('files.capacityWarning', { free: formatBytes(space.free) })}
        </Alert>
      ) : null}
      {errorText ? (
        <Alert color="red" className="files-error">
          <Group justify="space-between" gap="xs" wrap="wrap">
            <Text size="xs">{errorText}</Text>
            <Group gap={4}>
              <Button
                size="compact-xs"
                variant="light"
                onClick={refresh}
                disabled={!online}
              >
                {t('files.retry')}
              </Button>
              <ActionIcon
                size="sm"
                variant="subtle"
                color="gray"
                aria-label={t('files.dismiss')}
                onClick={() => setError(null)}
              >
                <CloseIcon size={14} />
              </ActionIcon>
            </Group>
          </Group>
        </Alert>
      ) : null}

      {textMedia ? (
        textMediaPhase === 'failed' ? (
          <Alert color="red" className="files-error" role="alert">
            <Text size="xs">
              {t('files.deviceReadFailed', {
                path: textMedia.path,
                error: t(`files.${mediaErrorKey}`),
              })}
            </Text>
          </Alert>
        ) : (
          <div className="files-transfer-bar files-media-bar" role="status">
            <Group gap={6} wrap="nowrap">
              {textMediaPhase === 'loading' ? (
                <Loader size={12} />
              ) : (
                <FileIcon size={14} />
              )}
              <Text size="xs" truncate>
                {textMediaPhase === 'loading'
                  ? t('files.deviceOpening', { path: textMedia.path })
                  : t('files.deviceReading', { path: textMedia.path })}
              </Text>
            </Group>
          </div>
        )
      ) : null}

      {musicMedia ? (
        musicMedia.phase === 3 ? (
          <Alert color="red" className="files-error" role="alert">
            <Text size="xs">
              {t('files.devicePlayFailed', {
                path: musicMedia.path,
                error: t(`files.${mediaErrorKey}`),
              })}
            </Text>
          </Alert>
        ) : (
          <div className="files-transfer-bar files-media-bar" role="status">
            <Group gap={6} wrap="nowrap" justify="space-between">
              <Group gap={6} wrap="nowrap">
                {musicMedia.phase === 1 ? (
                  <Loader size={12} />
                ) : (
                  <MusicIcon size={14} />
                )}
                <Text size="xs" truncate>
                  {musicMedia.phase === 1
                    ? t('files.devicePlayOpening', { path: musicMedia.path })
                    : t('files.devicePlaying', { path: musicMedia.path })}
                </Text>
              </Group>
              <Button
                size="compact-xs"
                variant="subtle"
                color="gray"
                leftSection={<StopIcon size={12} />}
                disabled={!online || mediaPending}
                onClick={() => void stopMediaOnDevice()}
              >
                {t('files.stopOnDevice')}
              </Button>
            </Group>
          </div>
        )
      ) : null}

      {videoMedia ? (
        videoMedia.phase === 3 ? (
          <Alert color="red" className="files-error" role="alert">
            <Text size="xs">
              {t('files.devicePlayFailed', {
                path: videoMedia.path,
                error: t(`files.${mediaErrorKey}`),
              })}
            </Text>
          </Alert>
        ) : (
          <div className="files-transfer-bar files-media-bar" role="status">
            <Group gap={6} wrap="nowrap" justify="space-between">
              <Group gap={6} wrap="nowrap">
                {videoMedia.phase === 1 ? (
                  <Loader size={12} />
                ) : videoMedia.paused ? (
                  <PauseIcon size={14} />
                ) : (
                  <VideoIcon size={14} />
                )}
                <Text size="xs" truncate>
                  {videoMedia.phase === 1
                    ? t('files.devicePlayOpening', { path: videoMedia.path })
                    : videoMedia.paused
                      ? t('files.devicePaused', { path: videoMedia.path })
                      : t('files.devicePlaying', { path: videoMedia.path })}
                </Text>
              </Group>
              <Group gap={4} wrap="nowrap">
                {videoMedia.phase === 2 ? (
                  <Button
                    size="compact-xs"
                    variant="subtle"
                    color="gray"
                    leftSection={
                      videoMedia.paused ? (
                        <PlayIcon size={12} />
                      ) : (
                        <PauseIcon size={12} />
                      )
                    }
                    disabled={!online || mediaPending}
                    onClick={() => void pauseVideoOnDevice(videoMedia.paused)}
                  >
                    {t(
                      videoMedia.paused
                        ? 'files.resumeOnDevice'
                        : 'files.pauseOnDevice',
                    )}
                  </Button>
                ) : null}
                <Button
                  size="compact-xs"
                  variant="subtle"
                  color="gray"
                  leftSection={<StopIcon size={12} />}
                  disabled={!online || mediaPending}
                  onClick={() => void stopMediaOnDevice()}
                >
                  {t('files.stopOnDevice')}
                </Button>
              </Group>
            </Group>
          </div>
        )
      ) : null}

      {!online ? (
        <Center mih="18vh">
          <Text size="sm" c="dimmed">
            {t('files.offline')}
          </Text>
        </Center>
      ) : (
        <>
          {creating !== null ? (
            <div className="files-create-bar">
              <FolderIcon size={15} />
              <TextInput
                size="xs"
                autoFocus
                value={creating}
                aria-label={t('files.createInput')}
                placeholder={t('files.createInput')}
                onChange={(event) => setCreating(event.currentTarget.value)}
                onKeyDown={(event) => {
                  event.stopPropagation();
                  if (event.key === 'Enter') {
                    event.preventDefault();
                    void confirmCreate();
                  } else if (event.key === 'Escape') {
                    event.preventDefault();
                    setCreating(null);
                  }
                }}
              />
              <Button size="compact-xs" onClick={() => void confirmCreate()}>
                {t('files.createConfirm')}
              </Button>
              <Button
                size="compact-xs"
                variant="subtle"
                color="gray"
                onClick={() => setCreating(null)}
              >
                {t('common.cancel')}
              </Button>
            </div>
          ) : null}

          <div className="files-browser" key={path}>
            {(loading || (!client && online)) && entries.length === 0 ? (
              <div className="files-skeleton" aria-hidden>
                <Text size="xs" c="dimmed">
                  {t('files.loading')}
                </Text>
                {Array.from({ length: 5 }, (_, index) => (
                  <div className="files-skeleton-row" key={index} />
                ))}
              </div>
            ) : entries.length === 0 ? (
              <Center className="files-empty">
                <Stack align="center" gap={4}>
                  <FolderIcon size={26} />
                  <Text size="sm" fw={500}>
                    {t('files.empty')}
                  </Text>
                  <Text size="xs" c="dimmed" ta="center">
                    {t('files.emptyHint')}
                  </Text>
                </Stack>
              </Center>
            ) : view === 'list' ? (
              renderList()
            ) : (
              renderGrid()
            )}

            {nextCursor !== null ? (
              <Group justify="center" className="files-load-more">
                <Button
                  size="xs"
                  variant="light"
                  loading={loadingMore}
                  onClick={loadMore}
                >
                  {t('files.loadMore')}
                </Button>
              </Group>
            ) : null}
          </div>

          <div className="files-status">
            <Text size="xs" c="dimmed">
              {selection.size > 0
                ? t('files.selected', { count: selection.size })
                : t('files.count', { shown: entries.length, total })}
            </Text>
          </div>

          {download ? (
            <div className="files-transfer-bar" role="status">
              <Group justify="space-between" gap={6} wrap="nowrap">
                <Text size="xs" truncate>
                  {downloadStatusText(download)}
                </Text>
                <Button
                  size="compact-xs"
                  variant="subtle"
                  color="gray"
                  onClick={cancelDownload}
                >
                  {t('files.downloadCancel')}
                </Button>
              </Group>
              <Progress
                size={4}
                value={
                  download.total > 0
                    ? Math.min(100, (download.loaded / download.total) * 100)
                    : 0
                }
              />
              <Text size="xs" c="dimmed">
                {formatBytes(download.loaded)} / {formatBytes(download.total)}
              </Text>
            </div>
          ) : null}
        </>
      )}

      {uploads.length > 0 ? (
        <div
          className="files-queue"
          role="region"
          aria-label={t('files.uploads')}
        >
          <div className="files-queue-head">
            <ActionIcon
              size="sm"
              variant="subtle"
              color="gray"
              aria-label={queueOpen ? t('files.collapse') : t('files.expand')}
              aria-expanded={queueOpen}
              onClick={() => setQueueOpen((open) => !open)}
            >
              {queueOpen ? (
                <ChevronDownIcon size={15} />
              ) : (
                <ChevronUpIcon size={15} />
              )}
            </ActionIcon>
            <Text size="xs" fw={600} className="files-queue-title">
              {t('files.uploads')}
            </Text>
            <Text size="xs" c="dimmed">
              {t('files.uploadsSummary', {
                done: doneUploads,
                total: uploads.length,
              })}
            </Text>
            {doneUploads > 0 ? (
              <Button
                size="compact-xs"
                variant="subtle"
                onClick={clearDoneUploads}
              >
                {t('files.uploadClearDone')}
              </Button>
            ) : null}
          </div>
          {queueOpen ? (
            <ul className="files-queue-list">
              {uploads.map((item) => {
                const statusText =
                  item.conflict || (item.status === 'error' && /exist/i.test(item.error ?? ''))
                    ? t('files.uploadError')
                    : item.status === 'queued'
                      ? t('files.uploadQueued')
                      : item.status === 'uploading'
                        ? t('files.uploadUploading')
                        : item.status === 'done'
                          ? t('files.uploadDone')
                          : item.status === 'cancelled'
                            ? t('files.uploadCancelled')
                            : t('files.uploadError');
                const conflict =
                  item.conflict === true ||
                  (item.status === 'error' && /exist/i.test(item.error ?? ''));
                return (
                  <li
                    key={item.id}
                    className={`files-queue-item is-${item.status}`}
                  >
                    <Group justify="space-between" gap={6} wrap="nowrap">
                      <Text size="xs" truncate>
                        {item.name}
                      </Text>
                      <Text size="xs" c="dimmed">
                        {statusText}
                      </Text>
                    </Group>
                    {item.status === 'uploading' ||
                    item.status === 'done' ||
                    item.loaded > 0 ? (
                      <Progress
                        size={4}
                        value={
                          item.total > 0
                            ? Math.min(100, (item.loaded / item.total) * 100)
                            : 100
                        }
                      />
                    ) : null}
                    {item.status === 'uploading' ? (
                      <Text size="xs" c="dimmed">
                        {formatBytes(item.loaded)} / {formatBytes(item.total)}
                      </Text>
                    ) : null}
                    {item.status === 'error' || conflict ? (
                      <Text size="xs" c="red" className="files-queue-error">
                        {conflict
                          ? t('files.uploadAlreadyExists')
                          : item.error ?? t('files.uploadError')}
                      </Text>
                    ) : null}
                    <Group gap={4} justify="flex-end" className="files-queue-actions">
                      {item.status === 'queued' ||
                      item.status === 'uploading' ? (
                        <Button
                          size="compact-xs"
                          variant="subtle"
                          color="gray"
                          onClick={() => cancelUpload(item.id)}
                        >
                          {t('files.uploadCancel')}
                        </Button>
                      ) : null}
                      {item.status === 'error' && conflict ? (
                        <Button
                          size="compact-xs"
                          onClick={() => overwriteUpload(item.id)}
                        >
                          {t('files.uploadOverwrite')}
                        </Button>
                      ) : null}
                      {item.status === 'error' && !conflict ? (
                        <Button
                          size="compact-xs"
                          onClick={() => retryUpload(item.id)}
                        >
                          {t('files.uploadRetry')}
                        </Button>
                      ) : null}
                      {item.status === 'cancelled' ? (
                        <Button
                          size="compact-xs"
                          onClick={() => retryUpload(item.id)}
                        >
                          {t('files.uploadRetry')}
                        </Button>
                      ) : null}
                      {item.status !== 'uploading' &&
                      item.status !== 'queued' ? (
                        <Button
                          size="compact-xs"
                          variant="subtle"
                          color="gray"
                          onClick={() => removeUpload(item.id)}
                        >
                          {t('files.uploadRemove')}
                        </Button>
                      ) : null}
                    </Group>
                  </li>
                );
              })}
            </ul>
          ) : null}
        </div>
      ) : null}

      {menu ? (
        <div
          ref={menuRef}
          className="files-menu"
          role="menu"
          aria-label={t('files.contextMenu')}
          style={{ left: menu.x, top: menu.y }}
          onKeyDown={onMenuKeyDown}
        >
          <button
            type="button"
            role="menuitem"
            className="files-menu-item"
            onClick={() => {
              const entry = menu.entry;
              setMenu(null);
              openEntry(entry);
            }}
          >
            {menu.entry.dir ? <FolderIcon size={15} /> : <EyeIcon size={15} />}
            <span>
              {menu.entry.dir ? t('files.open') : t('files.preview')}
            </span>
          </button>
          {!menu.entry.dir && isTextName(menu.entry.name) ? (
            <button
              type="button"
              role="menuitem"
              className="files-menu-item"
              disabled={!canOpenText}
              onClick={() => void openTextOnDevice(menu.entry)}
            >
              <FileIcon size={15} />
              <span>{t('files.readOnDevice')}</span>
            </button>
          ) : null}
          {!menu.entry.dir && isMusicName(menu.entry.name) ? (
            <button
              type="button"
              role="menuitem"
              className="files-menu-item"
              disabled={!canPlayMusic}
              onClick={() => void playMusicOnDevice(menu.entry)}
            >
              <PlayIcon size={15} />
              <span>{t('files.playOnDevice')}</span>
            </button>
          ) : null}
          {!menu.entry.dir &&
          isVideoName(menu.entry.name) &&
          showVideoOnDevice ? (
            <button
              type="button"
              role="menuitem"
              className="files-menu-item"
              disabled={!canPlayVideo}
              onClick={() => void playMusicOnDevice(menu.entry)}
            >
              <VideoIcon size={15} />
              <span>{t('files.playOnDevice')}</span>
            </button>
          ) : null}
          {menu.entry.dir ? (
            <button
              type="button"
              role="menuitem"
              className="files-menu-item"
              onClick={() => {
                const entry = menu.entry;
                setMenu(null);
                void startArchive([entry], null);
              }}
            >
              <DownloadIcon size={15} />
              <span>{t('files.downloadZip')}</span>
            </button>
          ) : isVlrFile(menu.entry.name) ? (
            <>
              <button
                type="button"
                role="menuitem"
                className="files-menu-item"
                onClick={() => {
                  const entry = menu.entry;
                  setMenu(null);
                  void downloadOne(entry, 'original');
                }}
              >
                <DownloadIcon size={15} />
                <span>{t('files.downloadOriginal')}</span>
              </button>
              <button
                type="button"
                role="menuitem"
                className="files-menu-item"
                onClick={() => {
                  const entry = menu.entry;
                  setMenu(null);
                  void downloadOne(entry, 'converted');
                }}
              >
                <DownloadIcon size={15} />
                <span>{t('files.downloadConverted')}</span>
              </button>
            </>
          ) : (
            <button
              type="button"
              role="menuitem"
              className="files-menu-item"
              onClick={() => {
                const entry = menu.entry;
                setMenu(null);
                void downloadOne(entry, 'original');
              }}
            >
              <DownloadIcon size={15} />
              <span>{t('files.download')}</span>
            </button>
          )}
          <button
            type="button"
            role="menuitem"
            className="files-menu-item"
            onClick={() => beginRename(menu.entry)}
          >
            <EditIcon size={15} />
            <span>{t('files.rename')}</span>
          </button>
          <button
            type="button"
            role="menuitem"
            className="files-menu-item is-danger"
            onClick={() => askDelete([menu.entry])}
          >
            <TrashIcon size={15} />
            <span>{t('files.delete')}</span>
          </button>
        </div>
      ) : null}

      <Modal
        opened={confirmDelete !== null}
        onClose={() => setConfirmDelete(null)}
        title={t('files.deleteTitle', { count: confirmDelete?.length ?? 0 })}
        centered
        size="sm"
      >
        <Stack gap="sm">
          <Text size="sm">{t('files.deleteBody')}</Text>
          {confirmDelete && confirmDelete.length > 0 ? (
            <Stack gap={2}>
              {confirmDelete.slice(0, 5).map((entry) => (
                <Text size="xs" key={entry.path} className="files-delete-name">
                  {entry.path}
                </Text>
              ))}
              {confirmDelete.length > 5 ? (
                <Text size="xs" c="dimmed">
                  +{confirmDelete.length - 5}
                </Text>
              ) : null}
            </Stack>
          ) : null}
          <Group justify="flex-end" gap="xs">
            <Button
              size="xs"
              variant="subtle"
              color="gray"
              onClick={() => setConfirmDelete(null)}
            >
              {t('common.cancel')}
            </Button>
            <Button
              size="xs"
              color="red"
              leftSection={<TrashIcon size={14} />}
              onClick={() => void performDelete()}
            >
              {t('files.deleteConfirm')}
            </Button>
          </Group>
        </Stack>
      </Modal>

      <Modal
        opened={archivePrompt !== null}
        onClose={() => setArchivePrompt(null)}
        title={t('files.archiveTitle')}
        centered
        size="sm"
      >
        <Stack gap="sm">
          <Text size="sm">{t('files.archiveHint')}</Text>
          <Text size="xs" c="dimmed">
            {t('files.archiveConvertCount', {
              count: archivePrompt?.plan.convertibleCount ?? 0,
            })}
          </Text>
          <Group justify="flex-end" gap="xs" wrap="wrap">
            <Button
              size="xs"
              variant="subtle"
              color="gray"
              onClick={() => setArchivePrompt(null)}
            >
              {t('common.cancel')}
            </Button>
            <Button
              size="xs"
              variant="light"
              leftSection={<DownloadIcon size={14} />}
              onClick={() => {
                const prompt = archivePrompt;
                setArchivePrompt(null);
                if (prompt) {
                  void startArchive(prompt.targets, false, prompt.plan);
                }
              }}
            >
              {t('files.archiveOriginal')}
            </Button>
            <Button
              size="xs"
              leftSection={<DownloadIcon size={14} />}
              onClick={() => {
                const prompt = archivePrompt;
                setArchivePrompt(null);
                if (prompt) {
                  void startArchive(prompt.targets, true, prompt.plan);
                }
              }}
            >
              {t('files.archiveConvert')}
            </Button>
          </Group>
        </Stack>
      </Modal>

      {renderPreview()}

      {dragOver ? (
        <div className="files-drop-overlay" aria-hidden>
          <UploadIcon size={24} />
          <Text size="sm" fw={600}>
            {t('files.dragDrop')}
          </Text>
        </div>
      ) : null}
    </div>
  );
}
