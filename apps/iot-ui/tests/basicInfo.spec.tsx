import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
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
import { BACKED, type DeviceInfo, type DeviceState } from '../src/schemas';
import { info, state } from './fixtures';

function renderInfo(overrides?: {
  info?: DeviceInfo;
  state?: DeviceState;
  updatedAt?: number;
  audioActive?: boolean;
  onOpenAttitude?: () => void;
}) {
  return render(
    <MantineProvider env="test">
      <BasicInfo
        info={overrides?.info ?? info}
        state={overrides?.state ?? state}
        updatedAt={overrides?.updatedAt ?? Date.now()}
        audioActive={overrides?.audioActive ?? false}
        onOpenAttitude={overrides?.onOpenAttitude}
      />
    </MantineProvider>,
  );
}

beforeEach(async () => {
  await import('../src/i18n');
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

describe('basic info helpers', () => {
  it('classifies signal tiers', () => {
    expect(signalTier(null)).toBe('unknown');
    expect(signalTier(-55)).toBe('good');
    expect(signalTier(-60)).toBe('good');
    expect(signalTier(-61)).toBe('fair');
    expect(signalTier(-75)).toBe('fair');
    expect(signalTier(-76)).toBe('poor');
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
    expect(ageOf(now, now - 1_000)).toEqual({ unit: 'now', value: 0 });
    expect(ageOf(now, now - 12_000)).toEqual({ unit: 'seconds', value: 12 });
    expect(ageOf(now, now - 120_000)).toEqual({ unit: 'minutes', value: 2 });
    expect(ageOf(now, now - 7_200_000)).toEqual({ unit: 'hours', value: 2 });
    expect(ageOf(now, now + 5_000)).toEqual({ unit: 'now', value: 0 });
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
  it('shows the page, uptime, network line, health tiles and bottom-left capabilities', () => {
    const view = renderInfo();
    expect(screen.getByText('Page')).toBeTruthy();
    expect(screen.getByText('home')).toBeTruthy();
    const now = view.container.querySelector('.card-now');
    expect(now?.textContent).toContain('1s');
    expect(now?.textContent).not.toContain('Screen');
    expect(now?.textContent).not.toContain('Network');
    const capabilities = view.container.querySelector('.card-capabilities');
    expect(capabilities?.textContent).toContain('Screen');
    expect(capabilities?.textContent).toContain('Network');
    expect(
      capabilities!.compareDocumentPosition(view.container.querySelector('.card-metrics')!) &
        Node.DOCUMENT_POSITION_PRECEDING,
    ).toBeGreaterThan(0);
    const network = view.container.querySelector('.card-network');
    expect(network?.textContent).toContain('Network');
    expect(network?.textContent).toContain('lab');
    expect(network?.textContent).toContain('connected');
    expect(network?.textContent).toContain('-55 dBm');
    expect(network?.textContent).toContain('Good');
    expect(network?.querySelectorAll('.card-signal-meter .segment.is-on').length).toBe(4);
    const values = Array.from(view.container.querySelectorAll('.metric-value'), (node) => node.textContent);
    expect(values).toEqual(['1 KiB / 2 KiB', '1', '3', '0']);
    expect(screen.getByText('HTTP requests')).toBeTruthy();
    expect(screen.getByText('Action count')).toBeTruthy();
    expect(screen.getByText('Dropped intents')).toBeTruthy();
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
  });

  it('shows HTTP requests and actions separately from a dropped-intent warning', () => {
    const view = renderInfo({
      state: { ...state, dropped: 3, health: { ...state.health, served: 42, actions: 7 } },
    });
    expect(screen.getByText('42')).toBeTruthy();
    expect(screen.getByText('7')).toBeTruthy();
    const dropped = screen.getByText('3');
    const tile = dropped.closest('.card-metric');
    expect(tile?.classList.contains('is-warn')).toBe(true);
    expect(tile?.textContent).toContain('Dropped intents');
    expect(view.container.querySelectorAll('.metric-value').length).toBe(4);
  });

  it('places the compact attitude model at the bottom-right of the basic info footer', () => {
    const view = renderInfo({ onOpenAttitude: () => {} });
    const foot = view.container.querySelector('.card-basic-foot');
    expect(foot?.querySelector('.card-capabilities')).toBeTruthy();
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
    expect(view.container.querySelector('.card-basic-foot .card-capabilities')).toBeTruthy();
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
  });
});
