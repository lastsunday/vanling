import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Button, Popover, Stack } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { SlidersIcon } from './Icons';
import type { RemoteForm } from '../remoteProtocol';
import { readStoredRecord, writeStoredValue } from '../remoteStorage';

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

function sameSize(left: DisplaySize, right: DisplaySize): boolean {
  return left.width === right.width && left.height === right.height;
}

function loadStoredSize(key: string): DisplaySize | null {
  const row = readStoredRecord(key);
  if (
    !row ||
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
}

export function fitRemoteDisplay(
  baseWidth: number,
  baseHeight: number,
  availableWidth: number,
  availableHeight: number,
): DisplaySize {
  const width = clampSize(baseWidth, 1);
  const height = clampSize(baseHeight, 1);
  const widthLimit = availableWidth > 0 ? availableWidth : width;
  const heightLimit =
    Number.isFinite(availableHeight) && availableHeight > 0 ? availableHeight : Infinity;
  const scale = Math.min(
    widthLimit / width,
    heightLimit / height,
    MAX_REMOTE_DISPLAY_SIZE / width,
    MAX_REMOTE_DISPLAY_SIZE / height,
  );
  if (!Number.isFinite(scale) || scale <= 0) {
    return { width, height };
  }
  return {
    width: Math.max(1, Math.floor(width * scale)),
    height: Math.max(1, Math.floor(height * scale)),
  };
}

function parseCssLength(value: string): number {
  const trimmed = value.trim();
  if (!trimmed || trimmed === 'none' || trimmed === 'normal') {
    return Number.NaN;
  }
  const px = /^(-?\d*\.?\d+)px$/.exec(trimmed);
  if (px) {
    return Number(px[1]);
  }
  const vh = /^(-?\d*\.?\d+)vh$/.exec(trimmed);
  if (vh) {
    return (Number(vh[1]) * window.innerHeight) / 100;
  }
  const min = /^min\((.+)\)$/.exec(trimmed);
  if (min) {
    const parts = min[1]
      .split(',')
      .map(parseCssLength)
      .filter((part) => Number.isFinite(part));
    if (parts.length > 0) {
      return Math.min(...parts);
    }
  }
  return Number.NaN;
}

function measureRemoteFit(
  element: HTMLElement,
  baseWidth: number,
  baseHeight: number,
): DisplaySize {
  const style = getComputedStyle(element);
  const borderX =
    (Number.parseFloat(style.borderLeftWidth) || 0) +
    (Number.parseFloat(style.borderRightWidth) || 0);
  const borderY =
    (Number.parseFloat(style.borderTopWidth) || 0) +
    (Number.parseFloat(style.borderBottomWidth) || 0);
  const rect = element.getBoundingClientRect();
  const availableWidth =
    element.clientWidth > 0 ? element.clientWidth : Math.max(0, rect.width - borderX);
  const maxHeight = parseCssLength(style.maxHeight);
  let availableHeight = Number.POSITIVE_INFINITY;
  if (Number.isFinite(maxHeight) && maxHeight > 0) {
    availableHeight = Math.max(1, maxHeight - borderY);
  } else if (element.clientHeight > 0) {
    availableHeight = element.clientHeight;
  } else if (rect.height > borderY) {
    availableHeight = rect.height - borderY;
  }
  return fitRemoteDisplay(baseWidth, baseHeight, availableWidth, availableHeight);
}

/** Shared display for the remote forms; standalone windows auto-fit to both axes. */
export function RemoteViewport({
  entryId,
  form,
  naturalWidth,
  naturalHeight,
  standalone = false,
  settings,
  children,
}: {
  entryId: string;
  form: RemoteForm;
  naturalWidth: number;
  naturalHeight: number;
  standalone?: boolean;
  settings?: ReactNode;
  children: (display: RemoteDisplay) => ReactNode;
}) {
  const { t } = useTranslation();
  const storageKey = remoteViewportStorageKey(entryId, form);
  const baseWidth = clampSize(naturalWidth, 1);
  const baseHeight = clampSize(naturalHeight, 1);
  const [custom, setCustom] = useState<DisplaySize | null>(() =>
    standalone ? null : loadStoredSize(storageKey),
  );
  const [autoFit, setAutoFit] = useState(standalone);
  const [fitted, setFitted] = useState<DisplaySize | null>(null);
  const [touchScroll, setTouchScroll] = useState(false);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const keyRef = useRef(storageKey);
  const width = standalone && autoFit && fitted ? fitted.width : (custom?.width ?? baseWidth);
  const height = standalone && autoFit && fitted ? fitted.height : (custom?.height ?? baseHeight);

  useEffect(() => {
    if (keyRef.current === storageKey) {
      return;
    }
    keyRef.current = storageKey;
    setCustom(standalone ? null : loadStoredSize(storageKey));
    setAutoFit(standalone);
    setFitted(null);
    setTouchScroll(false);
  }, [storageKey, standalone]);

  useEffect(() => {
    if (!standalone || !autoFit) {
      return;
    }
    const element = scrollRef.current;
    if (!element) {
      return;
    }
    const update = () => {
      const next = measureRemoteFit(element, baseWidth, baseHeight);
      setFitted((current) => (current && sameSize(current, next) ? current : next));
    };
    update();
    const observer =
      typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(update);
    observer?.observe(element);
    window.addEventListener('resize', update);
    return () => {
      observer?.disconnect();
      window.removeEventListener('resize', update);
    };
  }, [standalone, autoFit, baseWidth, baseHeight]);

  const store = (next: DisplaySize | null) => {
    setCustom(next);
    if (!standalone) {
      writeStoredValue(storageKey, next);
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
    if (standalone) {
      setAutoFit(false);
      setCustom(next);
    } else {
      store(next);
    }
  };

  const fit = () => {
    const element = scrollRef.current;
    if (!element) {
      return;
    }
    const next = measureRemoteFit(element, baseWidth, baseHeight);
    if (standalone) {
      setCustom(null);
      setAutoFit(true);
      setFitted(next);
    } else {
      store(next);
    }
  };

  const reset = () => {
    setTouchScroll(false);
    if (standalone) {
      setCustom(null);
      setAutoFit(true);
      const element = scrollRef.current;
      if (element) {
        setFitted(measureRemoteFit(element, baseWidth, baseHeight));
      }
    } else {
      store(null);
    }
  };

  const controls = (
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
  );

  return (
    <div className={`remote-viewport-shell${standalone ? ' remote-viewport-standalone' : ''}`}>
      {standalone ? (
        <div className="remote-viewport-window-toolbar">
          <Popover position="bottom-end" offset={6} width={320} shadow="md" withinPortal>
            <Popover.Target>
              <Button
                size="compact-xs"
                variant="subtle"
                color="gray"
                leftSection={<SlidersIcon size={14} />}
              >
                {t('remote.settings')}
              </Button>
            </Popover.Target>
            <Popover.Dropdown className="card-popover remote-window-settings">
              <Stack gap="xs">
                {settings}
                {controls}
              </Stack>
            </Popover.Dropdown>
          </Popover>
        </div>
      ) : (
        controls
      )}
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
