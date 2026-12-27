import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import {
  MAX_REMOTE_DISPLAY_SIZE,
  RemoteViewport,
  remoteViewportStorageKey,
} from '../src/components/RemoteViewport';
import '../src/i18n';

const ENTRY = 'device-viewport-test';

beforeEach(() => {
  localStorage.setItem('vanling.lang', 'en');
  localStorage.removeItem(remoteViewportStorageKey(ENTRY, 'mirror'));
  localStorage.removeItem(remoteViewportStorageKey(ENTRY, 'semantic'));
  localStorage.removeItem(remoteViewportStorageKey(ENTRY, 'scene'));
  localStorage.removeItem(remoteViewportStorageKey('device-viewport-other', 'mirror'));
});

afterEach(() => {
  cleanup();
});

function viewport(form: 'mirror' | 'semantic' | 'scene' = 'mirror', entryId = ENTRY) {
  return render(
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
    localStorage.setItem(remoteViewportStorageKey(ENTRY, 'semantic'), '{');
    const view = viewport();
    fireEvent.change(screen.getByTestId('remote-size-mirror-width'), {
      target: { value: '500' },
    });
    fireEvent.change(screen.getByTestId('remote-size-mirror-height'), {
      target: { value: '300' },
    });

    view.rerender(
      <RemoteViewport entryId={ENTRY} form="semantic" naturalWidth={320} naturalHeight={240}>
        {(display) => (
          <div data-testid="viewport-display" data-width={display.width} />
        )}
      </RemoteViewport>,
    );
    expect(screen.getByTestId('remote-stage-semantic').style.width).toBe('320px');
    expect(screen.getByTestId('viewport-display').dataset.width).toBe('320');

    view.rerender(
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
    );
    expect(screen.getByTestId('viewport-display').dataset.width).toBe('320');

    view.rerender(
      <RemoteViewport entryId={ENTRY} form="mirror" naturalWidth={320} naturalHeight={240}>
        {(display) => (
          <div data-testid="viewport-display" data-width={display.width} />
        )}
      </RemoteViewport>,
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
});
