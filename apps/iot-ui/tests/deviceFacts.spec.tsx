import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { DeviceFacts } from '../src/components/DeviceFacts';
import { deviceId, info, makeEntry, state } from './fixtures';

const entry = makeEntry({ addresses: ['http://192.168.1.20', 'http://vanling.local'], addedAt: 0 });

function fact(label: string): string | null | undefined {
  return screen.getByText(label).closest('.fact')?.querySelector('dd')?.textContent;
}

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => {
  cleanup();
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: undefined });
});

describe('device facts', () => {
  it('reports WebSocket totals and message counts apart from IP traffic', () => {
    render(
      <MantineProvider env="test">
        <DeviceFacts entry={entry} info={info} state={state} manifestVersion={1} />
      </MantineProvider>,
    );
    expect(fact('WS uploaded')).toBe('1.00 KiB');
    expect(fact('WS downloaded')).toBe('2.00 KiB');
    expect(fact('WS sent messages')).toBe('21.00');
    expect(fact('WS received messages')).toBe('34.00');
    expect(fact('Network uploaded')).toBe('512.00 B');
    expect(fact('Network downloaded')).toBe('3.00 KiB');
    expect(fact('Device ID')).toBe(deviceId);
    expect(fact('MAC')).toBe(entry.mac);
    expect(fact('Endpoints')).toBe('http://192.168.1.20 · http://vanling.local');
  });

  it('copies the full device id from facts', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });
    render(
      <MantineProvider env="test">
        <DeviceFacts entry={entry} info={info} state={state} manifestVersion={1} />
      </MantineProvider>,
    );
    const button = screen
      .getByText('Device ID')
      .closest('.fact')
      ?.querySelector('.copy-value-button');
    expect(button?.getAttribute('aria-label')).toBe('Copy full device ID');

    await act(async () => {
      fireEvent.click(button!);
    });

    expect(writeText).toHaveBeenCalledWith(deviceId);
  });

  it('shows dashes for WebSocket counters missing from older firmware', () => {
    const {
      wsSessions: _ws,
      wsRxBytes: _rx,
      wsTxBytes: _tx,
      wsRxMessages: _rxMessages,
      wsTxMessages: _txMessages,
      ...oldHealth
    } = state.health;
    render(
      <MantineProvider env="test">
        <DeviceFacts
          entry={entry}
          info={info}
          state={{ ...state, health: oldHealth }}
          manifestVersion={1}
        />
      </MantineProvider>,
    );
    expect(fact('WebSocket connections')).toBe('—');
    expect(fact('WS uploaded')).toBe('—');
    expect(fact('WS downloaded')).toBe('—');
    expect(fact('WS sent messages')).toBe('—');
    expect(fact('WS received messages')).toBe('—');
  });
});
