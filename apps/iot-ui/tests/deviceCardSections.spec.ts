import { createElement, useState } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import type { ActionSender } from '../src/action';
import { DeviceCardSections, sectionRunning } from '../src/components/DeviceCardSections';
import { resolveManifest } from '../src/manifest';
import type { MediaSnapshot } from '../src/mediaController';
import { availableSections, type SectionId } from '../src/sections';
import type { DeviceSession } from '../src/session';
import { info, makeEntry, manifest, state } from './fixtures';

const media = {} as MediaSnapshot;

describe('card section running indicators', () => {
  it('lights the lamp section dot when any lamp is active', () => {
    const lampOn = {
      ...state,
      roles: [1, 2],
      lights: [
        state.lights[0],
        { ...state.lights[1], mode: 2, brightness: 120 },
      ],
    };
    expect(sectionRunning('display-lamps', lampOn, media)).toBe(true);
    expect(sectionRunning('display-lamps', state, media)).toBe(false);
    expect(
      sectionRunning(
        'display-lamps',
        {
          ...lampOn,
          lights: [
            lampOn.lights[0],
            { ...lampOn.lights[1], mode: 2, brightness: 0 },
          ],
        },
        media,
      ),
    ).toBe(false);
  });

  it('lights the screen section dot for backlight or active glow', () => {
    const screen = {
      ...state,
      roles: [1, 0],
      page: { code: 0, name: 'home' },
      backlight: 0,
      glow: { ...state.glow, scope: 0, peak: 0 },
    };
    expect(sectionRunning('display-screen', screen, media)).toBe(false);
    expect(sectionRunning('display-screen', { ...screen, backlight: 40 }, media)).toBe(
      true,
    );
    expect(
      sectionRunning(
        'display-screen',
        { ...screen, glow: { ...screen.glow, scope: 1, peak: 128 } },
        media,
      ),
    ).toBe(false);
    expect(
      sectionRunning(
        'display-screen',
        {
          ...screen,
          page: { code: 23, name: 'lighting' },
          glow: { ...screen.glow, scope: 1, peak: 0 },
        },
        media,
      ),
    ).toBe(true);
    expect(
      sectionRunning(
        'display-screen',
        { ...screen, glow: { ...screen.glow, scope: 2, peak: 0 } },
        media,
      ),
    ).toBe(true);
  });
});

function CardSectionsHarness({
  deviceState = state,
  canServerControl = true,
  canServerConfig = true,
  online = true,
  serverPauseUntil = null,
  onRequestServerStop = vi.fn(),
  send = vi.fn(() => true) as ActionSender,
}: {
  deviceState?: typeof state;
  canServerControl?: boolean;
  canServerConfig?: boolean;
  online?: boolean;
  serverPauseUntil?: number | null;
  onRequestServerStop?: (mode: 'hold' | 'pause') => void;
  send?: ActionSender;
}) {
  const [activeId, setActiveId] = useState<SectionId | null>(null);
  const resolved = resolveManifest(manifest, deviceState);
  return createElement(DeviceCardSections, {
    entry: makeEntry({ addresses: ['http://192.168.1.20'] }),
    info,
    state: deviceState,
    session: {} as DeviceSession,
    media: {} as MediaSnapshot,
    updatedAt: 1,
    online,
    views: resolved.views,
    available: availableSections(resolved, deviceState),
    activeId,
    status: 'open',
    provisional: false,
    serverPauseUntil,
    prefs: { pinned: [], collapsed: [], hidden: false },
    onActivate: (id: SectionId) => setActiveId((current) => (current === id ? null : id)),
    onTogglePin: vi.fn(),
    onToggleCollapse: vi.fn(),
    onMovePinned: vi.fn(),
    onReorderPinned: vi.fn(),
    onSetHidden: vi.fn(),
    onEdit: vi.fn(),
    onRemove: vi.fn(),
    canServerControl,
    canServerConfig,
    onRequestServerStop,
    send,
  });
}

