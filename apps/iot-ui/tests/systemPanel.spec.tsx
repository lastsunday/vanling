import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import SystemPanel, { SystemSectionContent } from '../src/components/workspace/SystemPanel';
import type { View } from '../src/manifest';
import { info, makeEntry, state } from './fixtures';

const entry = makeEntry({ addresses: ['http://192.168.1.20'], addedAt: 0 });

function renderSystem(views?: readonly View[]) {
  return render(
    <MantineProvider env="test">
      <SystemPanel
        entry={entry}
        info={info}
        state={state}
        send={vi.fn()}
        sameOrigin={false}
        onEdit={vi.fn()}
        onRemove={vi.fn()}
        views={views}
        manifestVersion={1}
      />
    </MantineProvider>,
  );
}

function panelText(container: HTMLElement): string {
  return container.textContent ?? '';
}

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => {
  cleanup();
});

describe('system panel', () => {
  it('groups connectivity, device info, security and API with no inline charts', () => {
    const { container } = renderSystem(['network', 'system']);
    for (const heading of [
      'Connection & network',
      'Device info',
      'Security & keys',
      'API',
    ]) {
      expect(screen.getByText(heading)).toBeTruthy();
    }
    expect(screen.getByText('Link')).toBeTruthy();
    expect(screen.getByText('Device parameters')).toBeTruthy();
    expect(screen.getByText('Device key')).toBeTruthy();
    expect(screen.getByText('Device certificate')).toBeTruthy();

    const text = panelText(container);
    const order = [
      'Connection & network',
      'Link',
      'Network traffic',
      'Device info',
      'Device parameters',
      'Security & keys',
      'Device key',
      'Device certificate',
      'API',
    ].map((label) => text.indexOf(label));
    expect(order.every((position) => position >= 0)).toBe(true);
    expect(order).toEqual([...order].sort((left, right) => left - right));

    expect(container.querySelectorAll('.chart-stats')).toHaveLength(0);
    expect(container.querySelectorAll('.info-grid .info-row').length).toBeGreaterThan(10);
    expect(container.querySelectorAll('.endpoint-list .endpoint-row')).toHaveLength(6);
    expect(container.querySelector('.chart-panel')).toBeNull();
    expect(container.textContent).toContain(entry.id);
    expect(
      screen.getByText('Manifest version').parentElement?.textContent,
    ).toContain('v1');
  });

  it('gates network, system and API blocks by available views', () => {
    const networkOnly = renderSystem(['network']);
    expect(networkOnly.getByText('Link')).toBeTruthy();
    expect(networkOnly.queryByText('Device parameters')).toBeNull();
    expect(networkOnly.queryByText('Device key')).toBeNull();
    expect(networkOnly.queryByText('Device certificate')).toBeNull();
    expect(networkOnly.queryByText('API')).toBeNull();
    networkOnly.unmount();

    const systemOnly = renderSystem(['system']);
    expect(systemOnly.queryByText('Link')).toBeNull();
    expect(systemOnly.getByText('Device parameters')).toBeTruthy();
    expect(systemOnly.getByText('Device key')).toBeTruthy();
    expect(systemOnly.getByText('Device certificate')).toBeTruthy();
    expect(systemOnly.getByText('API')).toBeTruthy();
  });

  it('shows traffic totals and WebSocket counters', () => {
    const { container } = renderSystem(['network', 'system']);
    expect(container.textContent).toContain('Network traffic');
    expect(container.textContent).toContain('Network downloaded');
    expect(container.textContent).toContain('3.00 KiB');
    expect(container.textContent).toContain('Network uploaded');
    expect(container.textContent).toContain('512.00 B');
    expect(container.textContent).toContain('WS sent messages');
    expect(container.textContent).toContain('21.00');
    expect(container.textContent).toContain('WS received messages');
    expect(container.textContent).toContain('34.00');
  });

  it('shows dashes for WebSocket counters missing from older firmware', () => {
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
    render(
      <MantineProvider env="test">
        <SystemPanel
          entry={entry}
          info={info}
          state={{ ...state, health: oldHealth }}
          send={vi.fn()}
          sameOrigin={false}
          onEdit={vi.fn()}
          onRemove={vi.fn()}
          views={['network', 'system']}
          manifestVersion={1}
        />
      </MantineProvider>,
    );
    const row = (label: string) => screen.getByText(label).parentElement?.textContent;
    expect(row('WebSocket connections')).toContain('—');
    expect(row('WS uploaded')).toContain('—');
    expect(row('WS downloaded')).toContain('—');
    expect(row('WS sent messages')).toContain('—');
    expect(row('WS received messages')).toContain('—');
    expect(row('Chip temperature')).toContain('—');
    expect(row('CPU load (estimated)')).toContain('—');
    expect(row('Reset reason')).toContain('—');
    expect(row('Crashed boots in a row')).toContain('—');
    expect(row('Second-core stack high-water')).toContain('—');
    expect(row('Chip revision')).toContain('—');
  });

  it('shows chip diagnostics and renders absent capabilities as dashes', () => {
    const { container } = renderSystem(['network', 'system']);
    const row = (label: string) => screen.getByText(label).parentElement?.textContent;
    expect(row('Chip temperature')).toContain('42.7 °C');
    expect(row('CPU load (estimated)')).toContain('37%');
    expect(row('Reset reason')).toContain('Power-on');
    expect(row('Crashed boots in a row')).toContain('0');
    expect(row('Second-core stack high-water')).toContain('4780 / 8192 B');
    expect(row('Chip revision')).toContain('0.2');
    expect(container.textContent).toContain('Chip temperature');
  });

  it('renders each section independently for a pinned card section', () => {
    const section = (id: 'system-network' | 'system' | 'system-api') =>
      render(
        <MantineProvider env="test">
          <SystemSectionContent
            section={id}
            entry={entry}
            info={info}
            state={state}
            send={vi.fn()}
            sameOrigin={false}
            onEdit={vi.fn()}
            onRemove={vi.fn()}
          />
        </MantineProvider>,
      );

    const network = section('system-network');
    expect(network.getByText('Link')).toBeTruthy();
    expect(network.queryByText('Device parameters')).toBeNull();
    expect(network.queryByText('API')).toBeNull();
    network.unmount();

    const system = section('system');
    expect(system.queryByText('Link')).toBeNull();
    expect(system.getByText('Device parameters')).toBeTruthy();
    expect(system.getByText('Device key')).toBeTruthy();
    expect(system.getByText('Device certificate')).toBeTruthy();
    expect(system.queryByText('API')).toBeNull();
    system.unmount();

    const api = section('system-api');
    expect(api.getByText('API')).toBeTruthy();
    expect(api.getByText('/api/v1/hello')).toBeTruthy();
    expect(api.queryByText('Device parameters')).toBeNull();
    expect(api.queryByText('Device key')).toBeNull();
    expect(api.queryByText('Device certificate')).toBeNull();
  });
});
