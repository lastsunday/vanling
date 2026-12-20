import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { DeviceFacts } from '../src/components/DeviceFacts';
import { info, state } from './fixtures';

const entry = { address: 'http://192.168.1.20', key: 'ABCD2345', addedAt: 0 };

function fact(label: string): string | null | undefined {
  return screen.getByText(label).closest('.fact')?.querySelector('dd')?.textContent;
}

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => {
  cleanup();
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
