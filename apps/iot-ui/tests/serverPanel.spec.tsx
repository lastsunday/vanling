import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { ServerPanel } from '../src/components/ServerPanel';
import { ServerStopDialog } from '../src/components/ServerStopDialog';
import type { ActionSender } from '../src/action';
import type { DeviceState, ServerState } from '../src/schemas';
import type { ServerStopMode } from '../src/serverInfo';
import { makeEntry, state } from './fixtures';

const entry = makeEntry({ addresses: ['http://192.168.1.20'], addedAt: 1 });

function server(overrides: Partial<ServerState> = {}): ServerState {
  return {
    serving: true,
    resumeIn: 0,
    http: true,
    https: true,
    redirect: true,
    tls: true,
    ...overrides,
  };
}

function renderPanel({
  deviceState = state,
  online = true,
  pauseUntil = null,
  sameOrigin,
  canControl = true,
  canConfig = true,
  onRequestStop = vi.fn((_mode: ServerStopMode) => {}),
  send = vi.fn((_action: Parameters<ActionSender>[0]) => true),
}: {
  deviceState?: DeviceState;
  online?: boolean;
  pauseUntil?: number | null;
  sameOrigin?: boolean;
  canControl?: boolean;
  canConfig?: boolean;
  onRequestStop?: (mode: ServerStopMode) => void;
  send?: ActionSender;
} = {}) {
  render(
    <MantineProvider env="test">
      <ServerPanel
        entry={entry}
        state={deviceState}
        send={send}
        online={online}
        pauseUntil={pauseUntil}
        sameOrigin={sameOrigin}
        canControl={canControl}
        canConfig={canConfig}
        onRequestStop={onRequestStop}
      />
    </MantineProvider>,
  );
  return { onRequestStop, send };
}

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.clearAllMocks();
});

