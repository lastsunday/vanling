import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import {
  ClockPanel,
  EnvironmentPanel,
  pcfLdrPercent,
  pcfNtcCx10,
  pcfPercent,
} from '../src/components/SensorPanels';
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
    renderPanel(
      <EnvironmentPanel
        state={{ ...state, env_availability: 1 }}
        send={vi.fn(() => true)}
      />,
    );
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
        send={vi.fn(() => true)}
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
        send={vi.fn(() => true)}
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

  it('shows an online PCF8591 chip with four unconfigured channels and no raw values', () => {
    renderPanel(
      <EnvironmentPanel
        state={{
          ...state,
          env_availability: 2,
          env_sensors: [
            { kind: 3, address: 0x48, state: 1, raw_adc: [127, 10, 128, 255] },
          ],
        }}
        send={vi.fn(() => true)}
      />,
    );
    expect(screen.getByText('ADC')).toBeTruthy();
    expect(screen.getByText('PCF8591 · 0x48 · Online')).toBeTruthy();
    expect(screen.queryByText('Temperature')).toBeNull();
    expect(screen.getAllByText('0x48 AIN0')).toHaveLength(1);
    expect(screen.getAllByText('0x48 AIN3')).toHaveLength(1);
    expect(screen.getAllByText('—')).toHaveLength(4);
    const selects = screen.getAllByRole('combobox') as HTMLInputElement[];
    expect(selects).toHaveLength(5);
    expect(selects[0].value).toBe('Custom');
    expect(selects.slice(1).map((select) => select.value)).toEqual([
      'Unconfigured',
      'Unconfigured',
      'Unconfigured',
      'Unconfigured',
    ]);
    expect(screen.queryByText(/127/)).toBeNull();
  });

  it('keeps PCF channel controls and readings on fixed aligned columns', () => {
    renderPanel(
      <EnvironmentPanel
        state={{
          ...state,
          env_availability: 2,
          env_sensors: [
            { kind: 3, address: 0x48, state: 1, raw_adc: [127, 10, 128, 255] },
            { kind: 3, address: 0x4a, state: 1, raw_adc: [20, 40, 60, 80] },
          ],
        }}
        send={vi.fn(() => true)}
      />,
    );
    const cards = document.querySelectorAll<HTMLElement>('[data-pcf-card]');
    expect(cards).toHaveLength(2);
    for (const card of cards) {
      const header = card.querySelector<HTMLElement>('[data-pcf-header]');
      expect(header?.style.gridTemplateColumns).toBe('minmax(0, 1fr) 132px');
      const rows = [...card.querySelectorAll<HTMLElement>('[data-pcf-row]')];
      expect(rows).toHaveLength(4);
      for (const row of rows) {
        expect(row.style.gridTemplateColumns).toBe('72px 150px minmax(0, 1fr)');
      }
    }
  });

  it('applies presets, edits one channel and derives Custom without touching other channels', async () => {
    const send = vi.fn(() => true);
    const base = {
      ...state,
      env_availability: 2,
      env_sensors: [
        { kind: 3, address: 0x48, state: 1, raw_adc: [127, 10, 128, 255] },
      ],
    };
    const { rerender } = renderPanel(
      <EnvironmentPanel state={base} send={send} />,
    );
    fireEvent.click(
      screen.getByRole('combobox', { name: 'PCF8591 0x48 Preset' }),
    );
    fireEvent.click(await screen.findByRole('option', { name: 'YL-40' }));
    expect(send).toHaveBeenCalledWith({
      op: 'pcf-preset',
      address: 0x48,
      preset: 1,
    });

    const yl40 = {
      ...base,
      pcf_config: [[2, 3, 0, 4], ...base.pcf_config.slice(1)],
    };
    rerender(
      <MantineProvider env="test">
        <EnvironmentPanel state={yl40} send={send} />
      </MantineProvider>,
    );
    expect(
      (
        screen.getByRole('combobox', {
          name: 'PCF8591 0x48 Preset',
        }) as HTMLInputElement
      ).value,
    ).toBe('YL-40');

    send.mockClear();
    fireEvent.click(
      screen.getByRole('combobox', { name: 'PCF8591 0x48 Preset' }),
    );
    fireEvent.click(await screen.findByRole('option', { name: 'Custom' }));
    expect(send).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('combobox', { name: '0x48 AIN2 type' }));
    fireEvent.click(await screen.findByRole('option', { name: 'LDR' }));
    expect(send).toHaveBeenCalledWith({
      op: 'pcf-channel',
      address: 0x48,
      channel: 2,
      kind: 2,
    });

    const custom = {
      ...yl40,
      pcf_config: [[2, 3, 2, 4], ...yl40.pcf_config.slice(1)],
    };
    rerender(
      <MantineProvider env="test">
        <EnvironmentPanel state={custom} send={send} />
      </MantineProvider>,
    );
    expect(
      (
        screen.getByRole('combobox', {
          name: 'PCF8591 0x48 Preset',
        }) as HTMLInputElement
      ).value,
    ).toBe('Custom');
    expect(
      (
        screen.getByRole('combobox', {
          name: '0x48 AIN0 type',
        }) as HTMLInputElement
      ).value,
    ).toBe('LDR');
  });

  it('formats raw ADC, LDR, NTC and potentiometer readings from shared conversions', () => {
    renderPanel(
      <EnvironmentPanel
        state={{
          ...state,
          env_availability: 3,
          pcf_config: [[1, 2, 3, 4], ...state.pcf_config.slice(1)],
          env_sensors: [
            { kind: 3, address: 0x48, state: 1, raw_adc: [128, 200, 127, 200] },
          ],
        }}
        send={vi.fn(() => true)}
      />,
    );
    expect(screen.getByText('PCF8591 · 0x48 · Online')).toBeTruthy();
    expect(screen.getByText('128 · ≈1.7 V (estimated at 3.3 V)')).toBeTruthy();
    expect(screen.getByText('22%')).toBeTruthy();
    expect(screen.getByText('25.2°C')).toBeTruthy();
    expect(screen.getByText('78%')).toBeTruthy();
  });

  it('shows read failures instead of stale values while keeping PCF controls', () => {
    const config = [[1, 1, 1, 1], ...state.pcf_config.slice(1)];
    const { rerender } = renderPanel(
      <EnvironmentPanel
        state={{
          ...state,
          env_availability: 2,
          pcf_config: config,
          env_sensors: [
            { kind: 3, address: 0x48, state: 3, raw_adc: [127, 127, 127, 127] },
          ],
        }}
        send={vi.fn(() => true)}
      />,
    );
    expect(screen.getByText('PCF8591 · 0x48 · Read failed')).toBeTruthy();
    expect(screen.getAllByText('! Read failed')).toHaveLength(4);
    expect(screen.queryByText(/127/)).toBeNull();
    expect(screen.getAllByRole('combobox')).toHaveLength(5);

    rerender(
      <MantineProvider env="test">
        <EnvironmentPanel
          state={{
            ...state,
            env_availability: 2,
            pcf_config: config,
            env_sensors: [
              {
                kind: 3,
                address: 0x48,
                state: 2,
                raw_adc: [127, 127, 127, 127],
              },
            ],
          }}
          send={vi.fn(() => true)}
        />
      </MantineProvider>,
    );
    expect(screen.getByText('PCF8591 · 0x48 · Invalid data')).toBeTruthy();
    expect(screen.getAllByText('! Invalid data')).toHaveLength(4);
    expect(screen.getAllByRole('combobox')).toHaveLength(5);
  });

  it('flags NTC endpoint readings as out of range', () => {
    renderPanel(
      <EnvironmentPanel
        state={{
          ...state,
          env_availability: 3,
          pcf_config: [[3, 3, 3, 3], ...state.pcf_config.slice(1)],
          env_sensors: [
            { kind: 3, address: 0x48, state: 1, raw_adc: [0, 255, 127, 128] },
          ],
        }}
        send={vi.fn(() => true)}
      />,
    );
    expect(screen.getAllByText('Out of range')).toHaveLength(2);
    expect(screen.getByText('25.2°C')).toBeTruthy();
    expect(screen.getByText('24.8°C')).toBeTruthy();
  });

  it('shows one compact missing-PCF diagnostic and one card per online chip', () => {
    renderPanel(
      <EnvironmentPanel
        state={{
          ...state,
          env_availability: 3,
          env_sensors: [
            { kind: 3, address: 0x48, state: 1, raw_adc: [0, 0, 0, 0] },
            { kind: 3, address: 0x4a, state: 1, raw_adc: [0, 0, 0, 0] },
          ],
        }}
        send={vi.fn(() => true)}
      />,
    );
    expect(screen.getByText('PCF8591 · 0x48 · Online')).toBeTruthy();
    expect(screen.getByText('PCF8591 · 0x4A · Online')).toBeTruthy();
    expect(screen.getAllByRole('combobox')).toHaveLength(10);
    expect(screen.queryByText(/Missing PCF8591/)).toBeNull();

    fireEvent.click(screen.getByLabelText('Show missing slots'));
    expect(screen.queryByText(/0x49, 0x4B/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Missing PCF8591' }));
    expect(screen.getByText('0x49, 0x4B, 0x4C, 0x4D, 0x4E, 0x4F')).toBeTruthy();
    expect(screen.getAllByRole('combobox')).toHaveLength(10);
    expect(screen.queryByText('PCF8591 · 0x49 · Online')).toBeNull();

    fireEvent.click(screen.getByLabelText('Show missing slots'));
    fireEvent.click(screen.getByLabelText('Show missing slots'));
    expect(screen.queryByText('0x49, 0x4B, 0x4C, 0x4D, 0x4E, 0x4F')).toBeNull();
    expect(
      screen.getByRole('button', { name: 'Missing PCF8591' }),
    ).toBeTruthy();
  });

  it('reports offline PCF action failures without changing the displayed configuration', async () => {
    const send = vi.fn(() => false);
    renderPanel(
      <EnvironmentPanel
        state={{
          ...state,
          env_availability: 2,
          env_sensors: [
            { kind: 3, address: 0x48, state: 1, raw_adc: [10, 20, 30, 40] },
          ],
        }}
        send={send}
      />,
    );
    fireEvent.click(screen.getByRole('combobox', { name: '0x48 AIN0 type' }));
    fireEvent.click(await screen.findByRole('option', { name: 'Raw ADC' }));
    expect(send).toHaveBeenCalledWith({
      op: 'pcf-channel',
      address: 0x48,
      channel: 0,
      kind: 1,
    });
    expect(screen.getByRole('status').textContent).toBe('offline');
    expect(
      (
        screen.getByRole('combobox', {
          name: '0x48 AIN0 type',
        }) as HTMLInputElement
      ).value,
    ).toBe('Unconfigured');
    expect(screen.getAllByText('—')).toHaveLength(4);
  });

  it('keeps missing slots off by default and lists missing sensors plus one PCF diagnostic', () => {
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
    renderPanel(<EnvironmentPanel state={current} send={vi.fn(() => true)} />);
    expect(screen.queryByText('Show missing slots')).toBeTruthy();
    expect(screen.queryByText('BMP180 0x76')).toBeNull();
    expect(screen.queryByText('DHT12 0x5C')).toBeNull();
    expect(screen.queryByText('ADC')).toBeNull();
    expect(screen.queryByText('NO HARDWARE')).toBeNull();
    expect(screen.queryByText(/DS3231/)).toBeNull();

    fireEvent.click(screen.getByLabelText('Show missing slots'));
    expect(screen.getAllByText('NO HARDWARE')).toHaveLength(4);
    expect(screen.getAllByText('BMP180 0x76')).toHaveLength(2);
    expect(screen.getAllByText('DHT12 0x5C')).toHaveLength(2);
    fireEvent.click(screen.getByRole('button', { name: 'Missing PCF8591' }));
    expect(
      screen.getByText('0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x4E, 0x4F'),
    ).toBeTruthy();
    expect(screen.queryAllByRole('combobox')).toHaveLength(0);
    expect(screen.getByText('17.4 °C')).toBeTruthy();
    expect(screen.queryByText(/DS3231/)).toBeNull();
  });

  it('matches the Rust conversion vectors for percentages and NTC temperatures', () => {
    const vectors: Array<[number, number]> = [
      [0, 0],
      [1, 0],
      [127, 50],
      [128, 50],
      [254, 100],
      [255, 100],
    ];
    for (const [raw, percent] of vectors) {
      expect(pcfPercent(raw)).toBe(percent);
    }
    for (const [raw, brightness] of [
      [0, 100],
      [1, 100],
      [127, 50],
      [128, 50],
      [200, 22],
      [254, 0],
      [255, 0],
    ] as Array<[number, number]>) {
      expect(pcfLdrPercent(raw)).toBe(brightness);
    }
    expect(pcfNtcCx10(0)).toBeNull();
    expect(pcfNtcCx10(255)).toBeNull();
    expect(pcfNtcCx10(1)).toBe(2391);
    expect(pcfNtcCx10(127)).toBe(252);
    expect(pcfNtcCx10(128)).toBe(248);
    expect(pcfNtcCx10(200)).toBe(-15);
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
    expect(
      (screen.getByRole('button', { name: 'Set time' }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
    expect(screen.getByText(/No usable real-time clock hardware/)).toBeTruthy();
  });

  it('selects presets and saves normalized custom SNTP servers', () => {
    const send = vi.fn(() => true);
    const { rerender } = renderPanel(<ClockPanel state={state} send={send} />);
    const select = screen.getByLabelText('SNTP server') as HTMLSelectElement;
    expect(select.value).toBe('pool.ntp.org');
    fireEvent.change(select, { target: { value: 'time.google.com' } });
    expect(send).toHaveBeenCalledWith({
      op: 'sntp',
      server: 'time.google.com',
    });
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
        <ClockPanel
          state={{ ...state, sntp_server: '192.0.2.10' }}
          send={send}
        />
      </MantineProvider>,
    );
    expect(
      (screen.getByLabelText('Custom server') as HTMLInputElement).value,
    ).toBe('192.0.2.10');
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
    const spy = vi
      .spyOn(Date, 'now')
      .mockReturnValue(Date.parse('2026-12-30T16:00:37Z'));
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
      const input = screen.getByLabelText(
        'Real-time clock',
      ) as HTMLInputElement;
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
          state={{
            ...valid,
            clock_year: 2027,
            clock_hour: 1,
            clock_minute: 2,
            clock_second: 3,
          }}
          send={send}
        />
      </MantineProvider>,
    );
    expect(input.value).toBe('2026-01-02T03:04:05');
  });

  it('rejects an impossible calendar date before sending', () => {
    const send = vi.fn(() => true);
    renderPanel(
      <ClockPanel state={{ ...state, clock_availability: 2 }} send={send} />,
    );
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
    expect(
      (screen.getByRole('button', { name: 'Set time' }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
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
    expect(
      (screen.getByRole('button', { name: 'Set time' }) as HTMLButtonElement)
        .disabled,
    ).toBe(false);
  });
});
