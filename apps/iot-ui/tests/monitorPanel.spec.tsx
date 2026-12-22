import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { MonitorPanel } from '../src/components/workspace/MonitorPanel';
import { DeviceHistory } from '../src/ring';
import { info, state } from './fixtures';

function makeHistory(): DeviceHistory {
  const history = new DeviceHistory();
  const now = Date.now();
  for (const [index, offset] of [-2_000, -1_000, 0].entries()) {
    history.push({
      t: now + offset,
      heapFree: 1_024,
      heapMin: 1_024,
      level: 120 + index,
      rssi: -55 - index,
      accel: [0, 0, 1_000],
      gyro: [0, 0, 0],
      tilt: [100, -200, 300],
      dropped: 0,
      served: 10 + index,
      actions: 3 + index,
      rxBytes: 1_000 + index * 1_000,
      txBytes: 500 + index * 500,
      wsSessions: 2,
      wsRxBytes: 2_048 + index * 512,
      wsTxBytes: 1_024 + index * 256,
      wsRxMessages: 10 + index * 2,
      wsTxMessages: 5 + index,
      temperatureC10: 420 + index,
      cpuLoad: 30 + index,
    });
  }
  return history;
}

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => {
  cleanup();
});

describe('monitor panel', () => {
  it('collects every history curve with statistics', () => {
    const { container } = render(
      <MantineProvider env="test">
        <MonitorPanel info={info} state={state} history={makeHistory()} />
      </MantineProvider>,
    );
    const titles = [...container.querySelectorAll('.monitor-chart .eyebrow')].map(
      (node) => node.textContent,
    );
    expect(titles).toEqual([
      'App heap',
      'Chip temperature',
      'CPU load (estimated)',
      'Signal',
      'Network traffic',
      'WS messages',
      'HTTP requests',
      'Intent count',
      'Audio level',
      'Attitude history',
    ]);
    expect(container.querySelectorAll('.chart-stats').length).toBeGreaterThanOrEqual(8);
    const heapCard = container.querySelectorAll('.monitor-chart')[0]!;
    expect(heapCard.textContent?.match(/App heap/g)).toHaveLength(1);
    expect(screen.getAllByText('Roll').length).toBeGreaterThan(0);
    expect(screen.getAllByText('Yaw (relative)').length).toBeGreaterThan(0);
  });

  it('gates curves by capabilities and old firmware', () => {
    const {
      wsSessions: _ws,
      wsRxBytes: _rx,
      wsTxBytes: _tx,
      wsRxMessages: _rxMessages,
      wsTxMessages: _txMessages,
      temperatureC10: _temperature,
      cpuLoad: _cpuLoad,
      resetReason: _resetReason,
      crashedBoots: _crashedBoots,
      stackUsed: _stackUsed,
      stackTotal: _stackTotal,
      chipRevisionMajor: _revisionMajor,
      chipRevisionMinor: _revisionMinor,
      ...oldHealth
    } = state.health;
    const { container } = render(
      <MantineProvider env="test">
        <MonitorPanel
          info={info}
          state={{ ...state, backed: 0, health: oldHealth }}
          history={makeHistory()}
        />
      </MantineProvider>,
    );
    const titles = [...container.querySelectorAll('.monitor-chart .eyebrow')].map(
      (node) => node.textContent,
    );
    expect(titles).toEqual(['App heap', 'HTTP requests', 'Intent count']);
  });

  it('shows the sampling state before points arrive', () => {
    render(
      <MantineProvider env="test">
        <MonitorPanel info={info} state={state} history={new DeviceHistory()} />
      </MantineProvider>,
    );
    expect(screen.getAllByText('Collecting samples…').length).toBeGreaterThan(0);
  });
});