describe('server feature panel', () => {
  it('shows listeners, endpoint, certificate and stop actions', () => {
    const { onRequestStop } = renderPanel();
    expect(screen.getByText('Built-in device web server')).toBeTruthy();
    expect(screen.getByText('Serving')).toBeTruthy();
    expect(screen.getByText('80/443')).toBeTruthy();
    expect(screen.getByText('TLS')).toBeTruthy();
    expect(screen.getByText('Redirect to HTTPS')).toBeTruthy();
    const link = screen.getByRole('link', { name: 'https://192.168.1.20' });
    expect(link.getAttribute('target')).toBe('_blank');
    const cert = screen.getByRole('link', { name: 'Download certificate' });
    expect(cert.getAttribute('href')).toBe('https://192.168.1.20/ca.der');
    expect(screen.getByText('API')).toBeTruthy();
    expect(screen.getByText('/ws')).toBeTruthy();
    expect(screen.getByText('/ws/video')).toBeTruthy();
    expect(screen.getByText('/api/v1/hello')).toBeTruthy();
    expect(screen.getByText('/api/v1/manifest')).toBeTruthy();
    expect(screen.getByText('/api/v1/session')).toBeTruthy();
    expect(screen.getByText('/api/v1/cert')).toBeTruthy();
    expect(screen.getByText('http://192.168.1.20')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Pause' }));
    expect(onRequestStop).toHaveBeenLastCalledWith('pause');
    fireEvent.click(screen.getByRole('button', { name: 'Stop server' }));
    expect(onRequestStop).toHaveBeenLastCalledWith('hold');
  });

  it('sends coherent listener changes and gates them on TLS and firmware support', () => {
    const { send } = renderPanel();
    fireEvent.click(screen.getByRole('switch', { name: 'HTTP' }));
    expect(send).toHaveBeenLastCalledWith({
      op: 'web',
      action: 'config',
      http: false,
      https: true,
      redirect: false,
    });
    fireEvent.click(screen.getByRole('switch', { name: 'Redirect to HTTPS' }));
    expect(send).toHaveBeenLastCalledWith({
      op: 'web',
      action: 'config',
      http: true,
      https: true,
      redirect: false,
    });
    cleanup();

    renderPanel({
      deviceState: { ...state, server: server({ http: true, https: false }) },
    });
    expect(
      (screen.getByRole('switch', { name: 'HTTP' }) as HTMLInputElement).disabled,
    ).toBe(true);
    expect(
      (screen.getByRole('switch', { name: 'Redirect to HTTPS' }) as HTMLInputElement).disabled,
    ).toBe(true);
    cleanup();

    renderPanel({
      deviceState: { ...state, server: server({ http: false, https: true }) },
    });
    expect(
      (screen.getByRole('switch', { name: 'HTTP' }) as HTMLInputElement).disabled,
    ).toBe(false);
    expect(
      (screen.getByRole('switch', { name: 'HTTPS' }) as HTMLInputElement).disabled,
    ).toBe(true);
    cleanup();

    renderPanel({
      deviceState: { ...state, server: server({ tls: false, https: false }) },
    });
    expect(
      (screen.getByRole('switch', { name: 'HTTPS' }) as HTMLInputElement).disabled,
    ).toBe(true);
    expect(screen.getByText('This firmware has no TLS, so HTTPS cannot be enabled.')).toBeTruthy();
    cleanup();

    renderPanel({ canConfig: false, online: true });
    expect(
      (screen.getByRole('switch', { name: 'HTTP' }) as HTMLInputElement).disabled,
    ).toBe(true);
    expect(
      screen.getByText('This firmware or device does not support server controls.'),
    ).toBeTruthy();
    cleanup();

    renderPanel({ online: false });
    expect(screen.getByText('The device is offline, so server controls are unavailable.')).toBeTruthy();
  });

  it('offers only a timed pause on a headless board', () => {
    renderPanel({ deviceState: { ...state, roles: [0, 0], server: server() } });
    expect(screen.getByRole('button', { name: 'Pause' })).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Stop server' })).toBeNull();
  });

  it('shows a paused countdown and resumes on request', () => {
    const { send } = renderPanel({
      deviceState: {
        ...state,
        roles: [0, 0],
        server: server({ serving: false, resumeIn: 42 }),
      },
    });
    expect(screen.getByText('Paused · resumes in 42s')).toBeTruthy();
    expect(screen.getByText('Resumes automatically in 42 seconds.')).toBeTruthy();
    const timer = screen.getByRole('timer', {
      name: 'Server paused; resumes automatically in 42 seconds',
    });
    expect(within(timer).getByText('Resume countdown')).toBeTruthy();
    expect(timer.textContent).toContain('42s');
    const progress = timer.querySelector<HTMLElement>('.server-panel-progress > span');
    expect(progress?.style.width).toBe('70%');
    expect(screen.queryByRole('link', { name: 'https://192.168.1.20' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Resume now' }));
    expect(send).toHaveBeenCalledWith({ op: 'web', action: 'serve' });
  });

  it('keeps counting the pause down locally while offline', () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-01-01T00:00:00.000Z'));
    const { send } = renderPanel({
      online: false,
      pauseUntil: Date.now() + 42_000,
      deviceState: {
        ...state,
        server: server({ serving: false, resumeIn: 42 }),
      },
    });
    let timer = screen.getByRole('timer', {
      name: 'Server paused; resumes automatically in 42 seconds',
    });
    expect(screen.getByText('Paused · resumes in 42s')).toBeTruthy();
    expect(timer.textContent).toContain('42s');
    expect(
      screen.getByText('The device is offline, so server controls are unavailable.'),
    ).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Resume now' }).hasAttribute('disabled')).toBe(true);
    expect(
      screen.queryByText('Held stopped; turn it back on on the device or in this panel.'),
    ).toBeNull();

    act(() => {
      vi.advanceTimersByTime(1_000);
    });
    timer = screen.getByRole('timer', {
      name: 'Server paused; resumes automatically in 41 seconds',
    });
    expect(screen.getByText('Paused · resumes in 41s')).toBeTruthy();
    expect(timer.textContent).toContain('41s');
    expect(screen.getByRole('button', { name: 'Resume now' }).hasAttribute('disabled')).toBe(true);

    act(() => {
      vi.advanceTimersByTime(41_000);
    });
    expect(screen.queryByRole('timer')).toBeNull();
    expect(screen.getByText('Stopped')).toBeTruthy();
    expect(send).not.toHaveBeenCalled();
  });

  it('shows the held-stopped hint and disables controls when offline or unsupported', () => {
    renderPanel({
      deviceState: {
        ...state,
        server: server({ serving: false, resumeIn: 0 }),
      },
    });
    expect(screen.getByText('Held stopped; turn it back on on the device or in this panel.')).toBeTruthy();
    cleanup();

    renderPanel({ canControl: false });
    expect(
      (screen.getByRole('button', { name: 'Pause' }) as HTMLButtonElement).disabled,
    ).toBe(true);
    expect(
      (screen.getByRole('button', { name: 'Stop server' }) as HTMLButtonElement).disabled,
    ).toBe(true);
    cleanup();

    renderPanel({ online: false });
    expect(
      (screen.getByRole('button', { name: 'Pause' }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });

  it('warns when the panel is hosted by the device being stopped', () => {
    renderPanel({ sameOrigin: true });
    expect(
      screen.getByText(
        'This panel is served by the device, so the page disconnects while the server is off.',
      ),
    ).toBeTruthy();
    cleanup();
    renderPanel({ sameOrigin: true, deviceState: { ...state, server: server({ serving: false }) } });
    expect(
      screen.queryByText(
        'This panel is served by the device, so the page disconnects while the server is off.',
      ),
    ).toBeNull();
  });
});

describe('server stop confirmation', () => {
  it('explains hold stop and extra task stops', () => {
    const onCancel = vi.fn();
    const onConfirm = vi.fn();
    render(
      <MantineProvider env="test">
        <ServerStopDialog
          opened
          mode="hold"
          selfHosted
          alsoStopsTasks
          onCancel={onCancel}
          onConfirm={onConfirm}
        />
      </MantineProvider>,
    );
    expect(screen.getByText('Stop the device server?')).toBeTruthy();
    expect(
      screen.getByText(
        'The server stays stopped until you turn it back on on the device or in this panel. Active connections and tasks will stop.',
      ),
    ).toBeTruthy();
    expect(screen.getByText('Other active tasks on the device will be stopped too.')).toBeTruthy();
    expect(
      screen.getByText(
        'This panel is hosted by the device, so it disconnects while the server is off.',
      ),
    ).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(onCancel).toHaveBeenCalledTimes(1);
    expect(onConfirm).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Stop server' }));
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  it('states the auto-resume delay for pause and mixed batches', () => {
    const { rerender } = render(
      <MantineProvider env="test">
        <ServerStopDialog opened mode="pause" onCancel={vi.fn()} onConfirm={vi.fn()} />
      </MantineProvider>,
    );
    expect(screen.getByText('Pause the device server?')).toBeTruthy();
    expect(
      screen.getByText(
        'The server pauses for 60 seconds, then resumes automatically. Connections and tasks stop during the pause.',
      ),
    ).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Pause server' })).toBeTruthy();

    rerender(
      <MantineProvider env="test">
        <ServerStopDialog opened mode="mixed" onCancel={vi.fn()} onConfirm={vi.fn()} />
      </MantineProvider>,
    );
    expect(screen.getByText('Stop the selected device servers?')).toBeTruthy();
    expect(
      screen.getByText(
        'Devices with a screen stay stopped until turned back on locally or in the panel; headless devices pause for 60 seconds and resume automatically. Active connections and tasks stop.',
      ),
    ).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Stop servers' })).toBeTruthy();
  });
});
