import { useEffect, useRef, useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import type { RemoteForm } from '../remoteProtocol';

export const MAX_REMOTE_DISPLAY_SIZE = 8192;

export interface RemoteDisplay {
  width: number;
  height: number;
  /** False while touch-scroll mode owns drags; pointer handlers must not send input. */
  interactive: boolean;
}

interface DisplaySize {
  width: number;
  height: number;
}

export function remoteViewportStorageKey(entryId: string, form: RemoteForm): string {
  return `vanling.remote-viewport.${entryId}.${form}`;
}

function clampSize(value: number, fallback: number): number {
  if (!Number.isFinite(value) || value <= 0) {
    return fallback;
  }
  return Math.min(MAX_REMOTE_DISPLAY_SIZE, Math.max(1, Math.round(value)));
}

function loadStoredSize(key: string): DisplaySize | null {
  if (typeof localStorage === 'undefined') {
    return null;
  }
  try {
    const raw = localStorage.getItem(key);
    if (!raw) {
      return null;
    }
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object') {
      return null;
    }
    const row = parsed as Record<string, unknown>;
    if (
      typeof row.width !== 'number' ||
      typeof row.height !== 'number' ||
      !Number.isFinite(row.width) ||
      !Number.isFinite(row.height) ||
      row.width <= 0 ||
      row.height <= 0
    ) {
      return null;
    }
    return {
      width: clampSize(row.width, 1),
      height: clampSize(row.height, 1),
    };
  } catch {
    return null;
  }
}

/**
 * Shared scrollable local display for the three remote forms. Sizes are browser display
 * pixels only; device logical resolution and hit coordinates stay untouched.
 */
export function RemoteViewport({
  entryId,
  form,
  naturalWidth,
  naturalHeight,
  children,
}: {
  entryId: string;
  form: RemoteForm;
  naturalWidth: number;
  naturalHeight: number;
  children: (display: RemoteDisplay) => ReactNode;
}) {
  const { t } = useTranslation();
  const storageKey = remoteViewportStorageKey(entryId, form);
  const baseWidth = clampSize(naturalWidth, 1);
  const baseHeight = clampSize(naturalHeight, 1);
  const [custom, setCustom] = useState<DisplaySize | null>(() => loadStoredSize(storageKey));
  const [touchScroll, setTouchScroll] = useState(false);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const keyRef = useRef(storageKey);
  const width = custom?.width ?? baseWidth;
  const height = custom?.height ?? baseHeight;

  useEffect(() => {
    if (keyRef.current === storageKey) {
      return;
    }
    keyRef.current = storageKey;
    setCustom(loadStoredSize(storageKey));
    setTouchScroll(false);
  }, [storageKey]);

  const store = (next: DisplaySize | null) => {
    setCustom(next);
    if (typeof localStorage === 'undefined') {
      return;
    }
    try {
      if (next) {
        localStorage.setItem(storageKey, JSON.stringify(next));
      } else {
        localStorage.removeItem(storageKey);
      }
    } catch {
      // Storage may be unavailable; the local display still applies for this session.
    }
  };

  const changeSize = (axis: 'width' | 'height', value: number) => {
    if (!Number.isFinite(value) || value <= 0) {
      return;
    }
    const next =
      axis === 'width'
        ? { width: clampSize(value, width), height }
        : { width, height: clampSize(value, height) };
    store(next);
  };

  const fit = () => {
    const available = scrollRef.current?.clientWidth ?? 0;
    const fittedWidth = clampSize(available > 0 ? available : baseWidth, baseWidth);
    const fittedHeight = clampSize((fittedWidth * baseHeight) / baseWidth, baseHeight);
    store({ width: fittedWidth, height: fittedHeight });
  };

  const reset = () => {
    store(null);
    setTouchScroll(false);
  };

  return (
    <div className="remote-viewport-shell">
      <div className="remote-viewport-controls">
        <label className="remote-viewport-size">
          <span>{t('remote.viewport.width')}</span>
          <input
            type="number"
            min={1}
            max={MAX_REMOTE_DISPLAY_SIZE}
            value={width}
            aria-label={t('remote.viewport.width')}
            data-testid={`remote-size-${form}-width`}
            onChange={(event) => changeSize('width', event.currentTarget.valueAsNumber)}
          />
        </label>
        <label className="remote-viewport-size">
          <span>{t('remote.viewport.height')}</span>
          <input
            type="number"
            min={1}
            max={MAX_REMOTE_DISPLAY_SIZE}
            value={height}
            aria-label={t('remote.viewport.height')}
            data-testid={`remote-size-${form}-height`}
            onChange={(event) => changeSize('height', event.currentTarget.valueAsNumber)}
          />
        </label>
        <button type="button" className="remote-viewport-button" onClick={fit}>
          {t('remote.viewport.fit')}
        </button>
        <button type="button" className="remote-viewport-button" onClick={reset}>
          {t('remote.viewport.reset')}
        </button>
        <button
          type="button"
          className={`remote-viewport-button${touchScroll ? ' active' : ''}`}
          aria-pressed={touchScroll}
          title={t('remote.viewport.touchScrollHint')}
          onClick={() => setTouchScroll((value) => !value)}
        >
          {t('remote.viewport.touchScroll')}
        </button>
        <span className="remote-viewport-logical">
          {t('remote.viewport.logical', { width: baseWidth, height: baseHeight })}
        </span>
      </div>
      <div
        ref={scrollRef}
        className={`remote-viewport-scroll${touchScroll ? ' scroll-touch' : ''}`}
        data-testid={`remote-viewport-${form}`}
        tabIndex={0}
      >
        <div
          className="remote-viewport-stage"
          data-testid={`remote-stage-${form}`}
          style={{ width, height }}
        >
          {children({ width, height, interactive: !touchScroll })}
        </div>
      </div>
    </div>
  );
}
