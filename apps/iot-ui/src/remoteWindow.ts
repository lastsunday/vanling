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

export function remoteWindowUrl(
  entryId: string,
  form: RemoteForm,
  location: Pick<Location, 'origin' | 'pathname' | 'search'> = window.location,
): string {
  return `${location.origin}${location.pathname}${location.search}#/device/${encodeURIComponent(entryId)}/${encodeURIComponent(form)}`;
}

export function remoteWindowFeatures(screen: ScreenLike | undefined): string {
  if (!screen || typeof screen.availWidth !== 'number' || typeof screen.availHeight !== 'number') {
    return 'popup=yes';
  }
  const width = Math.max(360, Math.min(1280, Math.floor(screen.availWidth)));
  const height = Math.max(320, Math.min(960, Math.floor(screen.availHeight)));
  const left = typeof screen.availLeft === 'number' ? Math.floor(screen.availLeft) : 0;
  const top = typeof screen.availTop === 'number' ? Math.floor(screen.availTop) : 0;
  return `popup=yes,width=${width},height=${height},left=${left},top=${top}`;
}

/**
 * Opens another window for the same device/view selection. Window Management is an optional
 * user-gesture enhancement only; a manual popup stays available when it is missing or refused.
 */
export async function openRemoteWindow(
  entryId: string,
  form: RemoteForm,
): Promise<Window | null> {
  const url = remoteWindowUrl(entryId, form);
  const target = window as WindowWithScreenDetails;
  if (typeof target.getScreenDetails === 'function') {
    try {
      const details = await target.getScreenDetails();
      const screens = details.screens ?? [];
      const screen =
        details.currentScreen ?? screens.find((candidate) => candidate.isPrimary) ?? screens[0];
      const features = remoteWindowFeatures(screen);
      return window.open(url, '_blank', features);
    } catch {
      // Permission denied or unavailable: use the manual popup path below.
    }
  }
  return window.open(url, '_blank', 'noopener');
}

export function requestRemoteWindow(
  entryId: string,
  form: RemoteForm,
  onOpenWindow?: () => void,
): void {
  if (onOpenWindow) {
    onOpenWindow();
    return;
  }
  void openRemoteWindow(entryId, form);
}
