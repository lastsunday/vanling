import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { LogSettings } from '../src/components/workspace/LogSettings';
import { state } from './fixtures';

function renderSettings(online = true) {
  const send = vi.fn();
  const view = render(
    <MantineProvider env="test">
      <LogSettings state={state} send={send} online={online} />
    </MantineProvider>,
  );
  return { send, view };
}

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => {
  cleanup();
});

describe('LogSettings', () => {
  it('sends the log settings converted back to bytes', () => {
    const { send } = renderSettings();
    expect((screen.getByLabelText('Flush interval (s)') as HTMLInputElement).value).toBe('30');
    expect((screen.getByLabelText('Segment size (KiB)') as HTMLInputElement).value).toBe('512');
    expect((screen.getByLabelText('Total log cap (KiB)') as HTMLInputElement).value).toBe('2048');
    expect((screen.getByLabelText('Retention (days)') as HTMLInputElement).value).toBe('30');

    fireEvent.change(screen.getByLabelText('Flush interval (s)'), { target: { value: '45' } });
    fireEvent.change(screen.getByLabelText('Segment size (KiB)'), { target: { value: '256' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save log settings' }));

    expect(send).toHaveBeenCalledWith({
      op: 'log-config',
      enabled: true,
      flush_secs: 45,
      segment_bytes: 256 * 1024,
      total_bytes: 2048 * 1024,
      retention_days: 30,
    });
  });

  it('turns file logging off without changing the other settings', () => {
    const { send } = renderSettings();
    const toggle = screen.getByRole('switch');
    expect((toggle as HTMLInputElement).checked).toBe(true);
    fireEvent.click(toggle);
    fireEvent.click(screen.getByRole('button', { name: 'Save log settings' }));

    expect(send).toHaveBeenCalledWith({
      op: 'log-config',
      enabled: false,
      flush_secs: 30,
      segment_bytes: 512 * 1024,
      total_bytes: 2048 * 1024,
      retention_days: 30,
    });
  });

  it('refuses out-of-range values and a total cap below one segment', () => {
    const { send } = renderSettings();
    const save = screen.getByRole('button', { name: 'Save log settings' }) as HTMLButtonElement;
    expect(save.disabled).toBe(false);

    fireEvent.change(screen.getByLabelText('Total log cap (KiB)'), { target: { value: '128' } });
    expect(save.disabled).toBe(true);
    expect(screen.getByText(/Ranges: interval 5–600 s/)).toBeTruthy();

    fireEvent.change(screen.getByLabelText('Total log cap (KiB)'), { target: { value: '5120' } });
    fireEvent.change(screen.getByLabelText('Flush interval (s)'), { target: { value: '1' } });
    expect(save.disabled).toBe(true);

    fireEvent.click(save);
    expect(send).not.toHaveBeenCalled();
  });

  it('disables saving while offline', () => {
    const { send } = renderSettings(false);
    const save = screen.getByRole('button', { name: 'Save log settings' }) as HTMLButtonElement;
    expect(save.disabled).toBe(true);
    expect(screen.getByText('The device is offline; log settings cannot be saved.')).toBeTruthy();
    fireEvent.click(save);
    expect(send).not.toHaveBeenCalled();
  });
});
