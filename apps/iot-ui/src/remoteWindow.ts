import type { RemoteForm } from './remoteProtocol';

interface ScreenLike {
  availWidth?: number;
  availHeight?: number;
  availLeft?: number;
  availTop?: number;
  isPrimary?: boolean;
}

interface ScreenDetailsLike {
  currentScreen?: ScreenLike;
  screens?: ScreenLike[];
}

interface WindowWithScreenDetails extends Window {
  getScreenDetails?: () => Promise<ScreenDetailsLike>;
}

export interface RemoteWindowBox {
  width: number;
  height: number;
  left: number;
  top: number;
}

export interface RemoteWindowOpenResult {
  opened: boolean;
  url: string;
}

const REMOTE_WINDOW_ASPECT = 4 / 3;
const REMOTE_WINDOW_TOOLBAR_HEIGHT = 96;
const REMOTE_WINDOW_MARGIN = 24;
const REMOTE_WINDOW_MIN_WIDTH = 360;
const REMOTE_WINDOW_MIN_HEIGHT = 320;
const REMOTE_WINDOW_MAX_WIDTH = 1280;
const REMOTE_WINDOW_MAX_HEIGHT = 960;
const REMOTE_WINDOW_PREFERRED_WIDTH = 960;

export function remoteWindowUrl(
  entryId: string,
  form: RemoteForm,
  location: Pick<Location, 'origin' | 'pathname' | 'search'> = window.location,
): string {
  return `${location.origin}${location.pathname}${location.search}#/remote/${encodeURIComponent(entryId)}/${encodeURIComponent(form)}`;
}

export function parseRemoteWindowHash(
  hash: string,
): { entryId: string; form: RemoteForm } | null {
  const cleaned = hash.replace(/^#\/?/, '');
  if (!cleaned.startsWith('remote/')) {
    return null;
  }
  const rest = cleaned.slice('remote/'.length);
  const slash = rest.indexOf('/');
  if (slash <= 0) {
    return null;
  }
  const idPart = rest.slice(0, slash);
  const formPart = rest.slice(slash + 1);
  if (formPart !== 'mirror' && formPart !== 'scene') {
    return null;
  }
  try {
    const entryId = decodeURIComponent(idPart);
    return entryId ? { entryId, form: formPart } : null;
  } catch {
    return null;
  }
}

export function remoteWindowBox(screen: ScreenLike | undefined): RemoteWindowBox | null {
  if (!screen || typeof screen.availWidth !== 'number' || typeof screen.availHeight !== 'number') {
    return null;
  }
  const availWidth = Math.max(1, Math.floor(screen.availWidth));
  const availHeight = Math.max(1, Math.floor(screen.availHeight));
  const availLeft = typeof screen.availLeft === 'number' ? Math.floor(screen.availLeft) : 0;
  const availTop = typeof screen.availTop === 'number' ? Math.floor(screen.availTop) : 0;
  const maxWidth = Math.max(
    REMOTE_WINDOW_MIN_WIDTH,
    Math.min(REMOTE_WINDOW_MAX_WIDTH, availWidth - REMOTE_WINDOW_MARGIN * 2),
  );
  const maxHeight = Math.max(
    REMOTE_WINDOW_MIN_HEIGHT,
    Math.min(REMOTE_WINDOW_MAX_HEIGHT, availHeight - REMOTE_WINDOW_MARGIN * 2),
  );
  const maxContentHeight = Math.max(1, maxHeight - REMOTE_WINDOW_TOOLBAR_HEIGHT);
  const fittedWidth = Math.min(
    REMOTE_WINDOW_PREFERRED_WIDTH,
    maxWidth,
    Math.floor(maxContentHeight * REMOTE_WINDOW_ASPECT),
  );
  const width = Math.max(REMOTE_WINDOW_MIN_WIDTH, Math.floor(fittedWidth));
  const contentHeight = Math.min(maxContentHeight, Math.ceil(width / REMOTE_WINDOW_ASPECT));
  const height = Math.max(
    REMOTE_WINDOW_MIN_HEIGHT,
    Math.min(maxHeight, Math.ceil(contentHeight + REMOTE_WINDOW_TOOLBAR_HEIGHT)),
  );
  const maxLeft = availLeft + Math.max(0, availWidth - width);
  const maxTop = availTop + Math.max(0, availHeight - height);
  const left = Math.max(
    availLeft,
    Math.min(maxLeft, availLeft + Math.floor((availWidth - width) / 2)),
  );
  const top = Math.max(
    availTop,
    Math.min(maxTop, availTop + Math.floor((availHeight - height) / 2)),
  );
  return { width, height, left, top };
}

export function remoteWindowFeatures(screen: ScreenLike | undefined): string {
  const box = remoteWindowBox(screen);
  if (!box) {
    return 'popup=yes';
  }
  return `popup=yes,width=${box.width},height=${box.height},left=${box.left},top=${box.top}`;
}

function enhancePlacement(
  opened: Window,
  target: WindowWithScreenDetails,
  screen: ScreenLike | undefined,
): void {
  if (typeof target.getScreenDetails !== 'function') {
    return;
  }
  if (typeof opened.resizeTo !== 'function' || typeof opened.moveTo !== 'function') {
    return;
  }
  void target
    .getScreenDetails()
    .then((details) => {
      const screens = details.screens ?? [];
      const selected =
        details.currentScreen ??
        screens.find((candidate) => candidate.isPrimary) ??
        screens[0] ??
        screen;
      const box = remoteWindowBox(selected);
      if (!box) {
        return;
      }
      try {
        opened.resizeTo(box.width, box.height);
        opened.moveTo(box.left, box.top);
      } catch {
        // The window is already open with its initial placement; resizing is an enhancement.
      }
    })
    .catch(() => {
      // Permission denied or unavailable: the synchronously opened popup stays usable.
    });
}

/**
 * Opens a dedicated remote-screen window. The popup call stays synchronous so browsers keep
 * the user gesture; Window Management is only an optional placement enhancement afterwards.
 */
export function openRemoteWindow(entryId: string, form: RemoteForm): RemoteWindowOpenResult {
  const url = remoteWindowUrl(entryId, form);
  const target = window as WindowWithScreenDetails;
  const screen = target.screen as ScreenLike | undefined;
  const opened = window.open(url, '_blank', remoteWindowFeatures(screen));
  if (!opened) {
    return { opened: false, url };
  }
  enhancePlacement(opened, target, screen);
  return { opened: true, url };
}

export function requestRemoteWindow(
  entryId: string,
  form: RemoteForm,
  onOpenWindow?: () => void,
): RemoteWindowOpenResult | null {
  if (onOpenWindow) {
    onOpenWindow();
    return null;
  }
  return openRemoteWindow(entryId, form);
}
