import { ActionIcon, Button, Group, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { attentionReasons, droppedRecently } from '../deviceHealth';
import { formatUpdated } from '../deviceMetrics';
import type { DeviceEntry } from '../devices';
import { displayHost } from '../endpoint';
import { sessionFor } from '../hub';
import { useNow } from '../hooks';
import { displayDeviceTitle } from '../identity';
import {
  activeMediaTasks,
  useMediaController,
  useMediaSnapshot,
} from '../mediaController';
import { useDeviceSnapshot } from '../session';
import { DevicesIcon, PlusIcon, TasksIcon, WarningIcon } from './Icons';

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
  const now = useNow();
  const session = sessionFor(entry);
  const snapshot = useDeviceSnapshot(session);
  const controller = useMediaController(session);
  const media = useMediaSnapshot(controller);
  const state = snapshot.state;
  const status = snapshot.status;
  const title = displayDeviceTitle(entry.id, entry.label, snapshot.device?.name);
  const host = displayHost(entry.addresses, state?.link.address ?? null);
  const addressDetail =
    entry.addresses.length > 0 ? entry.addresses.join(' · ') : (state?.link.address ?? '—');
  const reasons = attentionReasons({
    status,
    state,
    error: snapshot.error,
    updatedAt: snapshot.updatedAt,
    heapTotal: snapshot.device?.heapTotal ?? 0,
    droppedRecent: state ? droppedRecently(entry.id, state.dropped, now) : false,
    now,
  });
  const tasks = state ? activeMediaTasks(media, state) : [];
  const reasonLabels = reasons.map((reason) => t(`deviceList.health.attention.${reason.code}`));
  const updatedLabel =
    state && snapshot.updatedAt > 0
      ? formatUpdated(t, now, snapshot.updatedAt, true)
      : null;
  const statusText = t(`connection.${status}`);
  const worst = reasons.some((reason) => reason.severity === 'alarm') ? 'alarm' : 'warn';
  const secondary =
    status !== 'open' ? statusText : (updatedLabel ?? statusText);
  const titleText = [
    title,
    addressDetail,
    statusText,
    ...reasonLabels,
    ...(updatedLabel ? [updatedLabel] : []),
  ].join(' · ');
  const ariaLabel = [
    titleText,
    ...(tasks.length > 0 ? [t('device.activeTasks', { count: tasks.length })] : []),
  ].join(' · ');

  return (
    <button
      type="button"
      className={`side-device${active ? ' active' : ''}`}
      data-active={active ? 'true' : undefined}
      aria-current={active ? 'page' : undefined}
      aria-label={ariaLabel}
      title={titleText}
      onClick={onSelect}
    >
      <span className="side-device-line">
        <span className={`status-beacon side-device-status status-${status}`} aria-hidden />
        <span className="side-device-name">{title}</span>
        <span className="side-device-markers" aria-hidden>
          {reasons.length > 0 ? (
            <span className={`side-device-marker tone-${worst}`}>
              <WarningIcon size={12} />
              <span className="mono">{reasons.length}</span>
            </span>
          ) : null}
          {tasks.length > 0 ? (
            <span className="side-device-marker is-task">
              <TasksIcon size={12} />
              <span className="mono">{tasks.length}</span>
            </span>
          ) : null}
        </span>
      </span>
      <span className="side-device-line side-device-sub">
        <span className="side-device-addr mono" title={addressDetail}>
          {host}
        </span>
        <span
          className="side-device-state"
          title={reasonLabels.length > 0 ? reasonLabels.join(' · ') : secondary}
        >
          {secondary}
        </span>
      </span>
    </button>
  );
}

export function SidebarNav({
  entries,
  selectedId,
  onSelectDevice,
  onAdd,
}: {
  entries: readonly DeviceEntry[];
  selectedId: string | null;
  onSelectDevice: (entry: DeviceEntry) => void;
  onAdd: () => void;
}) {
  const { t } = useTranslation();
  return (
    <Stack gap="sm" className="sidebar-nav">
      <div>
        <Group justify="space-between" mb={4}>
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('nav.devices')}
          </Text>
          {entries.length > 0 ? (
            <ActionIcon size="sm" variant="subtle" color="teal" onClick={onAdd} aria-label={t('device.add')}>
              <PlusIcon size={15} />
            </ActionIcon>
          ) : null}
        </Group>
        <Stack gap={2}>
          {entries.map((entry) => (
            <DeviceNavItem
              key={entry.id}
              entry={entry}
              active={entry.id === selectedId}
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
      {entries.length === 0 ? (
        <div className="sidebar-footer">
          <Button size="xs" variant="light" leftSection={<PlusIcon size={14} />} onClick={onAdd} fullWidth>
            {t('device.add')}
          </Button>
        </div>
      ) : null}
    </Stack>
  );
}

export function MobileNav({
  onDevices,
  onAdd,
  active,
}: {
  onDevices: () => void;
  onAdd: () => void;
  active: 'devices' | 'device';
}) {
  const { t } = useTranslation();
  return (
    <nav className="mobile-bottom-nav" aria-label={t('nav.navigation')}>
      <button
        type="button"
        className={active === 'devices' || active === 'device' ? 'active' : ''}
        onClick={onDevices}
      >
        <DevicesIcon size={19} />
        <span>{t('nav.devices')}</span>
      </button>
      <button type="button" onClick={onAdd}>
        <PlusIcon size={19} />
        <span>{t('device.add')}</span>
      </button>
    </nav>
  );
}
