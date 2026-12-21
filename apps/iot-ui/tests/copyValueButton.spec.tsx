import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { CopyValueButton } from '../src/components/CopyValueButton';
import { deviceId } from './fixtures';

function renderButton(value: string) {
  return render(
    <MantineProvider env="test">
      <CopyValueButton value={value} />
    </MantineProvider>,
  );
}

const originalClipboard = Object.getOwnPropertyDescriptor(navigator, 'clipboard');

function setClipboard(value: unknown) {
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value });
}

function setExecCommand(value: unknown) {
  Object.defineProperty(document, 'execCommand', {
    configurable: true,
    writable: true,
    value,
  });
}

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  if (originalClipboard) {
    Object.defineProperty(navigator, 'clipboard', originalClipboard);
  } else {
    setClipboard(undefined);
  }
  setExecCommand(undefined);
});

describe('copy value button', () => {
  it('copies the full value and announces copied state until the timer resets', async () => {
    vi.useFakeTimers();
    const writeText = vi.fn().mockResolvedValue(undefined);
    setClipboard({ writeText });
    renderButton(deviceId);
    const button = screen.getByRole('button', { name: 'Copy full device ID' });

    await act(async () => {
      fireEvent.click(button);
    });

    expect(writeText).toHaveBeenCalledWith(deviceId);
    expect(button.getAttribute('aria-label')).toBe('Device ID copied');
    expect(screen.getByRole('status').textContent).toBe('Device ID copied');

    act(() => vi.advanceTimersByTime(1_600));
    expect(button.getAttribute('aria-label')).toBe('Copy full device ID');
    expect(screen.getByRole('status').textContent).toBe('');
  });

  it('shows failure feedback when every copy path fails', async () => {
    vi.useFakeTimers();
    setClipboard(undefined);
    setExecCommand(vi.fn().mockReturnValue(false));
    renderButton(deviceId);
    const button = screen.getByRole('button', { name: 'Copy full device ID' });

    await act(async () => {
      fireEvent.click(button);
    });

    expect(button.getAttribute('aria-label')).toBe('Copy failed');
    expect(screen.getByRole('status').textContent).toBe('Copy failed');
  });

  it('clears the reset timer on unmount', async () => {
    vi.useFakeTimers();
    setClipboard({ writeText: vi.fn().mockResolvedValue(undefined) });
    const { unmount } = renderButton(deviceId);

    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Copy full device ID' }));
    });
    expect(vi.getTimerCount()).toBe(1);

    unmount();
    expect(vi.getTimerCount()).toBe(0);
  });
});
