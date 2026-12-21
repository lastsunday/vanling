import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import type { DeviceProbe } from '../src/connection';

const probe = vi.hoisted(() => ({
  probeDevice: vi.fn(),
}));

vi.mock('../src/connection', () => ({
  probeDevice: probe.probeDevice,
}));

import { AddDeviceModal } from '../src/components/AddDeviceModal';
import { deviceStore } from '../src/devices';
import { makeEntry } from './fixtures';

const entry = makeEntry({
  addresses: ['http://192.168.1.20'],
  label: 'Desk',
  addedAt: 1,
});

function probeOf(overrides: Partial<DeviceProbe> = {}): DeviceProbe {
  return {
    mac: entry.mac,
    id: entry.id,
    info: {
      name: 'vanling',
      mac: entry.mac,
      setup: false,
      fw: 'test',
      chip: 'esp32c6',
      heap: 0,
      heapTotal: 0,
    },
    ...overrides,
  };
}

beforeEach(async () => {
  await import('../src/i18n');
  localStorage.clear();
  deviceStore.reload();
  probe.probeDevice.mockReset();
  probe.probeDevice.mockResolvedValue({ ok: true, probe: probeOf() });
  deviceStore.add(entry.addresses[0]!, entry.key, { mac: entry.mac }, entry.label);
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

  it('saves an edited device with an empty label cleared without probing an unchanged key', () => {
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
    expect(probe.probeDevice).not.toHaveBeenCalled();
    expect(onSaved).toHaveBeenCalledWith(
      expect.objectContaining({ id: entry.id, addresses: entry.addresses, key: entry.key }),
    );
    expect(onSaved.mock.calls[0]?.[0]?.label).toBeUndefined();
    expect(deviceStore.get(entry.id)?.label).toBeUndefined();
  });

  it('probes a new device before saving its verified MAC-derived id', async () => {
    localStorage.removeItem('vanling.devices');
    deviceStore.reload();
    const saved = vi.fn();
    render(
      <MantineProvider env="test">
        <AddDeviceModal opened onClose={() => {}} onSaved={saved} />
      </MantineProvider>,
    );

    fireEvent.change(screen.getByLabelText('Device address'), { target: { value: '192.168.1.30/' } });
    fireEvent.change(screen.getByLabelText('Label (optional)'), { target: { value: 'Lab' } });
    fireEvent.change(screen.getByLabelText('Device key'), { target: { value: 'wxyz2345' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add and connect' }));

    await waitFor(() => expect(saved).toHaveBeenCalled());
    expect(probe.probeDevice).toHaveBeenCalledWith('http://192.168.1.30', 'WXYZ2345');
    expect(saved.mock.calls[0]?.[0]).toMatchObject({
      id: entry.id,
      mac: entry.mac,
      addresses: ['http://192.168.1.30'],
      key: 'WXYZ2345',
      label: 'Lab',
    });
  });

  it('does not save a new device when probing is unreachable or refused', async () => {
    probe.probeDevice.mockResolvedValueOnce({ ok: false, reason: 'unreachable' });
    const saved = vi.fn();
    render(
      <MantineProvider env="test">
        <AddDeviceModal opened onClose={() => {}} onSaved={saved} />
      </MantineProvider>,
    );
    fireEvent.change(screen.getByLabelText('Device address'), { target: { value: '192.168.1.40' } });
    fireEvent.change(screen.getByLabelText('Device key'), { target: { value: 'ABCD2345' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add and connect' }));
    await waitFor(() =>
      expect(screen.getByText(/Could not verify the device/)).toBeTruthy(),
    );
    expect(saved).not.toHaveBeenCalled();
    expect(deviceStore.getSnapshot()).toHaveLength(1);

    probe.probeDevice.mockResolvedValueOnce({ ok: false, reason: 'refused' });
    fireEvent.click(screen.getByRole('button', { name: 'Add and connect' }));
    await waitFor(() => expect(screen.getByText(/refused this key/)).toBeTruthy());
    expect(saved).not.toHaveBeenCalled();
  });

  it('adds an endpoint to an existing device only after probing the same MAC', async () => {
    const saved = vi.fn();
    render(
      <MantineProvider env="test">
        <AddDeviceModal opened initial={entry} onClose={() => {}} onSaved={saved} />
      </MantineProvider>,
    );
    probe.probeDevice.mockResolvedValueOnce({ ok: false, reason: 'identity' });
    fireEvent.change(screen.getByLabelText('Add endpoint'), { target: { value: '192.168.1.21' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add endpoint' }));
    await waitFor(() =>
      expect(screen.getByText(/does not match the saved ID/)).toBeTruthy(),
    );
    expect(probe.probeDevice).toHaveBeenCalledWith('http://192.168.1.21', entry.key, entry.id);
    expect(screen.queryByText('192.168.1.21')).toBeNull();
    expect(saved).not.toHaveBeenCalled();
    expect(deviceStore.get(entry.id)?.addresses).toEqual(['http://192.168.1.20']);

    probe.probeDevice.mockResolvedValueOnce({ ok: true, probe: probeOf() });
    fireEvent.click(screen.getByRole('button', { name: 'Add endpoint' }));
    await waitFor(() => expect(screen.getByText('http://192.168.1.21')).toBeTruthy());
    expect(screen.queryByText(/does not match the saved ID/)).toBeNull();
  });

  it('saves endpoint changes and a changed key after probing the existing id', async () => {
    const saved = vi.fn();
    render(
      <MantineProvider env="test">
        <AddDeviceModal opened initial={entry} onClose={() => {}} onSaved={saved} />
      </MantineProvider>,
    );
    fireEvent.change(screen.getByLabelText('Add endpoint'), { target: { value: '192.168.1.21' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add endpoint' }));
    await waitFor(() => expect(screen.getByText('http://192.168.1.21')).toBeTruthy());

    fireEvent.change(screen.getByLabelText('Device key'), { target: { value: 'WXYZ2345' } });
    probe.probeDevice.mockClear();
    probe.probeDevice.mockResolvedValue({ ok: true, probe: probeOf() });
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }));
    await waitFor(() => expect(saved).toHaveBeenCalled());
    expect(probe.probeDevice).toHaveBeenCalledWith('http://192.168.1.21', 'WXYZ2345', entry.id);
    expect(saved.mock.calls[0]?.[0]).toMatchObject({
      id: entry.id,
      addresses: ['http://192.168.1.21', 'http://192.168.1.20'],
      key: 'WXYZ2345',
    });
  });
});
