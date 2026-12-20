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
  it('starts with advanced data and history collapsed, showing one metric at a time', () => {
    const { container } = render(
      <MantineProvider env="test">
        <AttitudeSection state={state} />
      </MantineProvider>,
    );

    const advanced = screen.getByRole('button', { name: 'Advanced data' });
    const history = screen.getByRole('button', { name: 'Attitude history' });
    expect(advanced.getAttribute('aria-expanded')).toBe('false');
    expect(history.getAttribute('aria-expanded')).toBe('false');

    fireEvent.click(advanced);
    expect(advanced.getAttribute('aria-expanded')).toBe('true');
    expect(screen.getByText('Accel')).toBeTruthy();

    fireEvent.click(history);
    expect(history.getAttribute('aria-expanded')).toBe('true');
    expect(container.querySelectorAll('input[type="radio"]').length).toBeGreaterThanOrEqual(3);
    expect(screen.getAllByText('Roll').length).toBeGreaterThan(0);
    expect(screen.getAllByText('Yaw (relative)').length).toBeGreaterThan(0);
  });
});
