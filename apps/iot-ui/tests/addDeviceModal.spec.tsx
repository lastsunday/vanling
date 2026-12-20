import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { AddDeviceModal } from '../src/components/AddDeviceModal';
import { deviceStore, type DeviceEntry } from '../src/devices';

const entry: DeviceEntry = {
  address: 'http://192.168.1.20',
  key: 'ABCD2345',
  label: 'Desk',
  addedAt: 1,
};

beforeEach(async () => {
  await import('../src/i18n');
  localStorage.clear();
  deviceStore.reload();
  deviceStore.add(entry.address, entry.key, entry.label);
});

afterEach(() => {
  cleanup();
});

describe('add device modal', () => {
  it('hides the key by default and toggles it with the visibility button', async () => {
    render(
      <MantineProvider env="test">
        <AddDeviceModal opened initial={entry} onClose={() => {}} onSaved={() => {}} />
      </MantineProvider>,
    );

    const input = screen.getByLabelText('Device key') as HTMLInputElement;
    expect(input.type).toBe('password');
    expect(input.value).toBe('ABCD2345');

    fireEvent.mouseDown(screen.getByLabelText('Show or hide the device key'));
    await waitFor(() => expect(input.type).toBe('text'));
    expect(input.value).toBe('ABCD2345');
  });

  it('saves an edited device with an empty label cleared', () => {
    const onSaved = vi.fn();
    const onClose = vi.fn();
    render(
      <MantineProvider env="test">
        <AddDeviceModal opened initial={entry} onClose={onClose} onSaved={onSaved} />
      </MantineProvider>,
    );

    fireEvent.change(screen.getByLabelText('Label (optional)'), { target: { value: '' } });
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }));

    expect(onClose).toHaveBeenCalled();
    expect(onSaved).toHaveBeenCalledWith(
      expect.objectContaining({ address: entry.address, key: entry.key }),
    );
    expect(onSaved.mock.calls[0]?.[0]?.label).toBeUndefined();
    expect(deviceStore.get(entry.address)?.label).toBeUndefined();
  });
});
