import { lazy, Suspense, useCallback, useEffect, useState } from 'react';
import {
  ActionIcon,
  AppShell,
  Burger,
  Center,
  Drawer,
  Group,
  Loader,
  Popover,
  SegmentedControl,
  Stack,
  Text,
} from '@mantine/core';
import { useMantineColorScheme } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { hello as fetchHello } from './api';
import { AddDeviceModal } from './components/AddDeviceModal';
import { DeviceCard, DevicesView } from './components/DeviceCard';
import { SearchIcon, SlidersIcon } from './components/Icons';
import { LanguageSwitch } from './components/LanguageSwitch';
import { MobileNav, SidebarNav } from './components/SidebarNav';
import { ToastHost } from './components/ToastHost';
import { TopbarStatus } from './components/TopbarStatus';
import { deviceStore, getLegacyKey, normalizeKey, useDevices, validKey, type DeviceEntry } from './devices';
import { devDeviceAddress, hostOrigin, hostProbeEnabled } from './endpoint';
import { syncSessions } from './hub';
import { DevicePage } from './pages/DevicePage';
import { KeyGate } from './pages/KeyGate';
import { Setup } from './pages/Setup';
import type { Hello } from './schemas';

const CommandPalette = lazy(() =>
  import('./components/CommandPalette').then((module) => ({ default: module.CommandPalette })),
);
const DeviceMatrix = lazy(() =>
  import('./components/DeviceMatrix').then((module) => ({ default: module.DeviceMatrix })),
);

interface Route {
  address: string | null;
  selection: string;
}

