import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { AttitudeSection } from '../src/components/workspace/AttitudePanel';
import { state } from './fixtures';

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => {
  cleanup();
});

describe('device attitude section', () => {
  it('shows live attitude with collapsible advanced data and no history charts', () => {
    const { container } = render(
      <MantineProvider env="test">
        <AttitudeSection state={state} />
      </MantineProvider>,
    );

    const advanced = screen.getByRole('button', { name: 'Advanced data' });
    expect(advanced.getAttribute('aria-expanded')).toBe('false');
    expect(container.querySelector('.chart-stats')).toBeNull();
    expect(screen.queryByRole('radio')).toBeNull();
    expect(screen.getAllByText('Roll').length).toBeGreaterThan(0);
    expect(screen.getAllByText('Yaw (relative)').length).toBeGreaterThan(0);

    expect(container.querySelector('.attitude-more')).toBeTruthy();
    fireEvent.click(advanced);
    expect(advanced.getAttribute('aria-expanded')).toBe('true');
    expect(screen.getByText('Accel')).toBeTruthy();
    expect(container.querySelectorAll('.attitude-axis').length).toBeGreaterThan(0);
  });

  it('reports absent motion sensors', () => {
    render(
      <MantineProvider env="test">
        <AttitudeSection state={{ ...state, backed: 0 }} />
      </MantineProvider>,
    );
    expect(screen.getAllByText('No motion sensor on this board.').length).toBeGreaterThan(0);
  });
});
