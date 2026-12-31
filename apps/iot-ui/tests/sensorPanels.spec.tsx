import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { ClockPanel, EnvironmentPanel } from '../src/components/SensorPanels';
import { state } from './fixtures';

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

function renderPanel(node: React.ReactNode) {
  return render(<MantineProvider env="test">{node}</MantineProvider>);
}

describe('sensor panels', () => {
  it('reports absent hardware without an Env page button', () => {
    renderPanel(<EnvironmentPanel state={{ ...state, env_availability: 1 }} />);
    expect(screen.getByText('No hardware')).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Open Env page' })).toBeNull();
  });

  it('distinguishes invalid environment data from missing hardware', () => {
    renderPanel(
      <EnvironmentPanel
        state={{
          ...state,
          env_availability: 2,
          env_sensors: [{ kind: 1, address: 0x5c, state: 2 }],
        }}
      />,
    );
    expect(screen.getAllByText('Invalid data')).toHaveLength(2);
    expect(screen.queryByRole('button', { name: 'Open Env page' })).toBeNull();
  });

  it('shows concrete readings separately per source and quantity', () => {
    renderPanel(
      <EnvironmentPanel
        state={{
          ...state,
          env_availability: 3,
          env_sensors: [
            {
              kind: 0,
              address: 0x77,
              state: 1,
              temperature_c10: 174,
              pressure_pa: 100_672,
            },
            {
              kind: 1,
              address: 0x5c,
              state: 1,
              temperature_c10: 172,
              humidity_rh_x10: 442,
            },
          ],
        }}
      />,
    );
    expect(screen.getByText('Temperature')).toBeTruthy();
    expect(screen.getByText('Humidity')).toBeTruthy();
    expect(screen.getByText('Pressure')).toBeTruthy();
    expect(screen.getByText('17.4 °C')).toBeTruthy();
    expect(screen.getByText('1006.7 hPa')).toBeTruthy();
    expect(screen.getByText('17.2 °C')).toBeTruthy();
    expect(screen.getByText('44.2 %')).toBeTruthy();
    expect(screen.getAllByText('BMP180 0x77')).toHaveLength(2);
    expect(screen.getAllByText('DHT12 0x5C')).toHaveLength(2);
    expect(screen.queryByText('ADC')).toBeNull();
  });

  it('shows an online PCF8591 as unconfigured rather than valid environment data', () => {
    renderPanel(
      <EnvironmentPanel
        state={{
          ...state,
          env_availability: 2,
          env_sensors: [{ kind: 3, address: 0x48, state: 1 }],
        }}
      />,
    );
    expect(screen.getByText('ADC')).toBeTruthy();
    expect(screen.getByText('PCF8591 0x48')).toBeTruthy();
    expect(screen.getByText('Chip online / channels unconfigured')).toBeTruthy();
    expect(screen.queryByText('Temperature')).toBeNull();
  });

  it('keeps missing slots off by default and lists every physical slot on demand', () => {
    const current = {
      ...state,
      env_availability: 3,
      env_sensors: [
        {
          kind: 0,
          address: 0x77,
          state: 1,
          temperature_c10: 174,
          pressure_pa: 100_672,
        },
        { kind: 2, address: 0x68, state: 1 },
      ],
    };
    renderPanel(<EnvironmentPanel state={current} />);
    expect(screen.queryByText('Show missing slots')).toBeTruthy();
    expect(screen.queryByText('BMP180 0x76')).toBeNull();
    expect(screen.queryByText('DHT12 0x5C')).toBeNull();
    expect(screen.queryByText('ADC')).toBeNull();
    expect(screen.queryByText('NO HARDWARE')).toBeNull();
    expect(screen.queryByText(/DS3231/)).toBeNull();

    fireEvent.click(screen.getByLabelText('Show missing slots'));
    expect(screen.getAllByText('NO HARDWARE')).toHaveLength(12);
    expect(screen.getAllByText('BMP180 0x76')).toHaveLength(2);
    expect(screen.getAllByText('DHT12 0x5C')).toHaveLength(2);
    expect(screen.getByText('PCF8591 0x4F')).toBeTruthy();
    expect(screen.getByText('17.4 °C')).toBeTruthy();
    expect(screen.queryByText(/DS3231/)).toBeNull();
  });

  it('shows timezone controls and confirms clock write state even without RTC', () => {
    const send = vi.fn(() => true);
    const current = {
      ...state,
      clock_availability: 1,
      clock_write: 2,
      timezone_minutes: 480,
    };
    renderPanel(<ClockPanel state={current} send={send} />);
    expect(screen.getByText(/— · UTC\+08:00 · No hardware/)).toBeTruthy();
    expect(screen.getByText('Clock write confirmed')).toBeTruthy();
    const select = screen.getByLabelText('Timezone') as HTMLSelectElement;
    expect(select.value).toBe('480');
    expect(select.options[0].text).toBe('UTC-12:00');
    expect(select.options[select.options.length - 1].text).toBe('UTC+14:00');
    fireEvent.change(select, { target: { value: '-300' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save timezone' }));
    expect(send).toHaveBeenCalledWith({ op: 'timezone', minutes: -300 });
    expect(screen.getByText('Timezone request sent.')).toBeTruthy();
    expect((screen.getByRole('button', { name: 'Set time' }) as HTMLButtonElement).disabled).toBe(
      true,
    );
    expect(screen.getByText(/No usable real-time clock hardware/)).toBeTruthy();
  });

  it('selects presets and saves normalized custom SNTP servers', () => {
    const send = vi.fn(() => true);
    const { rerender } = renderPanel(<ClockPanel state={state} send={send} />);
    const select = screen.getByLabelText('SNTP server') as HTMLSelectElement;
    expect(select.value).toBe('pool.ntp.org');
    fireEvent.change(select, { target: { value: 'time.google.com' } });
    expect(send).toHaveBeenCalledWith({ op: 'sntp', server: 'time.google.com' });
    expect(screen.getByText('SNTP server request sent.')).toBeTruthy();

    fireEvent.change(select, { target: { value: '__custom' } });
    const input = screen.getByLabelText('Custom server') as HTMLInputElement;
    fireEvent.change(input, { target: { value: ' Bad..Host ' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save server' }));
    expect(screen.getByText('Invalid server address')).toBeTruthy();
    expect(send).toHaveBeenCalledTimes(1);

    fireEvent.change(input, { target: { value: ' 192.0.2.10 ' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save server' }));
    expect(send).toHaveBeenLastCalledWith({ op: 'sntp', server: '192.0.2.10' });

    rerender(
      <MantineProvider env="test">
        <ClockPanel state={{ ...state, sntp_server: '192.0.2.10' }} send={send} />
      </MantineProvider>,
    );
    expect((screen.getByLabelText('Custom server') as HTMLInputElement).value).toBe(
      '192.0.2.10',
    );
  });

  it('requests a manual SNTP sync and reflects its live result', () => {
    const send = vi.fn(() => true);
    const { rerender } = renderPanel(
      <ClockPanel state={{ ...state, sntp_sync: 0 }} send={send} />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Sync now' }));
    expect(send).toHaveBeenCalledWith({ op: 'sntp-sync' });
    expect(screen.getByText('Sync request sent.')).toBeTruthy();

    const statuses: Array<[number, string]> = [
      [1, 'Syncing…'],
      [2, 'Time synchronized'],
      [3, 'Time sync failed'],
    ];
    for (const [code, label] of statuses) {
      rerender(
        <MantineProvider env="test">
          <ClockPanel state={{ ...state, sntp_sync: code }} send={send} />
        </MantineProvider>,
      );
      expect(screen.getByText(label)).toBeTruthy();
    }
  });

  it('reports offline SNTP actions without claiming they were sent', () => {
    const send = vi.fn(() => false);
    renderPanel(<ClockPanel state={state} send={send} />);
    fireEvent.click(screen.getByRole('button', { name: 'Sync now' }));
    expect(send).toHaveBeenCalledWith({ op: 'sntp-sync' });
    expect(screen.getAllByText('offline').length).toBeGreaterThan(0);
    expect(screen.queryByText('Sync request sent.')).toBeNull();
  });

  it('converts the browser instant with the device timezone when setting now', () => {
    const send = vi.fn(() => true);
    const spy = vi.spyOn(Date, 'now').mockReturnValue(Date.parse('2026-12-30T16:00:37Z'));
    try {
      renderPanel(
        <ClockPanel
          state={{
            ...state,
            clock_availability: 2,
            clock_year: 2026,
            clock_month: 12,
            clock_date: 30,
            clock_hour: 12,
            clock_minute: 0,
            clock_second: 0,
            timezone_minutes: 480,
          }}
          send={send}
        />,
      );
      fireEvent.click(screen.getByRole('button', { name: 'Use current time' }));
      const input = screen.getByLabelText('Real-time clock') as HTMLInputElement;
      expect(input.value).toBe('2026-12-31T00:00:37');
    } finally {
      spy.mockRestore();
    }
  });

  it('shows a valid full calendar clock and sends the complete time', () => {
    const send = vi.fn(() => true);
    const current = {
      ...state,
      clock_availability: 3,
      clock_year: 2026,
      clock_month: 12,
      clock_date: 30,
      clock_hour: 23,
      clock_minute: 59,
      clock_second: 58,
    };
    renderPanel(<ClockPanel state={current} send={send} />);
    expect(screen.getByText(/2026-12-30 23:59:58/)).toBeTruthy();
    const input = screen.getByLabelText('Real-time clock') as HTMLInputElement;
    expect(input.value).toBe('2026-12-30T23:59:58');
    fireEvent.click(screen.getByRole('button', { name: 'Set time' }));
    expect(send).toHaveBeenCalledWith({
      op: 'clock',
      year: 2026,
      month: 12,
      date: 30,
      hour: 23,
      minute: 59,
      second: 58,
    });
    expect(screen.getByText(/Request sent/)).toBeTruthy();
  });

  it('syncs the live clock until the user starts editing', () => {
    const send = vi.fn(() => true);
    const valid = {
      ...state,
      clock_availability: 3,
      clock_year: 2026,
      clock_month: 12,
      clock_date: 30,
      clock_hour: 23,
      clock_minute: 59,
      clock_second: 58,
    };
    const { rerender } = renderPanel(
      <ClockPanel state={{ ...state, clock_availability: 2 }} send={send} />,
    );
    const input = screen.getByLabelText('Real-time clock') as HTMLInputElement;
    expect(input.value).toBe('');

    rerender(
      <MantineProvider env="test">
        <ClockPanel state={valid} send={send} />
      </MantineProvider>,
    );
    expect(input.value).toBe('2026-12-30T23:59:58');

    fireEvent.change(input, { target: { value: '2026-01-02T03:04:05' } });
    rerender(
      <MantineProvider env="test">
        <ClockPanel
          state={{ ...valid, clock_year: 2027, clock_hour: 1, clock_minute: 2, clock_second: 3 }}
          send={send}
        />
      </MantineProvider>,
    );
    expect(input.value).toBe('2026-01-02T03:04:05');
  });

  it('rejects an impossible calendar date before sending', () => {
    const send = vi.fn(() => true);
    renderPanel(<ClockPanel state={{ ...state, clock_availability: 2 }} send={send} />);
    const input = screen.getByLabelText('Real-time clock') as HTMLInputElement;
    fireEvent.change(input, { target: { value: '2026-02-30T12:00:00' } });
    fireEvent.click(screen.getByRole('button', { name: 'Set time' }));
    expect(send).not.toHaveBeenCalled();
    expect(screen.getByText('Invalid date or time')).toBeTruthy();
  });

  it('disables clock writes without RTC hardware but allows repairing an invalid clock', () => {
    const { rerender } = renderPanel(
      <ClockPanel
        state={{ ...state, clock_availability: 1 }}
        send={vi.fn(() => true)}
      />,
    );
    expect(screen.getByText(/No hardware/)).toBeTruthy();
    expect((screen.getByRole('button', { name: 'Set time' }) as HTMLButtonElement).disabled).toBe(
      true,
    );
    expect(screen.getByText(/No usable real-time clock hardware/)).toBeTruthy();

    rerender(
      <MantineProvider env="test">
        <ClockPanel
          state={{ ...state, clock_availability: 2 }}
          send={vi.fn(() => true)}
        />
      </MantineProvider>,
    );
    expect(screen.getByText(/Invalid data/)).toBeTruthy();
    expect((screen.getByRole('button', { name: 'Set time' }) as HTMLButtonElement).disabled).toBe(
      false,
    );
  });
});
