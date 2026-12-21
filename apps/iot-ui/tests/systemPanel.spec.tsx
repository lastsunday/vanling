import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import SystemPanel, { SystemSectionContent } from '../src/components/workspace/SystemPanel';
import type { View } from '../src/manifest';
import { shortDeviceId } from '../src/identity';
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
  it('shows network, device parameters, device key, certificate and API in order with no scan alert', () => {
    const { container } = renderSystem(['network', 'system']);
    expect(screen.getByText('Link')).toBeTruthy();
    expect(screen.getByText('Device parameters')).toBeTruthy();
    expect(screen.getByText('Device key')).toBeTruthy();
    expect(screen.getByText('Device certificate')).toBeTruthy();
    expect(screen.getByText('API')).toBeTruthy();

    const text = panelText(container);
    const order = [
      'Link',
      'Device parameters',
      'Device key',
      'Device certificate',
      'API',
    ].map((label) => text.indexOf(label));
    expect(order.every((position) => position >= 0)).toBe(true);
    expect(order).toEqual([...order].sort((left, right) => left - right));

    expect(
      screen.queryByText(
        'Scanning is offered on the setup access point; the panel switches the host.',
      ),
    ).toBeNull();
    expect(screen.queryByText('The access point password is on the device panel.')).toBeNull();
    expect(container.textContent).toContain(shortDeviceId(entry.id));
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