function renderSections(props: Parameters<typeof CardSectionsHarness>[0] = {}) {
  return render(
    createElement(
      MantineProvider,
      { env: 'test' },
      createElement(CardSectionsHarness, props),
    ),
  );
}

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe('card section server entry', () => {
  it('opens the server panel from the header icon row and marks it running', () => {
    const onRequestServerStop = vi.fn();
    renderSections({ onRequestServerStop });
    const icon = document.querySelector<HTMLButtonElement>('button[data-section="server"]');
    expect(icon).toBeTruthy();
    expect(icon?.getAttribute('aria-label')).toBe('Server');
    expect(icon?.querySelector('.card-section-running')).toBeTruthy();
    expect(document.querySelector('.server-panel')).toBeNull();

    fireEvent.click(icon!);
    expect(document.querySelector('.server-panel')).toBeTruthy();
    expect(screen.getByText('Built-in device web server')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Pause' }));
    expect(onRequestServerStop).toHaveBeenLastCalledWith('pause');
    fireEvent.click(screen.getByRole('button', { name: 'Stop server' }));
    expect(onRequestServerStop).toHaveBeenLastCalledWith('hold');
  });

  it('gates server panel controls on manifest web support and hides the icon without server state', () => {
    const view = renderSections({ canServerControl: false });
    fireEvent.click(document.querySelector('button[data-section="server"]')!);
    expect(screen.getByRole('button', { name: 'Pause' }).hasAttribute('disabled')).toBe(true);
    expect(screen.getByRole('button', { name: 'Stop server' }).hasAttribute('disabled')).toBe(true);
    expect(screen.getByText('This firmware or device does not support server controls.')).toBeTruthy();
    view.unmount();

    const configView = renderSections({ canServerConfig: false });
    fireEvent.click(document.querySelector('button[data-section="server"]')!);
    expect(
      (screen.getByRole('switch', { name: 'HTTP' }) as HTMLInputElement).disabled,
    ).toBe(true);
    expect(
      (screen.getByRole('button', { name: 'Pause' }) as HTMLButtonElement).disabled,
    ).toBe(false);
    expect(screen.getByText('This firmware or device does not support server controls.')).toBeTruthy();
    configView.unmount();

    renderSections({ deviceState: { ...state, server: undefined } });
    expect(document.querySelector('button[data-section="server"]')).toBeNull();
  });

  it('lights the server running dot only while serving', () => {
    expect(sectionRunning('server', state, media)).toBe(true);
    expect(
      sectionRunning(
        'server',
        { ...state, server: { ...state.server!, serving: false, resumeIn: 20 } },
        media,
      ),
    ).toBe(false);
  });

  it('shows and ticks the server pause countdown badge even while offline', () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-01-01T00:00:00.000Z'));
    const paused = {
      ...state,
      server: { ...state.server!, serving: false, resumeIn: 42 },
    };
    renderSections({
      deviceState: paused,
      online: false,
      serverPauseUntil: Date.now() + 42_000,
    });
    let icon = document.querySelector<HTMLButtonElement>('button[data-section="server"]')!;
    expect(icon.getAttribute('aria-label')).toBe('Server paused, resumes in 42s');
    expect(icon.classList.contains('is-countdown')).toBe(true);
    expect(icon.querySelector('.card-section-running')).toBeNull();
    expect(icon.querySelector('.card-section-countdown')?.textContent).toBe('42');

    act(() => {
      vi.advanceTimersByTime(1_000);
    });
    icon = document.querySelector<HTMLButtonElement>('button[data-section="server"]')!;
    expect(icon.getAttribute('aria-label')).toBe('Server paused, resumes in 41s');
    expect(icon.querySelector('.card-section-countdown')?.textContent).toBe('41');

    act(() => {
      vi.advanceTimersByTime(41_000);
    });
    icon = document.querySelector<HTMLButtonElement>('button[data-section="server"]')!;
    expect(icon.getAttribute('aria-label')).toBe('Server');
    expect(icon.classList.contains('is-countdown')).toBe(false);
    expect(icon.querySelector('.card-section-countdown')).toBeNull();
    cleanup();

    renderSections({
      deviceState: {
        ...state,
        server: { ...state.server!, serving: false, resumeIn: 0 },
      },
    });
    icon = document.querySelector<HTMLButtonElement>('button[data-section="server"]')!;
    expect(icon.querySelector('.card-section-countdown')).toBeNull();
  });

  it('orders the server icon left of the system icon in the header bar', () => {
    renderSections();
    const ids = Array.from(
      document.querySelectorAll<HTMLElement>('.card-section-bar button[data-section]'),
    ).map((button) => button.dataset.section);
    expect(ids.indexOf('server')).toBeGreaterThanOrEqual(0);
    expect(ids.indexOf('server')).toBeLessThan(ids.indexOf('system'));
  });
});

describe('card sensor sections', () => {
  it('shows state-aware icons and opens env and clock panels inline', () => {
    renderSections({
      deviceState: { ...state, env_availability: 1, clock_availability: 1 },
    });
    const environment = document.querySelector<HTMLButtonElement>(
      'button[data-section="environment"]',
    )!;
    const clock = document.querySelector<HTMLButtonElement>('button[data-section="clock"]')!;
    expect(environment).toBeTruthy();
    expect(clock).toBeTruthy();
    expect(environment.getAttribute('aria-label')).toBe('Environment · No hardware');
    expect(clock.getAttribute('aria-label')).toBe('Clock · No hardware');
    expect(environment.classList.contains('is-unavailable')).toBe(true);
    expect(clock.classList.contains('is-unavailable')).toBe(true);
    expect(screen.queryByText('Environmental sensors')).toBeNull();

    fireEvent.click(environment);
    expect(screen.getByText('Environmental sensors')).toBeTruthy();
    expect(screen.getByText('No hardware')).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Open Env page' })).toBeNull();

    fireEvent.click(clock);
    expect(screen.getByText('Real-time clock')).toBeTruthy();
    expect(screen.queryByText('Environmental sensors')).toBeNull();
  });

  it('marks present-but-invalid sensor sections with a warning state', () => {
    renderSections({
      deviceState: { ...state, env_availability: 2, clock_availability: 2 },
    });
    const environment = document.querySelector<HTMLButtonElement>(
      'button[data-section="environment"]',
    )!;
    const clock = document.querySelector<HTMLButtonElement>('button[data-section="clock"]')!;
    expect(environment.getAttribute('aria-label')).toBe('Environment · Invalid data');
    expect(clock.getAttribute('aria-label')).toBe('Clock · Invalid data');
    expect(environment.classList.contains('is-warn')).toBe(true);
    expect(environment.classList.contains('is-unavailable')).toBe(false);
    expect(clock.classList.contains('is-warn')).toBe(true);
  });

  it('hides sensor section icons on unsupported boards', () => {
    renderSections();
    expect(document.querySelector('button[data-section="environment"]')).toBeNull();
    expect(document.querySelector('button[data-section="clock"]')).toBeNull();
  });
});