function readRoute(): Route {
  const hash = window.location.hash.replace(/^#\/?/, '');
  if (hash.startsWith('device/')) {
    const rest = hash.slice('device/'.length);
    const slash = rest.indexOf('/');
    const addressPart = slash >= 0 ? rest.slice(0, slash) : rest;
    const selectionPart = slash >= 0 ? rest.slice(slash + 1) : '';
    try {
      const address = decodeURIComponent(addressPart);
      const selection = selectionPart ? decodeURIComponent(selectionPart) : 'overview';
      if (address) {
        return { address, selection };
      }
    } catch {
      // A malformed hash lands on the device list.
    }
  }
  return { address: null, selection: 'overview' };
}

function useHashRoute(): [Route, (address: string | null, selection?: string) => void] {
  const [route, setRoute] = useState<Route>(readRoute);
  useEffect(() => {
    const onChange = () => setRoute(readRoute());
    window.addEventListener('hashchange', onChange);
    return () => window.removeEventListener('hashchange', onChange);
  }, []);
  const navigate = useCallback((address: string | null, selection = 'overview') => {
    window.location.hash = address
      ? `#/device/${encodeURIComponent(address)}/${encodeURIComponent(selection)}`
      : '#/';
    setRoute({ address, selection });
  }, []);
  return [route, navigate];
}

export const PALETTES = ['graphite', 'catppuccin', 'nord', 'isa101', 'unifi'] as const;
export type Palette = (typeof PALETTES)[number];
const PALETTE_KEY = 'vanling.palette';

function storedPalette(): Palette {
  try {
    const stored = localStorage.getItem(PALETTE_KEY);
    return PALETTES.includes(stored as Palette) ? (stored as Palette) : 'graphite';
  } catch {
    return 'graphite';
  }
}

function searchShortcut(): string {
  return /Mac|iPhone|iPad/.test(navigator.platform) ? '⌘K' : 'Ctrl K';
}

export function App() {
  const { t } = useTranslation();
  const [local, setLocal] = useState<Hello | null>(null);
  const [localChecked, setLocalChecked] = useState(() => !hostProbeEnabled());
  const entries = useDevices();
  const [dismissedGate, setDismissedGate] = useState(false);
  const [route, navigate] = useHashRoute();
  const [addOpen, setAddOpen] = useState(false);
  const [editEntry, setEditEntry] = useState<DeviceEntry | null>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [matrixOpen, setMatrixOpen] = useState(false);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [palette, setPalette] = useState<Palette>(storedPalette);
  const { colorScheme, setColorScheme } = useMantineColorScheme();
  const dark = colorScheme !== 'light';

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key.toLowerCase() !== 'k' || !(event.metaKey || event.ctrlKey)) {
        return;
      }
      event.preventDefault();
      setPaletteOpen((open) => !open);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  useEffect(() => {
    document.documentElement.dataset.deckTheme = palette;
    try {
      localStorage.setItem(PALETTE_KEY, palette);
    } catch {
      // Storage can be unavailable; the palette still applies to this page.
    }
  }, [palette]);

  useEffect(() => {
    if (!hostProbeEnabled()) {
      return;
    }
    let cancelled = false;
    const timeout = window.setTimeout(() => {
      if (!cancelled) {
        setLocalChecked(true);
      }
    }, 1_500);
    fetchHello()
      .then((info) => {
        if (cancelled) {
          return;
        }
        window.clearTimeout(timeout);
        if (!info.setup) {
          const origin = hostOrigin();
          const legacy = getLegacyKey();
          const normalized = legacy ? normalizeKey(legacy) : '';
          if (origin && normalized && validKey(normalized)) {
            deviceStore.add(origin, normalized);
          }
        }
        setLocal(info);
        setLocalChecked(true);
      })
      .catch(() => {
        window.clearTimeout(timeout);
        if (!cancelled) {
          setLocalChecked(true);
        }
      });
    return () => {
      cancelled = true;
      window.clearTimeout(timeout);
    };
  }, []);

  useEffect(() => {
    syncSessions(entries);
  }, [entries]);

  useEffect(() => {
    const stored = localStorage.getItem('vanling.theme');
    if (stored === 'light' || stored === 'dark') {
      setColorScheme(stored);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const setScheme = (next: 'light' | 'dark') => {
    setColorScheme(next);
    try {
      localStorage.setItem('vanling.theme', next);
    } catch {
      // Storage is optional.
    }
  };
  const toggleTheme = () => setScheme(dark ? 'light' : 'dark');

  if (!localChecked) {
    return (
      <Center mih="100vh" className="landing-bg">
        <Loader />
      </Center>
    );
  }

  if (local?.setup) {
    return <Setup info={local} />;
  }

  const localAddress = local ? hostOrigin() : null;
  if (local && localAddress && entries.length === 0 && !dismissedGate) {
    return (
      <KeyGate
        info={local}
        address={localAddress}
        refused={false}
        onAccepted={(key) => {
          const entry = deviceStore.add(localAddress, key);
          navigate(entry.address, 'overview');
        }}
        onBrowse={() => setDismissedGate(true)}
      />
    );
  }

  const selectedEntry = route.address ? entries.find((entry) => entry.address === route.address) ?? null : null;
  const selection = selectedEntry ? route.selection : 'overview';
  const openDevice = (entry: DeviceEntry, selection = 'overview') => {
    navigate(entry.address, selection);
    setDrawerOpen(false);
  };
  const removeDevice = (entry: DeviceEntry) => {
    deviceStore.remove(entry.address);
    if (editEntry?.address === entry.address) {
      setEditEntry(null);
    }
    if (route.address === entry.address) {
      navigate(null, 'overview');
    }
  };
  const browseDevices = () => {
    navigate(null, 'overview');
    setDrawerOpen(false);
  };
  const openModules = () => setDrawerOpen(true);

  return (
    <AppShell
      header={{ height: 56 }}
      navbar={{ width: 272, breakpoint: 'md', collapsed: { mobile: true } }}
      padding={0}
      className="deck-shell"
    >
      <AppShell.Header className="topbar">
        <Group h="100%" px="sm" justify="space-between" wrap="nowrap">
          <Group gap="xs" wrap="nowrap">
            <Burger
              opened={drawerOpen}
              onClick={() => setDrawerOpen((open) => !open)}
              hiddenFrom="md"
              size="sm"
              aria-label={t('nav.menu')}
            />
            <button type="button" className="brand" onClick={browseDevices}>
              <span className="brand-mark" aria-hidden>
                ◆
              </span>
              <span className="brand-copy">
                <strong>{t('app.name')}</strong>
                <small>{t('app.controlCenter')}</small>
              </span>
            </button>
          </Group>
          <Group gap="xs" wrap="nowrap" className="topbar-actions">
            <button
              type="button"
              className="topbar-search"
              onClick={() => setPaletteOpen(true)}
              aria-label={t('nav.search')}
              title={t('palette.placeholder')}
            >
              <SearchIcon size={15} />
              <span className="topbar-search-label">{t('palette.placeholder')}</span>
              <kbd className="topbar-kbd">{searchShortcut()}</kbd>
            </button>
            <TopbarStatus entries={entries} onOpen={() => setMatrixOpen(true)} />
            <Popover position="bottom-end" offset={6} width={260} shadow="md" withinPortal>
              <Popover.Target>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  aria-label={t('settings.title')}
                  title={t('settings.title')}
                >
                  <SlidersIcon size={18} />
                </ActionIcon>
              </Popover.Target>
              <Popover.Dropdown className="card-popover settings-popover">
                <Stack gap="sm">
                  <div>
                    <Text size="xs" c="dimmed" className="eyebrow">
                      {t('settings.appearance')}
                    </Text>
                    <SegmentedControl
                      mt={4}
                      fullWidth
                      size="xs"
                      value={dark ? 'dark' : 'light'}
                      onChange={(value) => setScheme(value === 'light' ? 'light' : 'dark')}
                      data={[
                        { label: t('settings.dark'), value: 'dark' },
                        { label: t('settings.light'), value: 'light' },
                      ]}
                    />
                  </div>
                  <div>
                    <Text size="xs" c="dimmed" className="eyebrow">
                      {t('settings.palette')}
                    </Text>
                    <div
                      className="settings-palettes"
                      role="group"
                      aria-label={t('settings.palette')}
                    >
                      {PALETTES.map((name) => (
                        <button
                          type="button"
                          key={name}
                          className={`settings-option${palette === name ? ' active' : ''}`}
                          aria-pressed={palette === name}
                          onClick={() => setPalette(name)}
                        >
                          {t(`themes.${name}`)}
                        </button>
                      ))}
                    </div>
                  </div>
                  <div>
                    <Text size="xs" c="dimmed" className="eyebrow">
                      {t('settings.language')}
                    </Text>
                    <div className="settings-language">
                      <LanguageSwitch size="xs" fullWidth />
                    </div>
                  </div>
                </Stack>
              </Popover.Dropdown>
            </Popover>
          </Group>
        </Group>
      </AppShell.Header>

      <AppShell.Navbar className="sidebar-shell">
        <SidebarNav
          entries={entries}
          selectedAddress={selectedEntry?.address ?? null}
          selection={selection}
          onSelectDevice={openDevice}
          onSelectSelection={(next) => selectedEntry && navigate(selectedEntry.address, next)}
          onAdd={() => setAddOpen(true)}
        />
      </AppShell.Navbar>

      <AppShell.Main className="deck-main">
        <div className="deck-content">
          {selectedEntry ? (
            <DevicePage
              key={selectedEntry.address}
              entry={selectedEntry}
              selection={selection}
              onSelect={(next) => navigate(selectedEntry.address, next)}
              onBack={browseDevices}
              onEdit={() => setEditEntry(selectedEntry)}
              onRemove={() => removeDevice(selectedEntry)}
            />
          ) : (
            <DevicesView
              entries={entries}
              onOpen={openDevice}
              onAdd={() => setAddOpen(true)}
              onEdit={(entry) => setEditEntry(entry)}
              onRemove={removeDevice}
            />
          )}
        </div>
      </AppShell.Main>

      <Drawer
        opened={drawerOpen}
        onClose={() => setDrawerOpen(false)}
        position="left"
        size={300}
        title={
          <span className="brand compact">
            <span className="brand-mark" aria-hidden>
              ◆
            </span>
            <strong>{t('app.name')}</strong>
          </span>
        }
        className="deck-drawer"
      >
        <SidebarNav
          entries={entries}
          selectedAddress={selectedEntry?.address ?? null}
          selection={selection}
          onSelectDevice={openDevice}
          onSelectSelection={(next) => {
            setDrawerOpen(false);
            if (selectedEntry) {
              navigate(selectedEntry.address, next);
            }
          }}
          onAdd={() => {
            setDrawerOpen(false);
            setAddOpen(true);
          }}
        />
      </Drawer>

      <MobileNav onDevices={browseDevices} onModules={openModules} onAdd={() => setAddOpen(true)} active={selectedEntry ? 'device' : 'devices'} />

      <AddDeviceModal
        opened={addOpen || editEntry !== null}
        initial={editEntry}
        defaultAddress={devDeviceAddress() || localAddress || ''}
        onClose={() => {
          setAddOpen(false);
          setEditEntry(null);
        }}
        onSaved={(entry) => {
          if (selectedEntry && editEntry?.address === entry.address) {
            navigate(entry.address, selection);
          }
        }}
      />

      {paletteOpen ? (
        <Suspense fallback={null}>
          <CommandPalette
            entries={entries}
            selectedAddress={selectedEntry?.address ?? null}
            onNavigate={(address, next) => navigate(address, next)}
            onOpenMatrix={() => setMatrixOpen(true)}
            onToggleTheme={toggleTheme}
            onAddDevice={() => setAddOpen(true)}
            onClose={() => setPaletteOpen(false)}
          />
        </Suspense>
      ) : null}

      <ToastHost />

      {matrixOpen ? (
        <Suspense fallback={null}>
          <DeviceMatrix
            entries={entries}
            onClose={() => setMatrixOpen(false)}
            onEdit={(entry) => setEditEntry(entry)}
            onRemove={removeDevice}
          />
        </Suspense>
      ) : null}
    </AppShell>
  );
}

export { DeviceCard };
