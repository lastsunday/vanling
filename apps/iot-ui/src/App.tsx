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
import { DevicesHome } from './components/DevicesHome';
import { SearchIcon, SidebarIcon, SlidersIcon } from './components/Icons';
import { LanguageSwitch } from './components/LanguageSwitch';
import { MobileNav, SidebarNav } from './components/SidebarNav';
import { ToastHost } from './components/ToastHost';
import { TopbarStatus } from './components/TopbarStatus';
import { deviceStore, useDevices, type DeviceEntry } from './devices';
import { devDeviceAddress, hostOrigin, hostProbeEnabled } from './endpoint';
import { isDeviceId } from './identity';
import { syncSessions } from './hub';
import { parseRemoteWindowHash } from './remoteWindow';
import type { RemoteForm } from './remoteProtocol';
import { useDeviceViewPrefs, useSidebarCollapsed } from './layout';
import type { Hello } from './schemas';

const CommandPalette = lazy(() =>
  import('./components/CommandPalette').then((module) => ({ default: module.CommandPalette })),
);
const AddDeviceModal = lazy(() =>
  import('./components/AddDeviceModal').then((module) => ({ default: module.AddDeviceModal })),
);
const DevicePage = lazy(() =>
  import('./pages/DevicePage').then((module) => ({ default: module.DevicePage })),
);
const KeyGate = lazy(() =>
  import('./pages/KeyGate').then((module) => ({ default: module.KeyGate })),
);
const Setup = lazy(() =>
  import('./pages/Setup').then((module) => ({ default: module.Setup })),
);
const RemoteWindowPage = lazy(() =>
  import('./pages/RemoteWindowPage').then((module) => ({ default: module.RemoteWindowPage })),
);

interface Route {
  id: string | null;
  selection: string;
  remote: RemoteForm | null;
}

