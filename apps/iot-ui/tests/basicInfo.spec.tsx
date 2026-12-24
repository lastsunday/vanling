import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import {
  ageOf,
  audioLevelActive,
  BasicInfo,
  heapTier,
  levelSegments,
  signalBars,
  signalTier,
} from '../src/components/DeviceCardSections';
import { MiniBars } from '../src/components/MetricCharts';
import { formatUpdated } from '../src/deviceMetrics';
import { DeviceHistory, type HistorySample } from '../src/ring';
import { BACKED, type DeviceInfo, type DeviceState } from '../src/schemas';
import { shortDeviceId } from '../src/identity';
import type { SessionStatus } from '../src/session';
import { deviceId, info, makeEntry, state } from './fixtures';

function renderInfo(overrides?: {
  info?: DeviceInfo;
  state?: DeviceState;
  history?: DeviceHistory;
  updatedAt?: number;
  audioActive?: boolean;
  status?: SessionStatus;
  provisional?: boolean;
  serverPauseUntil?: number | null;
  onOpenAttitude?: () => void;
}) {
  return render(
    <MantineProvider env="test">
      <BasicInfo
        entry={makeEntry({ id: deviceId, addresses: ['http://192.168.1.20'] })}
        info={overrides?.info ?? info}
        state={overrides?.state ?? state}
        history={overrides?.history}
        updatedAt={overrides?.updatedAt ?? Date.now()}
        audioActive={overrides?.audioActive ?? false}
        status={overrides?.status}
        provisional={overrides?.provisional}
        serverPauseUntil={overrides?.serverPauseUntil}
        onOpenAttitude={overrides?.onOpenAttitude}
      />
    </MantineProvider>,
  );
}

function trafficSample(
  t: number,
  rxBytes: number | null,
  txBytes: number | null,
  ws?: {
    rxBytes: number | null;
    txBytes: number | null;
    rxMessages: number | null;
    txMessages: number | null;
  },
): HistorySample {
  return {
    t,
    heapFree: 1_024,
    heapMin: 1_024,
    level: 0,
    rssi: -55,
    accel: [0, 0, 1_000],
    gyro: [0, 0, 0],
    tilt: [0, 0, 0],
    dropped: 0,
    served: 1,
    actions: 3,
    rxBytes,
    txBytes,
    wsSessions: 2,
    wsRxBytes: ws?.rxBytes ?? null,
    wsTxBytes: ws?.txBytes ?? null,
    wsRxMessages: ws?.rxMessages ?? null,
    wsTxMessages: ws?.txMessages ?? null,
  };
}

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: undefined });
});

