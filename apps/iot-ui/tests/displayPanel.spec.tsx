import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import DisplayPanel, {
  DisplayPolicySection,
  GlowSection,
  LampsSection,
} from '../src/components/workspace/DisplayPanel';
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

  it('keeps lamp brightness when switching modes', () => {
    const send = vi.fn();
    render(
      <MantineProvider env="test">
        <LampsSection
          state={{
            ...state,
            roles: [2, 0],
            lights: [
              { ...state.lights[0], mode: 0, brightness: 77, hue: 120, saturation: 200 },
              state.lights[1],
            ],
          }}
          send={send}
        />
      </MantineProvider>,
    );
    fireEvent.click(screen.getByText('solid'));
    expect(send).toHaveBeenLastCalledWith({
      op: 'lamp',
      instance: 0,
      mode: 'solid',
      brightness: 77,
      hue: 120,
      saturation: 200,
      period: 3000,
      effect: 0,
    });
    fireEvent.click(screen.getByText('breathing'));
    expect(send).toHaveBeenLastCalledWith({
      op: 'lamp',
      instance: 0,
      mode: 'breath',
      brightness: 77,
      hue: 120,
      saturation: 200,
      period: 3000,
      effect: 1,
    });
  });

  it('changes lamp brightness only from the brightness slider', () => {
    const send = vi.fn();
    render(
      <MantineProvider env="test">
        <LampsSection
          state={{
            ...state,
            roles: [2, 0],
            lights: [
              { ...state.lights[0], mode: 2, brightness: 0, hue: 120, saturation: 200 },
              state.lights[1],
            ],
          }}
          send={send}
        />
      </MantineProvider>,
    );
    const brightness = screen.getByRole('slider', { name: 'Brightness' });
    expect(brightness.getAttribute('aria-valuenow')).toBe('0');
    fireEvent.keyDown(brightness, { key: 'ArrowRight' });
    expect(send).toHaveBeenLastCalledWith({
      op: 'lamp',
      instance: 0,
      mode: 'solid',
      brightness: 1,
      hue: 120,
      saturation: 200,
      period: 3000,
      effect: 0,
    });
  });

  it('lights a switched-off lamp from the brightness slider', () => {
    const send = vi.fn();
    render(
      <MantineProvider env="test">
        <LampsSection
          state={{
            ...state,
            roles: [2, 0],
            lights: [
              { ...state.lights[0], mode: 0, brightness: 0, hue: 120, saturation: 200 },
              state.lights[1],
            ],
          }}
          send={send}
        />
      </MantineProvider>,
    );
    const brightness = screen.getByRole('slider', { name: 'Brightness' });
    fireEvent.keyDown(brightness, { key: 'ArrowRight' });
    expect(send).toHaveBeenLastCalledWith({
      op: 'lamp',
      instance: 0,
      mode: 'solid',
      brightness: 1,
      hue: 120,
      saturation: 200,
      period: 3000,
      effect: 0,
    });
  });

  it('keeps breathing mode when its brightness changes', () => {
    const send = vi.fn();
    render(
      <MantineProvider env="test">
        <LampsSection
          state={{
            ...state,
            roles: [2, 0],
            lights: [
              { ...state.lights[0], mode: 1, brightness: 77, hue: 120, saturation: 200, effect: 1 },
              state.lights[1],
            ],
          }}
          send={send}
        />
      </MantineProvider>,
    );
    const brightness = screen.getByRole('slider', { name: 'Brightness' });
    fireEvent.keyDown(brightness, { key: 'ArrowRight' });
    expect(send).toHaveBeenLastCalledWith({
      op: 'lamp',
      instance: 0,
      mode: 'breath',
      brightness: 78,
      hue: 120,
      saturation: 200,
      period: 3000,
      effect: 1,
    });
  });

  it('rolls a slider back when the action cannot be sent', async () => {
    const send = vi.fn(() => false);
    render(
      <MantineProvider env="test">
        <LampsSection
          state={{
            ...state,
            roles: [2, 0],
            lights: [
              { ...state.lights[0], mode: 2, brightness: 50, hue: 120, saturation: 200 },
              state.lights[1],
            ],
          }}
          send={send}
        />
      </MantineProvider>,
    );
    const brightness = screen.getByRole('slider', { name: 'Brightness' });
    fireEvent.keyDown(brightness, { key: 'ArrowRight' });
    expect(send).toHaveBeenCalled();
    await waitFor(() => {
      expect(brightness.getAttribute('aria-valuenow')).toBe('50');
    });
  });

  it('disables lamp sliders while offline', () => {
    const send = vi.fn();
    render(
      <MantineProvider env="test">
        <LampsSection
          state={{
            ...state,
            roles: [2, 0],
            lights: [
              { ...state.lights[0], mode: 2, brightness: 50, hue: 120, saturation: 200 },
              state.lights[1],
            ],
          }}
          send={send}
          online={false}
        />
      </MantineProvider>,
    );
    const brightness = screen.getByRole('slider', { name: 'Brightness' });
    fireEvent.keyDown(brightness, { key: 'ArrowRight' });
    expect(send).not.toHaveBeenCalled();
  });

  it('sends lamp saturation including zero for white', () => {
    const send = vi.fn();
    render(
      <MantineProvider env="test">
        <LampsSection
          state={{
            ...state,
            roles: [2, 0],
            lights: [
              { ...state.lights[0], mode: 2, brightness: 255, hue: 120, saturation: 0 },
              state.lights[1],
            ],
          }}
          send={send}
        />
      </MantineProvider>,
    );
    const saturation = screen.getByRole('slider', { name: 'Saturation' });
    expect(saturation.getAttribute('aria-valuenow')).toBe('0');
    fireEvent.keyDown(saturation, { key: 'ArrowRight' });
    expect(send).toHaveBeenLastCalledWith({
      op: 'lamp',
      instance: 0,
      mode: 'solid',
      brightness: 255,
      hue: 120,
      saturation: 1,
      period: 3000,
      effect: 0,
    });
  });
});