export function readRoute(): Route {
  const hash = window.location.hash.replace(/^#\/?/, '');
  const remote = parseRemoteWindowHash(window.location.hash);
  if (remote && isDeviceId(remote.entryId)) {
    return { id: remote.entryId, selection: remote.form, remote: remote.form };
  }
  if (hash.startsWith('device/')) {
    const rest = hash.slice('device/'.length);
    const slash = rest.indexOf('/');
    const idPart = slash >= 0 ? rest.slice(0, slash) : rest;
    const selectionPart = slash >= 0 ? rest.slice(slash + 1) : '';
    try {
      const id = decodeURIComponent(idPart);
      const selection = selectionPart ? decodeURIComponent(selectionPart) : 'overview';
      if (isDeviceId(id)) {
        return { id, selection, remote: null };
      }
    } catch {
      // A malformed or old address route lands on the device list.
    }
  }
  return { id: null, selection: 'overview', remote: null };
}

function useHashRoute(): [Route, (id: string | null, selection?: string) => void] {
  const [route, setRoute] = useState<Route>(readRoute);
  useEffect(() => {
    const onChange = () => setRoute(readRoute());
    window.addEventListener('hashchange', onChange);
    return () => window.removeEventListener('hashchange', onChange);
  }, []);
  const navigate = useCallback((id: string | null, selection = 'overview') => {
    window.location.hash = id
      ? `#/device/${encodeURIComponent(id)}/${encodeURIComponent(selection)}`
      : '#/';
    setRoute({ id, selection, remote: null });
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
  const { prefs, setColumns, setView, setListColumns } = useDeviceViewPrefs();
  const sidebar = useSidebarCollapsed();
  const [addOpen, setAddOpen] = useState(false);
  const [editEntry, setEditEntry] = useState<DeviceEntry | null>(null);
  const [paletteOpen, setPaletteOpen] = useState(false);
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

  const selectedEntry = route.id ? entries.find((entry) => entry.id === route.id) ?? null : null;

  useEffect(() => {
    syncSessions(route.remote ? (selectedEntry ? [selectedEntry] : []) : entries);
  }, [entries, route.remote, selectedEntry]);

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

  if (route.remote) {
    return (
      <Suspense
        fallback={
          <Center mih="100vh" className="landing-bg">
            <Loader />
          </Center>
        }
      >
        <RemoteWindowPage entry={selectedEntry} form={route.remote} />
      </Suspense>
    );
  }

  if (!localChecked) {
    return (
      <Center mih="100vh" className="landing-bg">
        <Loader />
      </Center>
    );
  }

  if (local?.setup) {
    return (
      <Suspense fallback={<Center mih="100vh" className="landing-bg"><Loader /></Center>}>
        <Setup info={local} />
      </Suspense>
    );
  }

  const localAddress = local ? hostOrigin() : null;
  if (local && localAddress && entries.length === 0 && !dismissedGate) {
    return (
      <Suspense fallback={<Center mih="100vh" className="landing-bg"><Loader /></Center>}>
        <KeyGate
          info={local}
          address={localAddress}
          refused={false}
          onAccepted={(key, mac) => {
            const entry = deviceStore.add(localAddress, key, { mac });
            navigate(entry.id, 'overview');
          }}
          onBrowse={() => setDismissedGate(true)}
        />
      </Suspense>
    );
  }

  const selection = selectedEntry ? route.selection : 'overview';
  const openDevice = (entry: DeviceEntry, selection = 'overview') => {
    navigate(entry.id, selection);
    setDrawerOpen(false);
  };
  const removeDevice = (entry: DeviceEntry) => {
    deviceStore.remove(entry.id);
    if (editEntry?.id === entry.id) {
      setEditEntry(null);
    }
    if (route.id === entry.id) {
      navigate(null, 'overview');
    }
  };
  const browseDevices = () => {
    navigate(null, 'overview');
    setDrawerOpen(false);
  };
  const openDeviceList = () => {
    setView('list');
    browseDevices();
  };

  return (
    <AppShell
      header={{ height: 56 }}
      navbar={{
        width: 272,
        breakpoint: 'md',
        collapsed: { mobile: true, desktop: sidebar.collapsed },
      }}
      padding={0}
      className={`deck-shell${sidebar.collapsed ? ' sidebar-collapsed' : ''}`}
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
            <ActionIcon
              variant="subtle"
              color="gray"
              visibleFrom="md"
              onClick={sidebar.toggle}
              aria-label={t(sidebar.collapsed ? 'nav.expandSidebar' : 'nav.collapseSidebar')}
              title={t(sidebar.collapsed ? 'nav.expandSidebar' : 'nav.collapseSidebar')}
              aria-expanded={!sidebar.collapsed}
            >
              <SidebarIcon size={18} />
            </ActionIcon>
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
            <TopbarStatus
              entries={entries}
              onOpenList={openDeviceList}
              onOpenDevice={openDevice}
            />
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
          selectedId={selectedEntry?.id ?? null}
          onSelectDevice={openDevice}
          onAdd={() => setAddOpen(true)}
        />
      </AppShell.Navbar>

      <AppShell.Main className="deck-main">
        <div className="deck-content">
          {selectedEntry ? (
            <Suspense fallback={<Center mih="20vh"><Loader /></Center>}>
              <DevicePage
                key={selectedEntry.id}
                entry={selectedEntry}
                selection={selection}
                onSelect={(next) => navigate(selectedEntry.id, next)}
                onBack={browseDevices}
                onEdit={() => setEditEntry(selectedEntry)}
                onRemove={() => removeDevice(selectedEntry)}
              />
            </Suspense>
          ) : (
            <DevicesHome
              entries={entries}
              prefs={prefs}
              setColumns={setColumns}
              setView={setView}
              setListColumns={setListColumns}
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
          selectedId={selectedEntry?.id ?? null}
          onSelectDevice={openDevice}
          onAdd={() => {
            setDrawerOpen(false);
            setAddOpen(true);
          }}
        />
      </Drawer>

      <MobileNav onDevices={browseDevices} onAdd={() => setAddOpen(true)} active={selectedEntry ? 'device' : 'devices'} />

      {addOpen || editEntry !== null ? (
        <Suspense fallback={null}>
          <AddDeviceModal
            opened
            initial={editEntry}
            defaultAddress={devDeviceAddress() || localAddress || ''}
            onClose={() => {
              setAddOpen(false);
              setEditEntry(null);
            }}
            onSaved={(entry) => {
              if (selectedEntry && editEntry?.id === entry.id) {
                navigate(entry.id, selection);
              }
            }}
          />
        </Suspense>
      ) : null}

      {paletteOpen ? (
        <Suspense fallback={null}>
          <CommandPalette
            entries={entries}
            selectedId={selectedEntry?.id ?? null}
            onNavigate={(id, next) => navigate(id, next)}
            onOpenList={openDeviceList}
            onToggleTheme={toggleTheme}
            onAddDevice={() => setAddOpen(true)}
            onClose={() => setPaletteOpen(false)}
          />
        </Suspense>
      ) : null}

      <ToastHost />
    </AppShell>
  );
}
