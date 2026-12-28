import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import {
  MAX_REMOTE_DISPLAY_SIZE,
  RemoteViewport,
  fitRemoteDisplay,
  remoteViewportStorageKey,
} from '../src/components/RemoteViewport';
import '../src/i18n';

const ENTRY = 'device-viewport-test';

beforeEach(() => {
  localStorage.setItem('vanling.lang', 'en');
  localStorage.removeItem(remoteViewportStorageKey(ENTRY, 'mirror'));
  localStorage.removeItem(remoteViewportStorageKey(ENTRY, 'scene'));
  localStorage.removeItem(remoteViewportStorageKey('device-viewport-other', 'mirror'));
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function wrap(node: ReactNode) {
  return <MantineProvider env="test">{node}</MantineProvider>;
}

function viewport(form: 'mirror' | 'scene' = 'mirror', entryId = ENTRY) {
  return render(
    wrap(
      <RemoteViewport
        entryId={entryId}
        form={form}
        naturalWidth={320}
        naturalHeight={240}
      >
        {(display) => (
          <div
            data-testid="viewport-display"
            data-width={display.width}
            data-height={display.height}
            data-interactive={String(display.interactive)}
          />
        )}
      </RemoteViewport>,
    ),
  );
}

describe('shared remote viewport', () => {
  it('starts at the natural size, persists per entry/form and resets or clamps edits', () => {
    const first = viewport();
    const stage = screen.getByTestId('remote-stage-mirror');
    expect(stage.style.width).toBe('320px');
    expect(stage.style.height).toBe('240px');
    expect(screen.getByTestId('viewport-display').dataset.interactive).toBe('true');

    fireEvent.change(screen.getByTestId('remote-size-mirror-width'), {
      target: { value: '640' },
    });
    fireEvent.change(screen.getByTestId('remote-size-mirror-height'), {
      target: { value: '480' },
    });
    expect(stage.style.width).toBe('640px');
    expect(stage.style.height).toBe('480px');
    expect(JSON.parse(localStorage.getItem(remoteViewportStorageKey(ENTRY, 'mirror'))!)).toEqual({
      width: 640,
      height: 480,
    });

    fireEvent.change(screen.getByTestId('remote-size-mirror-width'), {
      target: { value: '0' },
    });
    expect(stage.style.width).toBe('640px');
    fireEvent.change(screen.getByTestId('remote-size-mirror-width'), {
      target: { value: '999999' },
    });
    expect(stage.style.width).toBe(`${MAX_REMOTE_DISPLAY_SIZE}px`);

    first.unmount();
    viewport();
    expect(screen.getByTestId('remote-stage-mirror').style.width).toBe(
      `${MAX_REMOTE_DISPLAY_SIZE}px`,
    );
    expect(screen.getByTestId('remote-stage-mirror').style.height).toBe('480px');

    fireEvent.click(screen.getByRole('button', { name: 'Reset' }));
    expect(screen.getByTestId('remote-stage-mirror').style.width).toBe('320px');
    expect(screen.getByTestId('remote-stage-mirror').style.height).toBe('240px');
    expect(localStorage.getItem(remoteViewportStorageKey(ENTRY, 'mirror'))).toBeNull();
  });

  it('keeps display sizes independent per form and device and ignores corrupt storage', () => {
    localStorage.setItem(remoteViewportStorageKey(ENTRY, 'scene'), '{');
    const view = viewport();
    fireEvent.change(screen.getByTestId('remote-size-mirror-width'), {
      target: { value: '500' },
    });
    fireEvent.change(screen.getByTestId('remote-size-mirror-height'), {
      target: { value: '300' },
    });

    view.rerender(
      wrap(
        <RemoteViewport entryId={ENTRY} form="scene" naturalWidth={320} naturalHeight={240}>
          {(display) => (
            <div data-testid="viewport-display" data-width={display.width} />
          )}
        </RemoteViewport>,
      ),
    );
    expect(screen.getByTestId('remote-stage-scene').style.width).toBe('320px');
    expect(screen.getByTestId('viewport-display').dataset.width).toBe('320');

    view.rerender(
      wrap(
        <RemoteViewport
          entryId="device-viewport-other"
          form="mirror"
          naturalWidth={320}
          naturalHeight={240}
        >
          {(display) => (
            <div data-testid="viewport-display" data-width={display.width} />
          )}
        </RemoteViewport>,
      ),
    );
    expect(screen.getByTestId('viewport-display').dataset.width).toBe('320');

    view.rerender(
      wrap(
        <RemoteViewport entryId={ENTRY} form="mirror" naturalWidth={320} naturalHeight={240}>
          {(display) => (
            <div data-testid="viewport-display" data-width={display.width} />
          )}
        </RemoteViewport>,
      ),
    );
    expect(screen.getByTestId('viewport-display').dataset.width).toBe('500');
    expect(screen.getByTestId('remote-stage-mirror').style.height).toBe('300px');
  });

  it('toggles touch-scroll mode to stop device input and fits the natural aspect ratio', () => {
    viewport();
    const scroll = screen.getByTestId('remote-viewport-mirror');
    const stage = screen.getByTestId('remote-stage-mirror');
    Object.defineProperty(scroll, 'clientWidth', { configurable: true, value: 480 });

    fireEvent.click(screen.getByRole('button', { name: 'Fit' }));
    expect(stage.style.width).toBe('480px');
    expect(stage.style.height).toBe('360px');

    const toggle = screen.getByRole('button', { name: 'Touch scroll' });
    expect(toggle.getAttribute('aria-pressed')).toBe('false');
    fireEvent.click(toggle);
    expect(toggle.getAttribute('aria-pressed')).toBe('true');
    expect(scroll.className).toContain('scroll-touch');
    expect(screen.getByTestId('viewport-display').dataset.interactive).toBe('false');
    fireEvent.click(toggle);
    expect(scroll.className).not.toContain('scroll-touch');
    expect(screen.getByTestId('viewport-display').dataset.interactive).toBe('true');
  });

  it('fits both axes and preserves aspect ratio against the container height cap', () => {
    expect(fitRemoteDisplay(400, 300, 480, 240)).toEqual({ width: 320, height: 240 });
    expect(fitRemoteDisplay(320, 240, 800, 360)).toEqual({ width: 480, height: 360 });

    viewport();
    const scroll = screen.getByTestId('remote-viewport-mirror');
    const stage = screen.getByTestId('remote-stage-mirror');
    Object.defineProperty(scroll, 'clientWidth', { configurable: true, value: 800 });
    scroll.style.maxHeight = '360px';

    fireEvent.click(screen.getByRole('button', { name: 'Fit' }));
    expect(stage.style.width).toBe('480px');
    expect(stage.style.height).toBe('360px');
  });

  it('auto-fits standalone windows on resize and moves manual controls into settings', () => {
    const callbacks: Array<() => void> = [];
    class FakeResizeObserver {
      constructor(callback: () => void) {
        callbacks.push(callback);
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    }
    vi.stubGlobal('ResizeObserver', FakeResizeObserver);

    render(
      wrap(
        <RemoteViewport
          entryId={ENTRY}
          form="mirror"
          naturalWidth={320}
          naturalHeight={240}
          standalone
        >
          {(display) => (
            <div data-testid="viewport-display" data-width={display.width} />
          )}
        </RemoteViewport>,
      ),
    );
    const scroll = screen.getByTestId('remote-viewport-mirror');
    const stage = screen.getByTestId('remote-stage-mirror');
    Object.defineProperty(scroll, 'clientWidth', { configurable: true, value: 400 });
    Object.defineProperty(scroll, 'clientHeight', { configurable: true, value: 180 });
    act(() => callbacks.forEach((callback) => callback()));
    expect(stage.style.width).toBe('240px');
    expect(stage.style.height).toBe('180px');

    expect(screen.queryByTestId('remote-size-mirror-width')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    fireEvent.change(screen.getByTestId('remote-size-mirror-width'), {
      target: { value: '500' },
    });
    expect(stage.style.width).toBe('500px');
    expect(stage.style.height).toBe('180px');
  });
});
