import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, renderHook, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { RefreshControls } from '../src/components/RefreshControls';
import {
  refreshInterval,
  refreshSessions,
  reloadRefreshInterval,
  setRefreshInterval,
  useAutoRefresh,
} from '../src/refresh';

const host = vi.hoisted(() => ({
  sessions: new Map<
    string,
    {
      status: string;
      refresh: ReturnType<typeof vi.fn>;
      getSnapshot: () => { status: string };
    }
  >(),
}));

vi.mock('../src/hub', () => ({
  sessionForId: (id: string) => host.sessions.get(id),
}));

function install(id: string, status = 'open') {
  const session = {
    status,
    refresh: vi.fn(() => true),
    getSnapshot: () => ({ status }),
  };
  host.sessions.set(id, session);
  return session;
}

beforeEach(async () => {
  await import('../src/i18n');
  localStorage.clear();
  host.sessions.clear();
  reloadRefreshInterval();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.clearAllMocks();
});

describe('refresh interval and scheduling', () => {
  it('persists valid intervals and falls back to off for invalid values', () => {
    expect(refreshInterval()).toBe(0);
    setRefreshInterval(15_000);
    expect(refreshInterval()).toBe(15_000);
    expect(localStorage.getItem('vanling.refreshInterval')).toBe('15000');

    localStorage.setItem('vanling.refreshInterval', '1234');
    reloadRefreshInterval();
    expect(refreshInterval()).toBe(0);

    setRefreshInterval(5_000);
    setRefreshInterval(1234);
    expect(refreshInterval()).toBe(0);
    expect(localStorage.getItem('vanling.refreshInterval')).toBeNull();
  });

  it('refreshes only sessions that are open', () => {
    const open = install('a', 'open');
    const connecting = install('b', 'connecting');
    const disconnected = install('c', 'disconnected');
    refreshSessions(['a', 'b', 'c', 'missing']);
    expect(open.refresh).toHaveBeenCalledTimes(1);
    expect(connecting.refresh).not.toHaveBeenCalled();
    expect(disconnected.refresh).not.toHaveBeenCalled();
  });

  it('runs the auto-refresh timer for the given ids until unmounted', () => {
    vi.useFakeTimers();
    setRefreshInterval(5_000);
    const first = install('first');
    const second = install('second');
    const { unmount } = renderHook(() => useAutoRefresh(['first', 'second']));

    act(() => {
      vi.advanceTimersByTime(4_999);
    });
    expect(first.refresh).not.toHaveBeenCalled();
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(first.refresh).toHaveBeenCalledTimes(1);
    expect(second.refresh).toHaveBeenCalledTimes(1);

    unmount();
    act(() => {
      vi.advanceTimersByTime(10_000);
    });
    expect(first.refresh).toHaveBeenCalledTimes(1);
  });

  it('does not schedule when the interval is off or inactive', () => {
    vi.useFakeTimers();
    const first = install('first');
    setRefreshInterval(5_000);
    const inactive = renderHook(() => useAutoRefresh(['first'], false));
    const off = renderHook(() => useAutoRefresh(['first']));
    setRefreshInterval(0);
    off.rerender();
    act(() => {
      vi.advanceTimersByTime(20_000);
    });
    expect(first.refresh).not.toHaveBeenCalled();
    inactive.unmount();
    off.unmount();
  });
});

describe('refresh controls', () => {
  it('refreshes now and selects a shared auto-refresh interval', async () => {
    const session = install('device');
    render(
      <MantineProvider env="test">
        <RefreshControls ids={['device']} />
      </MantineProvider>,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Refresh now' }));
    expect(session.refresh).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByRole('button', { name: 'Auto refresh: Off' }));
    fireEvent.click(await screen.findByRole('menuitem', { name: '15s' }));
    expect(refreshInterval()).toBe(15_000);
    expect(localStorage.getItem('vanling.refreshInterval')).toBe('15000');
    expect(screen.getByRole('button', { name: 'Auto refresh: 15s' })).toBeTruthy();
  });

  it('disables the immediate refresh button without targets', () => {
    render(
      <MantineProvider env="test">
        <RefreshControls ids={[]} />
      </MantineProvider>,
    );
    expect(
      (screen.getByRole('button', { name: 'Refresh now' }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });
});
