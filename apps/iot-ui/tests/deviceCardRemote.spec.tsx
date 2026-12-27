import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MantineProvider } from '@mantine/core';
import { DeviceCard } from '../src/components/DeviceCard';
import type { DeviceSnapshot } from '../src/session';
import type { RemoteChannel, RemoteChannelOptions } from '../src/remoteChannel';
import {
  CAP_JPEG,
  CAP_MIRROR_CONFIG,
  CAP_RAW565,
  CAP_SCENE,
  CAP_SEMANTIC,
  generationsOf,
} from '../src/remoteProtocol';
import type { Manifest } from '../src/schemas';
import { DeviceHistory } from '../src/ring';
import { info, makeEntry, manifest, state } from './fixtures';

const host = vi.hoisted(() => ({
  snapshot: null as unknown,
  mounted: [] as Array<{ form: string; capabilities: number }>,
  closed: [] as string[],
  channel: null as RemoteChannel | null,
  session: {
    history: {},
    setFields: vi.fn(),
    clearFields: vi.fn(),
    sendAction: vi.fn(() => true),
    disconnect: vi.fn(),
    reconnect: vi.fn(),
    authorize: vi.fn(),
  },
  controller: {
    stopTask: vi.fn(),
    stopFile: vi.fn(),
    stopAllTasks: vi.fn(() => 'stopped'),
  },
}));

vi.mock('../src/hub', () => ({
  sessionFor: () => host.session,
}));

vi.mock('../src/session', () => ({
  useDeviceSnapshot: () => host.snapshot,
}));

vi.mock('../src/mediaController', () => ({
  activeMediaTasks: () => [],
  mediaActiveTasks: () => [],
  useMediaController: () => host.controller,
  useMediaSnapshot: () => ({ revision: 0 }),
}));

vi.mock('../src/components/DeviceControls', () => ({
  reportFeedback: vi.fn(),
}));

vi.mock('../src/sceneWasm', () => ({
  SceneRenderer: class {},
}));

vi.mock('../src/remoteChannel', async () => {
  const { useEffect } = await import('react');
  return {
    useRemoteChannel: (options: RemoteChannelOptions) => {
      useEffect(() => {
        host.mounted.push({ form: options.form, capabilities: options.capabilities });
        return () => {
          host.closed.push(options.form);
        };
      }, [options.form, options.capabilities]);
      return host.channel;
    },
  };
});

const entry = makeEntry({ addresses: ['http://192.168.1.20'], addedAt: 1 });
const gens = generationsOf(0, 1, 2, 3, 4);

function withRemoteViews(...types: Array<'remote-mirror' | 'remote-semantic' | 'remote-scene'>): Manifest {
  return {
    ...manifest,
    modules: [
      ...manifest.modules,
      ...types.map((type) => ({
        type,
        instance: 0,
        version: '1.0',
        fields: ['screen'],
        groups: [],
        actions: [],
        assets: [],
      })),
    ],
  };
}

function openSnapshot(overrides: Partial<DeviceSnapshot> = {}): DeviceSnapshot {
  return {
    status: 'open',
    device: info,
    manifest: withRemoteViews('remote-mirror', 'remote-semantic', 'remote-scene'),
    state,
    error: null,
    revision: 1,
    updatedAt: Date.now(),
    localPermission: null,
    serverPauseUntil: null,
    ...overrides,
  };
}

function makeChannel(): RemoteChannel {
  return {
    status: 'live',
    error: null,
    generations: gens,
    caps: CAP_RAW565 | CAP_JPEG | CAP_SEMANTIC | CAP_SCENE,
    session: 1,
    buttons: [{ id: 0, label: 'Boot' }],
    mirrorConfig: null,
    reconnect: vi.fn(),
    detach: vi.fn(),
    sendPointer: vi.fn(() => true),
    sendButton: vi.fn(() => true),
    sendFocus: vi.fn(() => true),
    sendIme: vi.fn(() => true),
    sendSemanticOp: vi.fn(() => true),
    sendCaps: vi.fn(() => true),
  };
}