describe('basic info helpers', () => {
  it('classifies signal tiers', () => {
    expect(signalTier(null)).toBe('unknown');
    expect(signalTier(-55)).toBe('good');
    expect(signalTier(-60)).toBe('good');
    expect(signalTier(-61)).toBe('fair');
    expect(signalTier(-79)).toBe('fair');
    expect(signalTier(-80)).toBe('poor');
  });

  it('maps rssi to signal bar counts', () => {
    expect(signalBars(null)).toBe(0);
    expect(signalBars(-45)).toBe(5);
    expect(signalBars(-50)).toBe(5);
    expect(signalBars(-51)).toBe(4);
    expect(signalBars(-60)).toBe(4);
    expect(signalBars(-61)).toBe(3);
    expect(signalBars(-70)).toBe(3);
    expect(signalBars(-71)).toBe(2);
    expect(signalBars(-80)).toBe(2);
    expect(signalBars(-81)).toBe(1);
  });

  it('scales audio level segments against the history peak', () => {
    expect(levelSegments(0, [])).toBe(0);
    expect(levelSegments(-1, [500])).toBe(0);
    expect(levelSegments(250, [500])).toBe(5);
    expect(levelSegments(321, [])).toBe(10);
    expect(levelSegments(1, [1_000])).toBe(1);
    expect(levelSegments(500, [100, 500, 2_000])).toBe(3);
  });

  it('classifies heap tiers', () => {
    expect(heapTier(84)).toBe('ok');
    expect(heapTier(85)).toBe('tight');
    expect(heapTier(94.9)).toBe('tight');
    expect(heapTier(95)).toBe('critical');
  });

  it('formats relative update ages', () => {
    const now = 1_000_000;
    expect(ageOf(now, now - 500)).toEqual({ unit: 'seconds', value: 0 });
    expect(ageOf(now, now - 1_000)).toEqual({ unit: 'seconds', value: 1 });
    expect(ageOf(now, now - 12_000)).toEqual({ unit: 'seconds', value: 12 });
    expect(ageOf(now, now - 120_000)).toEqual({ unit: 'minutes', value: 2 });
    expect(ageOf(now, now - 7_200_000)).toEqual({ unit: 'hours', value: 2 });
    expect(ageOf(now, now + 5_000)).toEqual({ unit: 'seconds', value: 0 });
    const t = (key: string, options?: Record<string, unknown>) => {
      const templates: Record<string, string> = {
        'device.updatedSeconds': 'Updated {{count}}s ago',
        'device.updatedMinutes': 'Updated {{count}} min ago',
        'device.updatedHours': 'Updated {{count}}h ago',
        'device.updatedSecondsShort': '{{count}}s ago',
        'device.updatedMinutesShort': '{{count}}m ago',
        'device.updatedHoursShort': '{{count}}h ago',
      };
      return (templates[key] ?? key).replace('{{count}}', String(options?.count ?? ''));
    };
    expect(formatUpdated(t, now, now - 12_000)).toBe('Updated 12s ago');
    expect(formatUpdated(t, now, now - 120_000)).toBe('Updated 2 min ago');
    expect(formatUpdated(t, now, now - 7_200_000, true)).toBe('2h ago');
  });

  it('treats device recording and media activity as active audio', () => {
    const idle = { listening: false, deviceRecording: false };
    expect(audioLevelActive({ audio: 0 }, idle)).toBe(false);
    expect(audioLevelActive({ audio: 1 }, idle)).toBe(true);
    expect(audioLevelActive({ audio: 0 }, { ...idle, listening: true })).toBe(true);
    expect(audioLevelActive({ audio: 0 }, { ...idle, deviceRecording: true })).toBe(true);
  });
});

