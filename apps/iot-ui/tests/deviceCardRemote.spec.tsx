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
  CAP_SCENE_TILES,
  CAP_SEMANTIC,
  CAP_SEMANTIC_DELTA,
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
    caps: CAP_RAW565 | CAP_JPEG | CAP_SEMANTIC | CAP_SEMANTIC_DELTA | CAP_SCENE | CAP_SCENE_TILES,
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

type RemoteForm = 'mirror' | 'semantic' | 'scene';

const REMOTE_LABELS: Record<RemoteForm, string> = {
  mirror: 'Pixel mirror',
  semantic: 'Semantic controls',
  scene: 'Scene render',
};

async function waitForRemoteContent(form: RemoteForm) {
  if (form === 'mirror') {
    await screen.findByTestId('remote-mirror-canvas');
  } else if (form === 'scene') {
    await screen.findByTestId('remote-scene-canvas');
  } else {
    await screen.findByText('Waiting for the first frame…');
  }
}

async function waitForTemporarySection(form: RemoteForm) {
  await waitFor(() =>
    expect(
      document.querySelector(`.card-section-temp[data-section-id="${form}"]`),
    ).toBeTruthy(),
  );
  await waitForRemoteContent(form);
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

describe('device card remote sections', () => {
  it('lists remote views as ordinary section icons only when resolved', () => {
    host.snapshot = openSnapshot({ manifest: withRemoteViews('remote-mirror') });
    const first = renderCard();
    const mirror = screen.getByRole('button', { name: 'Pixel mirror' });
    expect(mirror.closest('.card-section-bar')).toBeTruthy();
    expect(mirror.classList.contains('card-section-icon')).toBe(true);
    expect(mirror.getAttribute('data-section')).toBe('mirror');
    expect(document.querySelector('.device-card-remote-icon')).toBeNull();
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
    const ids = Array.from(
      all.container.querySelectorAll<HTMLButtonElement>(
        '.card-section-bar button[data-section]',
      ),
    )
      .map((button) => button.dataset.section)
      .filter((id) => id === 'mirror' || id === 'semantic' || id === 'scene');
    expect(ids).toEqual(['mirror', 'semantic', 'scene']);
    expect(
      (['mirror', 'semantic', 'scene'] as const).map(
        (form) => screen.getByRole('button', { name: REMOTE_LABELS[form] }).dataset.section,
      ),
    ).toEqual(['mirror', 'semantic', 'scene']);
    all.unmount();

    host.snapshot = openSnapshot({ manifest: manifest });
    renderCard();
    expect(screen.queryByRole('button', { name: 'Pixel mirror' })).toBeNull();

    host.snapshot = openSnapshot({ manifest: { ...manifest, version: 99 } });
    renderCard();
    expect(screen.queryByRole('button', { name: 'Pixel mirror' })).toBeNull();
  });

  it('opens one temporary remote section at a time and closes each channel when switching', async () => {
    renderCard();
    const mirror = screen.getByRole('button', { name: 'Pixel mirror' });
    const semantic = screen.getByRole('button', { name: 'Semantic controls' });
    const scene = screen.getByRole('button', { name: 'Scene render' });

    fireEvent.click(mirror);
    await waitForTemporarySection('mirror');
    expect(mirror.getAttribute('aria-pressed')).toBe('true');
    expect(screen.getByTestId('remote-button-0')).toBeTruthy();
    expect(host.mounted).toEqual([
      { form: 'mirror', capabilities: CAP_RAW565 | CAP_JPEG | CAP_MIRROR_CONFIG },
    ]);
    expect(document.querySelector('.device-card-remote-preview')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Open full page' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Pin Pixel mirror' })).toBeTruthy();

    fireEvent.click(semantic);
    await waitForTemporarySection('semantic');
    expect(host.closed).toEqual(['mirror']);
    expect(mirror.getAttribute('aria-pressed')).toBe('false');
    expect(semantic.getAttribute('aria-pressed')).toBe('true');
    expect(host.mounted.at(-1)?.form).toBe('semantic');
    expect(host.mounted.at(-1)?.capabilities).toBe(CAP_SEMANTIC | CAP_SEMANTIC_DELTA);
    expect(screen.queryByTestId('remote-mirror-canvas')).toBeNull();
    expect(document.querySelectorAll('.card-section-temp')).toHaveLength(1);

    fireEvent.click(semantic);
    await waitFor(() => expect(document.querySelector('.card-section-temp')).toBeNull());
    expect(host.closed).toEqual(['mirror', 'semantic']);
    expect(semantic.getAttribute('aria-pressed')).toBe('false');

    fireEvent.click(scene);
    await waitForTemporarySection('scene');
    expect(host.mounted.at(-1)).toEqual({
      form: 'scene',
      capabilities: CAP_SCENE | CAP_SCENE_TILES,
    });
    expect(scene.getAttribute('aria-pressed')).toBe('true');
    expect(document.querySelectorAll('.card-section-temp')).toHaveLength(1);
  });

  it('pins remote views into the shared drag, collapse, reorder and unpin flow', async () => {
    renderCard();
    fireEvent.click(screen.getByRole('button', { name: 'Pixel mirror' }));
    await waitForTemporarySection('mirror');
    fireEvent.click(screen.getByRole('button', { name: 'Pin Pixel mirror' }));
    await waitForRemoteContent('mirror');
    const pinned = document.querySelector<HTMLElement>(
      '.card-section-pinned[data-section-id="mirror"]',
    );
    expect(pinned).toBeTruthy();
    const drag = pinned?.querySelector<HTMLButtonElement>('.card-section-drag');
    expect(drag?.getAttribute('draggable')).toBe('true');
    expect(drag?.getAttribute('aria-label')).toBe('Drag Pixel mirror to reorder');
    expect(
      Array.from(pinned?.querySelectorAll<HTMLButtonElement>('.card-section-head-actions button') ?? [])
        .map((button) => button.getAttribute('aria-label')),
    ).toEqual([
      'Collapse Pixel mirror',
      'Move Pixel mirror up',
      'Move Pixel mirror down',
      'Unpin Pixel mirror',
    ]);

    fireEvent.click(screen.getByRole('button', { name: 'Semantic controls' }));
    await waitForTemporarySection('semantic');
    fireEvent.click(screen.getByRole('button', { name: 'Pin Semantic controls' }));
    await waitForRemoteContent('semantic');
    expect(
      Array.from(document.querySelectorAll<HTMLElement>('.card-section-pinned')).map(
        (section) => section.dataset.sectionId,
      ),
    ).toEqual(['basic-info', 'mirror', 'semantic']);

    fireEvent.click(screen.getByRole('button', { name: 'Move Semantic controls up' }));
    expect(
      Array.from(document.querySelectorAll<HTMLElement>('.card-section-pinned')).map(
        (section) => section.dataset.sectionId,
      ),
    ).toEqual(['basic-info', 'semantic', 'mirror']);

    fireEvent.click(screen.getByRole('button', { name: 'Collapse Pixel mirror' }));
    expect(host.closed).toContain('mirror');
    expect(screen.queryByTestId('remote-mirror-canvas')).toBeNull();
    expect(screen.getByRole('button', { name: 'Expand Pixel mirror' })).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Expand Pixel mirror' }));
    await waitForRemoteContent('mirror');
    expect(screen.getByTestId('remote-mirror-canvas')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Unpin Pixel mirror' }));
    expect(
      document.querySelector('.card-section-pinned[data-section-id="mirror"]'),
    ).toBeNull();
    expect(host.closed).toContain('mirror');
  });

  it('releases held physical buttons when the remote section unmounts', async () => {
    const channel = makeChannel();
    host.channel = channel;
    renderCard();
    fireEvent.click(screen.getByRole('button', { name: 'Pixel mirror' }));
    await waitForTemporarySection('mirror');
    const boot = screen.getByTestId('remote-button-0');
    fireEvent.pointerDown(boot, { pointerId: 1 });
    expect(channel.sendButton).toHaveBeenLastCalledWith(0, 'down');
    fireEvent.click(screen.getByRole('button', { name: 'Pixel mirror' }));
    await waitFor(() => expect(document.querySelector('.card-section-temp')).toBeNull());
    expect(channel.sendButton).toHaveBeenLastCalledWith(0, 'up');
    expect(host.closed).toEqual(['mirror']);
  });

  it('hides the remote sections with the section area and reveals them again from the icon', async () => {
    renderCard();
    fireEvent.click(screen.getByRole('button', { name: 'Pixel mirror' }));
    await waitForTemporarySection('mirror');
    fireEvent.click(screen.getByRole('button', { name: 'Hide all sections' }));
    expect(document.querySelector('.card-section-temp')).toBeNull();
    expect(document.querySelector('.card-section-pinned[data-section-id="mirror"]')).toBeNull();
    expect(host.closed).toContain('mirror');
    expect(screen.getByRole('button', { name: 'Show all sections' })).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Pixel mirror' }));
    await waitForTemporarySection('mirror');
    expect(screen.getByRole('button', { name: 'Hide all sections' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Pixel mirror' }).getAttribute('aria-pressed')).toBe(
      'true',
    );
  });
});
