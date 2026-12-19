import { ActionIcon, Badge, Button, Divider, Group, NavLink, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { sessionFor } from '../hub';
import {
  consoleViews,
  groupViews,
  normalizeSelection,
  resolveManifest,
  type ResolvedManifest,
  type View,
} from '../manifest';
import { useDeviceSnapshot } from '../session';
import { DevicesIcon, GridIcon, MotionIcon, PlusIcon, SignalIcon } from './Icons';
import { LanguageSwitch } from './LanguageSwitch';

function ViewIcon({ view, size = 16 }: { view: View; size?: number }) {
  if (view === 'overview') {
    return <GridIcon size={size} />;
  }
  if (view === 'network') {
    return <SignalIcon size={size} />;
  }
  if (view === 'system') {
    return <DevicesIcon size={size} />;
  }
  return <MotionIcon size={size} />;
}

function hostOf(address: string): string {
  try {
    return new URL(address).host;
  } catch {
    return address;
  }
}

function DeviceNavItem({
  entry,
  active,
  onSelect,
}: {
  entry: DeviceEntry;
  active: boolean;
  onSelect: () => void;
}) {
  const { t } = useTranslation();
  const snapshot = useDeviceSnapshot(sessionFor(entry));
  const title = entry.label || snapshot.device?.name || hostOf(entry.address);
  return (
    <NavLink
      component="button"
      type="button"
      active={active}
      onClick={onSelect}
      label={title}
      description={
        <span className="nav-device-desc">
          <span className={`status-dot status-${snapshot.status}`} />
          <span className="mono">{hostOf(entry.address)}</span>
        </span>
      }
      leftSection={<span className={`status-beacon status-${snapshot.status}`} aria-label={t(`connection.${snapshot.status}`)} />}
      className="side-navlink"
    />
  );
}

export function SidebarNav({
  entries,
  selectedAddress,
  selection,
  onSelectDevice,
  onSelectSelection,
  onAdd,
}: {
  entries: readonly DeviceEntry[];
  selectedAddress: string | null;
  selection: string;
  onSelectDevice: (entry: DeviceEntry) => void;
  onSelectSelection: (selection: string) => void;
  onAdd: () => void;
}) {
  const { t } = useTranslation();
  const selected = entries.find((entry) => entry.address === selectedAddress) ?? null;
  return (
    <Stack gap="sm" className="sidebar-nav">
      <div>
        <Group justify="space-between" mb={4}>
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('nav.devices')}
          </Text>
          <ActionIcon size="sm" variant="subtle" color="teal" onClick={onAdd} aria-label={t('device.add')}>
            <PlusIcon size={15} />
          </ActionIcon>
        </Group>
        <Stack gap={2}>
          {entries.map((entry) => (
            <DeviceNavItem
              key={entry.address}
              entry={entry}
              active={entry.address === selectedAddress}
              onSelect={() => onSelectDevice(entry)}
            />
          ))}
          {entries.length === 0 ? (
            <Text size="xs" c="dimmed">
              {t('device.emptyShort')}
            </Text>
          ) : null}
        </Stack>
      </div>
      <Divider color="var(--deck-line)" />
      {selected ? (
        <DeviceModules
          entry={selected}
          selection={selection}
          onSelectSelection={onSelectSelection}
        />
      ) : (
        <Text size="xs" c="dimmed" className="sidebar-hint">
          {t('nav.selectDeviceHint')}
        </Text>
      )}
      <div className="sidebar-footer">
        <Group justify="space-between">
          <Text size="xs" c="dimmed">
            {t('nav.language')}
          </Text>
          <LanguageSwitch />
        </Group>
        {entries.length === 0 ? (
          <Button size="xs" variant="light" leftSection={<PlusIcon size={14} />} onClick={onAdd} fullWidth>
            {t('device.add')}
          </Button>
        ) : null}
      </div>
    </Stack>
  );
}

function DeviceModules({
  entry,
  selection,
  onSelectSelection,
}: {
  entry: DeviceEntry;
  selection: string;
  onSelectSelection: (selection: string) => void;
}) {
  const { t } = useTranslation();
  const snapshot = useDeviceSnapshot(sessionFor(entry));
  const resolved: ResolvedManifest = resolveManifest(snapshot.manifest, snapshot.state);
  const unsupported = snapshot.manifest !== null && !resolved.supported;
  const active = normalizeSelection(selection);
  const views: View[] = unsupported
    ? []
    : (['overview', ...consoleViews(resolved.views)] as View[]).filter(
        (view, index, all) => all.indexOf(view) === index,
      );
  const sections = groupViews(views);
  const generic = resolved.modules.filter((item) => item.generic);
  return (
    <div>
      <Group justify="space-between" mb={4}>
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
          {t('nav.modules')}
        </Text>
        {unsupported ? (
          <Badge size="xs" variant="light" color="yellow">
            v{resolved.version}
          </Badge>
        ) : null}
      </Group>
      <Stack gap={2}>
        {sections.map((section) => (
          <div key={section.group} className="side-group" data-group={section.group}>
            <Text size="xs" c="dimmed" tt="uppercase" className="side-group-label">
              {t(`nav.groups.${section.group}`)}
            </Text>
            <Stack gap={2}>
              {section.views.map((view) => (
                <NavLink
                  component="button"
                  type="button"
                  key={view}
                  active={active === view}
                  onClick={() => onSelectSelection(view)}
                  label={t(resolved.viewLabels[view] ?? `nav.${view}`)}
                  leftSection={<ViewIcon view={view} />}
                  className="side-navlink"
                />
              ))}
            </Stack>
          </div>
        ))}
        {generic.length > 0 ? (
          <div className="side-group" data-group="other">
            <Text size="xs" c="dimmed" tt="uppercase" className="side-group-label">
              {t('nav.other')}
            </Text>
            <Stack gap={2}>
              {generic.map((item) => {
                const key = `module:${item.key}`;
                const label = `${item.module.type}${item.module.instance > 0 ? ` ${item.module.instance + 1}` : ''}`;
                return (
                  <NavLink
                    component="button"
                    type="button"
                    key={item.key}
                    active={active === key}
                    onClick={() => onSelectSelection(key)}
                    label={label}
                    description={t('device.genericLabel', { version: item.module.version })}
                    leftSection={<DevicesIcon size={16} />}
                    className="side-navlink subtle"
                  />
                );
              })}
            </Stack>
          </div>
        ) : null}
      </Stack>
    </div>
  );
}

export function MobileNav({
  onDevices,
  onModules,
  onAdd,
  active,
}: {
  onDevices: () => void;
  onModules: () => void;
  onAdd: () => void;
  active: 'devices' | 'device';
}) {
  const { t } = useTranslation();
  return (
    <nav className="mobile-bottom-nav" aria-label={t('nav.navigation')}>
      <button type="button" className={active === 'devices' ? 'active' : ''} onClick={onDevices}>
        <DevicesIcon size={19} />
        <span>{t('nav.devices')}</span>
      </button>
      <button type="button" onClick={onModules}>
        <GridIcon size={19} />
        <span>{t('nav.modules')}</span>
      </button>
      <button type="button" onClick={onAdd}>
        <PlusIcon size={19} />
        <span>{t('device.add')}</span>
      </button>
    </nav>
  );
}