describe('device card basic info', () => {

  it('renders the device id, MAC and connection status in basic info', () => {
    const { container } = renderInfo({ status: 'lost', provisional: true });
    const identity = container.querySelector('.card-identity');
    expect(identity?.textContent).toContain(`Device ID ${shortDeviceId(deviceId)}`);
    expect(identity?.querySelector('.card-identity-id')?.getAttribute('title')).toBe(deviceId);
    expect(identity?.querySelector('.card-identity-id')?.getAttribute('aria-label')).toBe(
      `Device ID ${deviceId}`,
    );
    expect(identity?.textContent).toContain(`MAC ${info.mac}`);
    expect(identity?.querySelector('.card-identity-status')?.textContent).toContain('lost');
    expect(identity?.querySelector('.card-identity-status')?.textContent).toContain('Provisional');
    expect(identity?.querySelector('.card-identity-id')).toBeTruthy();
    expect(identity?.querySelector('.card-identity-mac')).toBeTruthy();
    expect(identity?.querySelector('.card-identity-status')).toBeTruthy();
    expect(identity?.children[1]?.classList.contains('card-identity-mac')).toBe(true);
  });

  it('copies the full device id from the identity row', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });
    const view = renderInfo();
    const button = view.container.querySelector('.card-identity-id .copy-value-button');
    expect(button?.getAttribute('aria-label')).toBe('Copy full device ID');

    await act(async () => {
      fireEvent.click(button!);
    });

    expect(writeText).toHaveBeenCalledWith(deviceId);
    expect(writeText).not.toHaveBeenCalledWith(shortDeviceId(deviceId));
  });

  it('shows the server status, listeners and endpoint actions from the state group', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });
    const view = renderInfo();
    const server = view.container.querySelector('.card-server');
    expect(server).toBeTruthy();
    expect(server?.textContent).toContain('Serving');
    expect(server?.textContent).toContain('TLS');
    expect(server?.textContent).toContain('80/443');
    expect(server?.textContent).toContain('Redirect to HTTPS');
    expect(server?.querySelectorAll('.card-server-mark svg')).toHaveLength(2);
    const link = server?.querySelector('a.card-server-link');
    expect(link?.getAttribute('href')).toBe('https://192.168.1.20');
    expect(link?.getAttribute('target')).toBe('_blank');
    const cert = server?.querySelector('a.card-server-cert');
    expect(cert?.getAttribute('href')).toBe('https://192.168.1.20/ca.der');
    const copy = server?.querySelector('.copy-value-button');
    expect(copy?.getAttribute('aria-label')).toBe('Copy device address');
    await act(async () => {
      fireEvent.click(copy!);
    });
    expect(writeText).toHaveBeenCalledWith('https://192.168.1.20');
    view.unmount();

    const httpOnly = renderInfo({
      state: {
        ...state,
        server: {
          serving: true,
          resumeIn: 0,
          http: true,
          https: false,
          redirect: false,
          tls: true,
        },
      },
    });
    const row = httpOnly.container.querySelector('.card-server');
    expect(row?.textContent).toContain('HTTP');
    expect(row?.textContent).toContain('80');
    expect(row?.textContent).not.toContain('Redirect to HTTPS');
    expect(row?.querySelector('a.card-server-cert')?.getAttribute('href')).toBe(
      'http://192.168.1.20/ca.der',
    );
    expect(row?.querySelector('a.card-server-link')?.getAttribute('href')).toBe(
      'http://192.168.1.20',
    );
    httpOnly.unmount();

    const paused = renderInfo({
      state: {
        ...state,
        server: {
          serving: false,
          resumeIn: 37,
          http: true,
          https: true,
          redirect: false,
          tls: true,
        },
      },
    });
    const pausedRow = paused.container.querySelector('.card-server');
    expect(pausedRow?.textContent).toContain('Paused · resumes in 37s');
    expect(pausedRow?.querySelector('a.card-server-link')).toBeNull();
    paused.unmount();

    const stopped = renderInfo({
      state: {
        ...state,
        server: {
          serving: false,
          resumeIn: 0,
          http: true,
          https: true,
          redirect: false,
          tls: true,
        },
      },
    });
    const stoppedRow = stopped.container.querySelector('.card-server');
    expect(stoppedRow?.textContent).toContain('Stopped');
    expect(stoppedRow?.querySelector('a.card-server-link')).toBeNull();
    expect(stoppedRow?.querySelector('.copy-value-button')).toBeNull();
    stopped.unmount();

    const legacy = renderInfo({
      state: { ...state, server: undefined },
    });
    expect(legacy.container.querySelector('.card-server')).toBeNull();
  });

  it('counts a paused server down from a local deadline', () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-01-01T00:00:00.000Z'));
    const view = renderInfo({
      state: {
        ...state,
        server: {
          serving: false,
          resumeIn: 37,
          http: true,
          https: true,
          redirect: false,
          tls: true,
        },
      },
      serverPauseUntil: Date.now() + 37_000,
    });
    const row = view.container.querySelector('.card-server');
    expect(row?.textContent).toContain('Paused · resumes in 37s');
    act(() => {
      vi.advanceTimersByTime(1_000);
    });
    expect(row?.textContent).toContain('Paused · resumes in 36s');
    act(() => {
      vi.advanceTimersByTime(36_000);
    });
    expect(view.container.querySelector('.card-server')?.textContent).toContain('Stopped');
    view.unmount();
  });

  it('leaves feature entry points to the card header icons instead of capability tags', () => {
    const view = renderInfo();
    expect(view.container.querySelector('.card-capabilities')).toBeNull();
    expect(view.container.querySelector('.device-capability-btn')).toBeNull();
  });

  it('shows the current link IP and falls back to a dash when missing', () => {
    const view = renderInfo();
    const ip = view.container.querySelector('.card-network-ip .card-network-value');
    expect(screen.getByText('Current IP')).toBeTruthy();
    expect(ip?.textContent).toBe('192.168.1.20');
    view.unmount();

    const missing = renderInfo({
      state: { ...state, link: { ...state.link, address: null } },
    });
    expect(missing.container.querySelector('.card-network-ip .card-network-value')?.textContent).toBe(
      '—',
    );
  });
  it('shows the page, uptime, network line and health tiles', () => {
    const view = renderInfo();
    expect(screen.getByText('Page')).toBeTruthy();
    expect(screen.getByText('home')).toBeTruthy();
    const now = view.container.querySelector('.card-now');
    expect(now?.textContent).toContain('1s');
    expect(now?.textContent).not.toContain('Screen');
    expect(now?.textContent).not.toContain('Network');
    const network = view.container.querySelector('.card-network');
    const primary = network?.querySelector('.card-network-primary');
    expect(primary?.textContent).toContain('Network');
    expect(primary?.textContent).toContain('lab');
    expect(primary?.textContent).toContain('connected');
    expect(primary?.textContent).toContain('Current IP');
    expect(primary?.querySelector('.card-network-ip .card-network-value')?.textContent).toBe(
      '192.168.1.20',
    );
    expect(primary?.textContent).toContain('-55 dBm');
    expect(primary?.textContent).toContain('Good');
    expect(primary?.querySelectorAll('.card-signal-meter .segment.is-on').length).toBe(4);
    const values = Array.from(view.container.querySelectorAll('.metric-value'), (node) => node.textContent);
    expect(values).toEqual(['1 / 2 KiB', '42.7 °C', '37%', '1', '3', '2']);
    expect(screen.getByText('HTTP requests')).toBeTruthy();
    expect(screen.getByText('Intent count')).toBeTruthy();
    expect(screen.getByText('0 dropped')).toBeTruthy();
    expect(screen.getByText('WebSocket connections')).toBeTruthy();
    const traffic = network?.querySelector('.card-traffic');
    expect(traffic?.getAttribute('aria-label')).toBe('Network traffic');
    expect(traffic?.textContent).not.toContain('Network traffic');
    expect(traffic?.textContent).toContain('Live');
    expect(traffic?.textContent).toContain('Total');
    expect(traffic?.querySelector('.is-live .card-traffic-number')?.textContent).toBe('—');
    expect(
      Array.from(traffic?.querySelectorAll('.is-total .card-traffic-number') ?? [], (node) => node.textContent),
    ).toEqual(['512.00', '3.00']);
    expect(
      Array.from(traffic?.querySelectorAll('.is-total .card-traffic-unit') ?? [], (node) => node.textContent),
    ).toEqual(['B', 'KiB']);
  });

  it('shows live traffic rates and dashes when firmware omits the counters', () => {
    const history = new DeviceHistory();
    history.push(trafficSample(1_000, 1_000, 100));
    history.push(trafficSample(2_000, 3_048, 612));
    const view = renderInfo({ history });
    const traffic = view.container.querySelector('.card-traffic');
    expect(
      Array.from(traffic?.querySelectorAll('.is-live .card-traffic-number') ?? [], (node) => node.textContent),
    ).toEqual(['512.00', '2.00']);
    expect(
      Array.from(traffic?.querySelectorAll('.is-live .card-traffic-unit') ?? [], (node) => node.textContent),
    ).toEqual(['B/s', 'KiB/s']);
    expect(
      Array.from(traffic?.querySelectorAll('.is-total .card-traffic-number') ?? [], (node) => node.textContent),
    ).toEqual(['512.00', '3.00']);
    view.unmount();

    const {
      rxBytes: _rx,
      txBytes: _tx,
      wsSessions: _ws,
      wsRxBytes: _wsRx,
      wsTxBytes: _wsTx,
      wsRxMessages: _wsRxMessages,
      wsTxMessages: _wsTxMessages,
      ...oldHealth
    } = state.health;
    const old = renderInfo({ state: { ...state, health: oldHealth } });
    const totals = Array.from(
      old.container.querySelectorAll('.is-total .card-traffic-number'),
      (node) => node.textContent,
    );
    expect(totals).toEqual(['—', '—']);
    const tile = screen.getByText('WebSocket connections').closest('.card-metric');
    expect(tile?.classList.contains('card-ws-metric')).toBe(true);
    expect(tile?.querySelector('.metric-value')?.textContent).toBe('—');
    expect(
      Array.from(tile?.querySelectorAll('.card-ws-number') ?? [], (node) => node.textContent),
    ).toEqual(['—', '—', '—', '—', '—', '—', '—', '—']);
    expect(
      Array.from(tile?.querySelectorAll('.card-ws-unit') ?? [], (node) => node.textContent),
    ).toEqual(['', '', '', '', '', '', '', '']);
  });

  it('shows WebSocket-specific traffic, message rates and totals', () => {
    const history = new DeviceHistory();
    history.push(
      trafficSample(1_000, null, null, {
        rxBytes: 1_000,
        txBytes: 100,
        rxMessages: 5,
        txMessages: 2,
      }),
    );
    history.push(
      trafficSample(2_000, null, null, {
        rxBytes: 3_048,
        txBytes: 1_124,
        rxMessages: 39,
        txMessages: 14,
      }),
    );
    const view = renderInfo({
      history,
      state: {
        ...state,
        health: {
          ...state.health,
          wsSessions: 3,
          wsRxBytes: 3_072,
          wsTxBytes: 1_024,
          wsRxMessages: 456,
          wsTxMessages: 123,
        },
      },
    });
    const tile = screen.getByText('WebSocket connections').closest('.card-metric');
    expect(tile?.classList.contains('card-ws-metric')).toBe(true);
    expect(tile?.querySelector('.metric-value')?.textContent).toBe('3');
    const rowNumbers = (selector: string) =>
      Array.from(tile?.querySelectorAll(selector) ?? [], (node) => node.textContent);
    expect(rowNumbers('.is-live .card-ws-number')).toEqual(['1.00', '12.00', '2.00', '34.00']);
    expect(rowNumbers('.is-live .card-ws-unit')).toEqual([
      'KiB/s',
      'msg/s',
      'KiB/s',
      'msg/s',
    ]);
    expect(rowNumbers('.is-total .card-ws-number')).toEqual(['1.00', '123.00', '3.00', '456.00']);
    expect(rowNumbers('.is-total .card-ws-unit')).toEqual(['KiB', 'msg', 'KiB', 'msg']);
    expect(tile?.querySelector('.card-ws-sep')).toBeNull();
    expect(tile?.querySelectorAll('.card-ws-item').length).toBe(4);
    const liveRows = tile?.querySelectorAll('.is-live .card-ws-item') ?? [];
    expect(liveRows.length).toBe(2);
    expect(liveRows[0]?.getAttribute('title')).toBe('Upload');
    expect(liveRows[1]?.getAttribute('title')).toBe('Download');
    view.unmount();
  });

  it('shows zero WebSocket rates without hiding rolled-back counters', () => {
    const history = new DeviceHistory();
    history.push(
      trafficSample(1_000, null, null, {
        rxBytes: 300,
        txBytes: 100,
        rxMessages: 9,
        txMessages: 4,
      }),
    );
    history.push(
      trafficSample(2_000, null, null, {
        rxBytes: 100,
        txBytes: 100,
        rxMessages: 8,
        txMessages: 4,
      }),
    );
    renderInfo({ history });
    const tile = screen.getByText('WebSocket connections').closest('.card-metric');
    expect(
      Array.from(tile?.querySelectorAll('.is-live .card-ws-number') ?? [], (node) => node.textContent),
    ).toEqual(['0.00', '0.00', '—', '—']);
  });

  it('exposes the heap meter as an accessible progressbar', () => {
    renderInfo();
    const meter = screen.getByRole('progressbar');
    expect(meter.getAttribute('aria-valuenow')).toBe('50');
    expect(meter.getAttribute('aria-label')).toBe('Heap used 50%');
  });

  it('labels a weak signal in the network line', () => {
    const view = renderInfo({
      state: { ...state, link: { ...state.link, rssi: -82 } },
    });
    expect(view.container.querySelector('.card-network-tier.tier-poor')?.textContent).toBe(' Weak');
    const meter = view.container.querySelector('.card-signal-meter');
    expect(meter?.classList.contains('tone-alarm')).toBe(true);
    expect(meter?.querySelectorAll('.segment.is-on').length).toBe(1);
    expect(view.container.querySelector('.card-metric.is-warn')).toBeNull();
  });

  it('marks a tight heap with a word as well as colour', () => {
    const view = renderInfo({
      info: { ...info, heapTotal: 10_000 },
      state: { ...state, health: { ...state.health, heapFree: 1_000, heapMin: 800 } },
    });
    expect(view.container.querySelector('.card-metric.is-warn')).toBeTruthy();
    expect(screen.getByText('min 1 KiB · high')).toBeTruthy();
    const heap = screen.getByText('App heap').closest('.card-metric');
    expect(heap?.querySelector('.metric-value')?.textContent).toBe('9 / 10 KiB');
  });

  it('combines the intent count with a dropped-intent warning', () => {
    const view = renderInfo({
      state: { ...state, dropped: 3, health: { ...state.health, served: 42, actions: 7 } },
    });
    expect(screen.getByText('42')).toBeTruthy();
    expect(screen.getByText('7')).toBeTruthy();
    const tile = screen.getByText('Intent count').closest('.card-metric');
    expect(tile?.classList.contains('is-warn')).toBe(true);
    expect(tile?.querySelector('.card-metric-note')?.textContent).toBe('3 dropped');
    expect(view.container.querySelectorAll('.metric-value').length).toBe(6);
  });

  it('shows chip temperature and estimated CPU load without alerting on CPU load', () => {
    const view = renderInfo({
      state: {
        ...state,
        health: { ...state.health, temperatureC10: 861, cpuLoad: 99 },
      },
    });
    const temp = screen.getByText('Chip temperature').closest('.card-metric')!;
    expect(temp.classList.contains('is-alarm')).toBe(true);
    expect(temp.querySelector('.metric-value')?.textContent).toBe('86.1 °C');
    expect(temp.querySelector('.mini-bars')).toBeTruthy();
    expect(temp.getAttribute('title')).toContain('not ambient temperature');

    const cpu = screen.getByText('CPU load').closest('.card-metric')!;
    expect(cpu.classList.contains('is-warn') || cpu.classList.contains('is-alarm')).toBe(false);
    expect(cpu.querySelector('.metric-value')?.textContent).toBe('99%');
    expect(cpu.querySelector('.mini-bars')).toBeTruthy();
    expect(cpu.querySelector('.card-metric-note')?.textContent).toBe('Estimated · no alert');
    view.unmount();
  });

  it('renders compact diagnostics facts and dashes for missing fields', () => {
    const view = renderInfo();
    const facts = Array.from(
      view.container.querySelectorAll('.card-diagnostic'),
      (node) => node.textContent,
    );
    expect(facts).toEqual([
      'Chip revision0.2',
      'Reset reasonPower-on',
      'Crashed boots in a row0',
      'Second-core stack high-water4780 / 8192 B',
    ]);
    view.unmount();

    const {
      temperatureC10: _temperature,
      cpuLoad: _cpu,
      resetReason: _reset,
      crashedBoots: _crashed,
      stackUsed: _stackUsed,
      stackTotal: _stackTotal,
      chipRevisionMajor: _major,
      chipRevisionMinor: _minor,
      ...oldHealth
    } = state.health;
    const legacy = renderInfo({ state: { ...state, health: oldHealth } });
    expect(
      Array.from(
        legacy.container.querySelectorAll('.card-diagnostic-value'),
        (node) => node.textContent,
      ),
    ).toEqual(['—', '—', '—', '—']);
    expect(
      screen.getByText('Chip temperature').closest('.card-metric')?.querySelector('.metric-value')
        ?.textContent,
    ).toBe('—');
    expect(
      screen.getByText('CPU load').closest('.card-metric')?.querySelector('.metric-value')
        ?.textContent,
    ).toBe('—');
  });

  it('places the compact attitude model at the bottom-right of the basic info footer', () => {
    const view = renderInfo({ onOpenAttitude: () => {} });
    const foot = view.container.querySelector('.card-basic-foot');
    expect(foot?.querySelector('.card-capabilities')).toBeNull();
    const model = foot?.querySelector('.card-motion-model');
    expect(model).toBeTruthy();
    expect(model?.querySelector('.attitude-scene.is-compact')).toBeTruthy();
    expect(model?.querySelector('.attitude-axes')).toBeNull();
    expect(model?.querySelector('.motion-model-status')?.getAttribute('data-valid')).toBe('true');
    expect(screen.getByRole('button', { name: 'Open attitude' })).toBeTruthy();
  });

  it('omits the attitude model when the device has no motion capability', () => {
    const view = renderInfo({ state: { ...state, backed: state.backed & ~BACKED.motion } });
    expect(view.container.querySelector('.card-motion-model')).toBeNull();
    expect(view.container.querySelector('.card-basic-foot .card-capabilities')).toBeNull();
  });

  it('marks a stale attitude model and opens attitude on click', () => {
    const onOpenAttitude = vi.fn();
    renderInfo({
      state: { ...state, motion: { ...state.motion, valid: false } },
      onOpenAttitude,
    });
    expect(
      document.querySelector('.card-motion-model .motion-model-status')?.getAttribute('data-valid'),
    ).toBe('false');
    const button = screen.getByRole('button', { name: 'Open attitude' });
    button.click();
    expect(onOpenAttitude).toHaveBeenCalledTimes(1);
  });

  it('hides the network line when the device has no network capability', () => {
    const view = renderInfo({ state: { ...state, backed: state.backed & ~BACKED.network } });
    expect(screen.queryByText('lab')).toBeNull();
    expect(screen.queryByText('connected')).toBeNull();
    expect(screen.queryByRole('img', { name: 'Signal' })).toBeNull();
    expect(view.container.querySelector('.card-network')).toBeNull();
    expect(screen.getByText('home')).toBeTruthy();
  });

  it('shows the audio level only while audio is active', () => {
    const idle = renderInfo();
    expect(screen.queryByText('Audio level')).toBeNull();
    idle.unmount();

    const active = renderInfo({
      state: { ...state, audio: 1, level: 321 },
      audioActive: true,
    });
    expect(screen.getByText('Audio level')).toBeTruthy();
    expect(screen.getByText('321 LSB')).toBeTruthy();
    const vu = active.container.querySelector('.card-vu-meter');
    expect(vu?.querySelectorAll('.segment').length).toBe(10);
    expect(vu?.querySelectorAll('.segment.is-on').length).toBe(10);
  });

  it('shows a relative update age from the shared clock', () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-01-01T00:00:00.000Z'));
    const view = renderInfo({ updatedAt: Date.now() - 12_000 });
    expect(screen.getByText('Updated 12s ago')).toBeTruthy();
    view.unmount();
  });

  it('renders an unknown signal without a tier word', () => {
    const view = renderInfo({
      state: { ...state, link: { ...state.link, rssi: null } },
    });
    expect(view.container.querySelector('.card-network-rssi')?.textContent).toBe('—');
    expect(view.container.querySelector('.card-network-tier')).toBeNull();
    const meter = view.container.querySelector('.card-signal-meter');
    expect(meter?.classList.contains('tone-muted')).toBe(true);
    expect(meter?.querySelectorAll('.segment.is-on').length).toBe(0);
    expect(view.container.querySelector('.card-metric.is-warn')).toBeNull();
  });

  it('renders mini bar trends with an empty baseline', () => {
    const empty = render(
      <MiniBars values={[]} columns={5} label="heap trend" />,
    );
    expect(empty.container.querySelectorAll('.mini-bar.is-empty').length).toBe(5);
    expect(empty.container.querySelector('.mini-bar.is-last')).toBeNull();
    empty.unmount();

    const filled = render(
      <MiniBars values={[10, 20, 30, 40]} columns={4} label="heap trend" />,
    );
    expect(filled.container.querySelectorAll('.mini-bar').length).toBe(4);
    expect(filled.container.querySelector('.mini-bar.is-empty')).toBeNull();
    expect(filled.container.querySelector('.mini-bar.is-last')).toBeTruthy();
    filled.unmount();

    const scaled = render(
      <MiniBars values={[25, 50, 75, 100]} max={100} columns={4} label="heap trend" />,
    );
    expect(
      Array.from(scaled.container.querySelectorAll<HTMLElement>('.mini-bar'), (bar) => bar.style.height),
    ).toEqual(['25%', '50%', '75%', '100%']);
    scaled.unmount();

    const low = render(
      <MiniBars values={[1]} max={100} columns={1} label="heap trend" />,
    );
    expect(low.container.querySelector<HTMLElement>('.mini-bar')?.style.height).toBe('4%');
    low.unmount();
  });
});