describe('display panel', () => {
  it('toggles the local-screen switch and shows panel presence', () => {
    const send = vi.fn();
    const view = render(
      <MantineProvider env="test">
        <DisplayPolicySection
          state={{
            ...state,
            roles: [1, 0],
            display: { policy: 0, panelPresent: true },
          }}
          send={send}
        />
      </MantineProvider>,
    );
    const toggle = screen.getByRole('switch', {
      name: 'Turn off local screen during remote viewing',
    }) as HTMLInputElement;
    expect(toggle.checked).toBe(false);
    expect(screen.getByText('Panel attached')).toBeTruthy();
    expect(screen.getByText(/When on, the local panel stays dark/)).toBeTruthy();
    fireEvent.click(toggle);
    expect(send).toHaveBeenLastCalledWith({
      op: 'display',
      action: 'policy',
      policy: 'remoteOnly',
    });

    view.rerender(
      <MantineProvider env="test">
        <DisplayPolicySection
          state={{
            ...state,
            roles: [1, 0],
            display: { policy: 1, panelPresent: true },
          }}
          send={send}
        />
      </MantineProvider>,
    );
    const enabled = screen.getByRole('switch', {
      name: 'Turn off local screen during remote viewing',
    }) as HTMLInputElement;
    expect(enabled.checked).toBe(true);
    fireEvent.click(enabled);
    expect(send).toHaveBeenLastCalledWith({
      op: 'display',
      action: 'policy',
      policy: 'sync',
    });
  });

  it('disables the local-screen switch when the panel is detached', () => {
    const send = vi.fn();
    render(
      <MantineProvider env="test">
        <DisplayPolicySection
          state={{
            ...state,
            roles: [1, 0],
            display: { policy: 1, panelPresent: false },
          }}
          send={send}
        />
      </MantineProvider>,
    );
    expect(screen.getByText('Panel detached')).toBeTruthy();
    expect(screen.getByText(/No local panel is attached/)).toBeTruthy();
    const toggle = screen.getByRole('switch', {
      name: 'Turn off local screen during remote viewing',
    }) as HTMLInputElement;
    expect(toggle.checked).toBe(true);
    expect(toggle.disabled).toBe(true);
    fireEvent.click(toggle);
    expect(send).not.toHaveBeenCalled();
  });

  it('hides the policy controls when the resolved manifest has no display view', () => {
    const { container } = render(
      <MantineProvider env="test">
        <DisplayPolicySection
          state={{
            ...state,
            roles: [1, 0],
            display: { policy: 0, panelPresent: true },
          }}
          send={vi.fn()}
          views={['mirror', 'scene']}
        />
      </MantineProvider>,
    );
    expect(container.querySelector('.display-policy')).toBeNull();
  });

  it('hides screen policy controls without the screen role while keeping lamps available', () => {
    const send = vi.fn();
    const { container } = render(
      <MantineProvider env="test">
        <DisplayPanel
          state={{
            ...state,
            roles: [2, 0],
            backed: 0,
            display: { policy: 0, panelPresent: false },
            lights: [state.lights[0], state.lights[1]],
          }}
          send={send}
        />
      </MantineProvider>,
    );
    expect(screen.queryByText('Local screen output')).toBeNull();
    expect(screen.queryByText('Panel detached')).toBeNull();
    expect(screen.queryByRole('slider', { name: 'Level' })).toBeNull();
    expect(container.querySelector('.display-policy')).toBeNull();
    expect(screen.getByText('Lamp 1')).toBeTruthy();
    expect(screen.getByText('Lamps')).toBeTruthy();
    expect(screen.queryByText('Screen and glow')).toBeNull();
  });

  it('summarizes the current output and groups screen and lamp controls', () => {
    const { container } = render(
      <MantineProvider env="test">
        <DisplayPanel
          state={{
            ...state,
            roles: [1, 2],
            backlight: 40,
            lights: [
              { ...state.lights[0], mode: 0 },
              { ...state.lights[1], mode: 0 },
            ],
          }}
          send={vi.fn()}
        />
      </MantineProvider>,
    );
    expect(screen.getByText('Current output')).toBeTruthy();
    expect(screen.getByText('Screen and glow')).toBeTruthy();
    expect(screen.getByText('Lamps')).toBeTruthy();
    expect(container.textContent).toContain('Screen backlight 40%');
    expect(container.textContent).toContain('0/1 lamps on');
    expect(container.querySelector('.display-screen-grid .media-section')).toBeTruthy();
    expect(container.querySelector('.display-summary')).toBeTruthy();
    expect(container.querySelectorAll('.display-group')).toHaveLength(2);
  });
});

describe('glow section', () => {
  it('sends glow saturation and allows a zero peak (black)', () => {
    const send = vi.fn();
    render(
      <MantineProvider env="test">
        <GlowSection
          state={{
            ...state,
            roles: [1, 0],
            glow: { ...state.glow, scope: 2, pattern: 0, period: 1000, hue: 40, saturation: 0, peak: 0 },
          }}
          send={send}
        />
      </MantineProvider>,
    );
    const peak = screen.getByRole('slider', { name: 'Peak' });
    expect(peak.getAttribute('aria-valuemin')).toBe('0');
    expect(peak.getAttribute('aria-valuenow')).toBe('0');
    const saturation = screen.getByRole('slider', { name: 'Saturation' });
    expect(saturation.getAttribute('aria-valuenow')).toBe('0');
    fireEvent.keyDown(saturation, { key: 'ArrowRight' });
    expect(send).toHaveBeenLastCalledWith({
      op: 'glow',
      scope: 2,
      pattern: 0,
      period: 1000,
      hue: 40,
      saturation: 1,
      peak: 0,
    });
  });
});
