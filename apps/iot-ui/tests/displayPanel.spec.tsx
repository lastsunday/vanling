import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { LampsSection } from '../src/components/workspace/DisplayPanel';
import type { DeviceState } from '../src/schemas';
import { state } from './fixtures';

function renderLamps(roles: DeviceState['roles']) {
  const send = vi.fn();
  const view = render(
    <MantineProvider env="test">
      <LampsSection state={{ ...state, roles }} send={send} />
    </MantineProvider>,
  );
  const grid = view.container.querySelector('.mantine-SimpleGrid-root');
  expect(grid).toBeTruthy();
  const rules = Array.from(
    document.querySelectorAll('style[data-mantine-styles="inline"]'),
    (style) => style.textContent ?? '',
  ).join('\n');
  return { grid, rules };
}

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => {
  cleanup();
});

describe('lamps section', () => {
  it('gives a single lamp the whole row instead of half a grid', () => {
    const { grid, rules } = renderLamps([2, 0]);
    expect(screen.getByText('Lamp 1')).toBeTruthy();
    expect(screen.queryByText('Lamp 2')).toBeNull();
    expect(rules).toContain('--sg-cols:1');
    expect(rules).not.toContain('--sg-cols:2');
    expect(grid?.className).toContain('mantine-SimpleGrid-root');
  });

  it('keeps two columns on wide screens when there are multiple lamps', () => {
    const { rules } = renderLamps([2, 2]);
    expect(screen.getByText('Lamp 1')).toBeTruthy();
    expect(screen.getByText('Lamp 2')).toBeTruthy();
    expect(rules).toContain('--sg-cols:2');
  });
});
