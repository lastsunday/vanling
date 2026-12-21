import { afterEach, describe, expect, it, vi } from 'vitest';
import { copyText } from '../src/clipboard';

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

afterEach(() => {
  vi.restoreAllMocks();
  if (originalClipboard) {
    Object.defineProperty(navigator, 'clipboard', originalClipboard);
  } else {
    setClipboard(undefined);
  }
  setExecCommand(undefined);
});

describe('clipboard copy', () => {
  it('uses the async Clipboard API when available', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    setClipboard({ writeText });

    expect(await copyText('full-device-id')).toBe(true);
    expect(writeText).toHaveBeenCalledWith('full-device-id');
  });

  it('falls back to a hidden textarea when the async API rejects', async () => {
    const writeText = vi.fn().mockRejectedValue(new Error('denied'));
    setClipboard({ writeText });
    let copied: string | undefined;
    const execCommand = vi.fn(() => {
      copied = (document.activeElement as HTMLTextAreaElement | null)?.value;
      return true;
    });
    setExecCommand(execCommand);
    const button = document.createElement('button');
    document.body.appendChild(button);
    button.focus();

    try {
      expect(await copyText('fallback-id')).toBe(true);
      expect(writeText).toHaveBeenCalledWith('fallback-id');
      expect(execCommand).toHaveBeenCalledWith('copy');
      expect(copied).toBe('fallback-id');
      expect(document.querySelector('textarea')).toBeNull();
      expect(document.activeElement).toBe(button);
    } finally {
      button.remove();
    }
  });

  it('reports failure when no copy path succeeds', async () => {
    setClipboard(undefined);
    setExecCommand(undefined);
    expect(await copyText('unavailable')).toBe(false);

    setExecCommand(vi.fn().mockReturnValue(false));
    expect(await copyText('refused')).toBe(false);
    expect(document.querySelector('textarea')).toBeNull();
  });
});