function renderCard(onOpen = vi.fn()) {
  return Object.assign(
    render(
      <MantineProvider env="test">
        <DeviceCard
          entry={entry}
          index={0}
          total={1}
          dragging={false}
          dropTarget={false}
          onOpen={onOpen}
          onEdit={vi.fn()}
          onRemove={vi.fn()}
          onMove={vi.fn()}
          onDragStart={vi.fn()}
          onDragEnd={vi.fn()}
          onDragOver={vi.fn()}
          onDrop={vi.fn()}
        />
      </MantineProvider>,
    ),
    { onOpen },
  );
}

async function waitForPreview(form: 'mirror' | 'semantic' | 'scene') {
  await waitFor(() =>
    expect(
      document.querySelector('.device-card-remote-preview')?.getAttribute('data-remote-view'),
    ).toBe(form),
  );
  if (form === 'mirror') {
    await screen.findByTestId('remote-mirror-canvas');
  } else if (form === 'scene') {
    await screen.findByTestId('remote-scene-canvas');
  } else {
    await screen.findByText('Waiting for the first frame…');
  }
}

beforeEach(async () => {
  await import('../src/i18n');
  localStorage.clear();
  localStorage.setItem('vanling.lang', 'en');
  host.snapshot = openSnapshot();
  host.mounted = [];
  host.closed = [];
  host.session.history = new DeviceHistory();
  host.channel = makeChannel();
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe('device card remote previews', () => {
  it('shows icons only for resolved remote views with accessible labels', () => {
    host.snapshot = openSnapshot({ manifest: withRemoteViews('remote-mirror') });
    const first = renderCard();
    const mirror = screen.getByRole('button', { name: 'Pixel mirror' });
    expect(mirror.closest('.card-section-bar')).toBeTruthy();
    expect(mirror.classList.contains('card-section-icon')).toBe(true);
    expect(document.querySelectorAll('.device-card-remote-icon')).toHaveLength(1);
    expect(screen.queryByRole('button', { name: 'Semantic controls' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Scene render' })).toBeNull();
    first.unmount();

    host.snapshot = openSnapshot({ state: null });
    const noState = renderCard();
    expect(screen.queryByRole('button', { name: 'Pixel mirror' })).toBeNull();
    expect(document.querySelector('.card-section-bar')).toBeNull();
    noState.unmount();

    host.snapshot = openSnapshot();
    const all = renderCard();
    const buttons = [...all.container.querySelectorAll('.device-card-remote-icon')];
    expect(buttons.map((button) => button.getAttribute('aria-label'))).toEqual([
      'Pixel mirror',
      'Semantic controls',
      'Scene render',
    ]);
    expect(buttons.every((button) => button.closest('.card-section-bar'))).toBe(true);
    expect(buttons.every((button) => button.classList.contains('card-section-icon'))).toBe(true);
    all.unmount();

    host.snapshot = openSnapshot({ manifest: manifest });
    renderCard();
    expect(screen.queryByRole('button', { name: 'Pixel mirror' })).toBeNull();

    host.snapshot = openSnapshot({ manifest: { ...manifest, version: 99 } });
    renderCard();
    expect(screen.queryByRole('button', { name: 'Pixel mirror' })).toBeNull();
  });

  it('expands one preview at a time and closes each channel when switching or collapsing', async () => {
    renderCard();
    const mirror = screen.getByRole('button', { name: 'Pixel mirror' });
    const semantic = screen.getByRole('button', { name: 'Semantic controls' });
    const scene = screen.getByRole('button', { name: 'Scene render' });

    fireEvent.click(mirror);
    await waitForPreview('mirror');
    expect(mirror.getAttribute('aria-expanded')).toBe('true');
    expect(
      document.querySelector('.device-card-remote-preview')?.previousElementSibling?.classList.contains(
        'card-section-bar',
      ),
    ).toBe(true);
    expect(screen.getByTestId('remote-button-0')).toBeTruthy();
    expect(host.mounted).toEqual([
      { form: 'mirror', capabilities: CAP_RAW565 | CAP_JPEG | CAP_MIRROR_CONFIG },
    ]);
    expect(document.querySelectorAll('.device-card-remote-preview')).toHaveLength(1);

    fireEvent.click(semantic);
    await waitForPreview('semantic');
    expect(host.closed).toEqual(['mirror']);
    expect(mirror.getAttribute('aria-expanded')).toBe('false');
    expect(semantic.getAttribute('aria-expanded')).toBe('true');
    expect(host.mounted.at(-1)?.form).toBe('semantic');
    expect(host.mounted.at(-1)?.capabilities).toBe(CAP_SEMANTIC);
    expect(screen.queryByTestId('remote-mirror-canvas')).toBeNull();
    expect(document.querySelectorAll('.device-card-remote-preview')).toHaveLength(1);

    fireEvent.click(semantic);
    expect(document.querySelector('.device-card-remote-preview')).toBeNull();
    expect(host.closed).toEqual(['mirror', 'semantic']);
    expect(semantic.getAttribute('aria-expanded')).toBe('false');

    fireEvent.click(scene);
    await waitForPreview('scene');
    expect(host.mounted.at(-1)).toEqual({ form: 'scene', capabilities: CAP_SCENE });
    expect(scene.getAttribute('aria-expanded')).toBe('true');
    expect(document.querySelectorAll('.device-card-remote-preview')).toHaveLength(1);

    fireEvent.click(screen.getByRole('button', { name: 'Close preview' }));
    expect(document.querySelector('.device-card-remote-preview')).toBeNull();
    expect(host.closed).toEqual(['mirror', 'semantic', 'scene']);
  });

  it('releases held physical buttons on collapse and opens the full page route for each form', async () => {
    const channel = makeChannel();
    host.channel = channel;
    const view = renderCard();
    const labels: Record<string, string> = {
      mirror: 'Pixel mirror',
      semantic: 'Semantic controls',
      scene: 'Scene render',
    };
    for (const form of ['mirror', 'semantic', 'scene'] as const) {
      fireEvent.click(screen.getByRole('button', { name: labels[form] }));
      await waitForPreview(form);
      const boot = screen.getByTestId('remote-button-0');
      fireEvent.pointerDown(boot, { pointerId: 1 });
      expect(channel.sendButton).toHaveBeenLastCalledWith(0, 'down');
      fireEvent.click(screen.getByRole('button', { name: 'Open full page' }));
      expect(view.onOpen).toHaveBeenLastCalledWith(form);
      fireEvent.click(screen.getByRole('button', { name: 'Close preview' }));
      expect(channel.sendButton).toHaveBeenLastCalledWith(0, 'up');
      expect((channel.sendButton as ReturnType<typeof vi.fn>).mock.calls.at(-1)).toEqual([
        0,
        'up',
      ]);
    }
    expect(view.onOpen).toHaveBeenCalledTimes(3);
  });

  it('hides the preview with the section area and reveals it again from a remote icon', async () => {
    renderCard();
    fireEvent.click(screen.getByRole('button', { name: 'Pixel mirror' }));
    await waitForPreview('mirror');
    fireEvent.click(screen.getByRole('button', { name: 'Hide all sections' }));
    expect(document.querySelector('.device-card-remote-preview')).toBeNull();
    expect(host.closed).toContain('mirror');
    expect(screen.getByRole('button', { name: 'Pixel mirror' }).getAttribute('aria-expanded')).toBe(
      'false',
    );
    expect(screen.getByRole('button', { name: 'Show all sections' })).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Pixel mirror' }));
    await waitForPreview('mirror');
    expect(screen.getByRole('button', { name: 'Hide all sections' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Pixel mirror' }).getAttribute('aria-expanded')).toBe(
      'true',
    );
  });
});
