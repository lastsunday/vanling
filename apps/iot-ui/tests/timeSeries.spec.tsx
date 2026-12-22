import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { TimeSeries } from '../src/components/TimeSeries';

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => {
  cleanup();
});

describe('time series', () => {
  it('shows stats for the selected window and updates when paused', () => {
    const now = 120_000;
    const { container } = render(
      <MantineProvider env="test">
        <TimeSeries
          now={now}
          showStats
          series={[
            {
              id: 'heap',
              label: 'Heap',
              color: 'red',
              points: [
                { t: 95_000, v: 10 },
                { t: 105_000, v: 20 },
                { t: 115_000, v: 30 },
              ],
            },
          ]}
        />
      </MantineProvider>,
    );
    expect(container.querySelector('.chart-stats')?.textContent).toContain('Min10.0');
    expect(container.querySelector('.chart-stats')?.textContent).toContain('Avg20.0');
    expect(container.querySelector('.chart-stats')?.textContent).toContain('Max30.0');
    expect(container.querySelector('.chart-legend')?.textContent).toBe('30.0');

    fireEvent.click(screen.getByRole('button', { name: 'Pause' }));
    expect(screen.getByRole('button', { name: 'Resume' })).toBeTruthy();
  });

  it('renders a collecting state when no points fall inside the window', () => {
    const { container } = render(
      <MantineProvider env="test">
        <TimeSeries
          now={120_000}
          showStats
          series={[{ id: 'rssi', label: 'RSSI', color: 'blue', points: [] }]}
        />
      </MantineProvider>,
    );
    expect(container.querySelector('.chart-empty')?.textContent).toContain('Collecting samples');
    expect(container.querySelector('.chart-stats')).toBeNull();
  });
});
