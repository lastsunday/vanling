import { lazy, Suspense, useMemo, useState } from 'react';
import {
  ActionIcon,
  Alert,
  Badge,
  Button,
  Center,
  Group,
  Loader,
  Menu,
  Modal,
  Stack,
  Text,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { attentionReasons, droppedRecently } from '../deviceHealth';
import { formatUpdated } from '../deviceMetrics';
import { displayHost } from '../endpoint';
import { sessionFor } from '../hub';
import { useNow } from '../hooks';
import { displayDeviceTitle } from '../identity';
import { normalizeSelection, resolveManifest, supportsAction } from '../manifest';
import { useAutoRefresh } from '../refresh';
import { useDeviceSnapshot } from '../session';
import { ChevronLeftIcon, MoreIcon } from '../components/Icons';
import { LocalAccessNotice } from '../components/LocalAccessNotice';
import { RefreshControls } from '../components/RefreshControls';

const DeviceWorkspace = lazy(() =>
  import('../components/DeviceWorkspace').then((module) => ({ default: module.DeviceWorkspace })),
);

/** Full-console route wrapper: header, connection alerts and the shared tabbed workspace. */
export function DevicePage({
  entry,
  selection: rawSelection,
  onSelect,
  onBack,
  onEdit,
  onRemove,
}: {
  entry: DeviceEntry;
  selection: string;
  onSelect: (selection: string) => void;
  onBack: () => void;
  onEdit: () => void;
  onRemove: () => void;
}) {
  const { t } = useTranslation();
  const now = useNow();
  const [rebootOpen, setRebootOpen] = useState(false);
  const selection = normalizeSelection(rawSelection);
  const session = sessionFor(entry);
  const snapshot = useDeviceSnapshot(session);
  useAutoRefresh([entry.id]);
  const resolved = useMemo(
    () => resolveManifest(snapshot.manifest, snapshot.state),
    [snapshot.manifest, snapshot.state],
  );
  const manifestUnsupported = snapshot.manifest !== null && !resolved.supported;
  const info = snapshot.device;
  const title = displayDeviceTitle(entry.id, entry.label, info?.name);
  const status = snapshot.status;
  const state = snapshot.state;
  const online = status === 'open';
  const paused = status === 'disconnected';
  const canReboot = supportsAction(resolved, 'system', 'reboot');
  const reasons = state
    ? attentionReasons({
        status,
        state,
        error: snapshot.error,
        updatedAt: snapshot.updatedAt,
        heapTotal: info?.heapTotal ?? 0,
        droppedRecent: droppedRecently(entry.id, state.dropped, now),
        now,
      })
    : [];
  const updatedLabel = formatUpdated(t, now, snapshot.updatedAt);
  const updateTitle = snapshot.updatedAt
    ? new Date(snapshot.updatedAt).toLocaleString()
    : undefined;
  const host = displayHost(entry.addresses, state?.link.address ?? null);
  const addressTitle =
    entry.addresses.length > 0 ? entry.addresses.join('\n') : (state?.link.address ?? undefined);
  const awaitingPermission =
    snapshot.localPermission !== null && snapshot.localPermission !== 'granted';
  const connectionAlert =
    Boolean(snapshot.error) ||
    status === 'refused' ||
    (status === 'lost' && !state && !awaitingPermission);
  const bannerReasons = reasons.filter(
    (reason) =>
      !(connectionAlert && (reason.code === 'connection' || reason.code === 'error')),
  );
  const alarm = bannerReasons.some((reason) => reason.severity === 'alarm');
  const metaItems: {
    key: string;
    text: string;
    mono?: boolean;
    title?: string;
  }[] = [
    { key: 'chip', text: info?.chip ?? '—', mono: true },
    { key: 'fw', text: info?.fw ?? '—', mono: true },
    { key: 'host', text: host, mono: true, title: addressTitle },
    ...(state ? [{ key: 'updated', text: updatedLabel, title: updateTitle }] : []),
  ];

  return (
    <Stack gap="md" className="device-page">
      <header className="device-header panel">
        <div className="device-header-main">
          <Button
            size="compact-xs"
            variant="subtle"
            color="gray"
            leftSection={<ChevronLeftIcon size={14} />}
            onClick={onBack}
            className="back-btn"
          >
            {t('nav.devices')}
          </Button>
          <div className="device-header-copy">
            <div className="device-header-title-row">
              <Text component="h1" className="view-title device-header-title">
                {title}
              </Text>
              <span className={`status-pill status-${status}`}>
                <span className="status-dot" />
                {t(`connection.${status}`)}
              </span>
              {manifestUnsupported ? (
                <Badge size="xs" variant="light" color="yellow">
                  manifest v{resolved.version}
                </Badge>
              ) : null}
            </div>
            <div className="device-header-meta">
              {metaItems.map((item, index) => (
                <span key={item.key} className="device-header-meta-item">
                  <span
                    className={`device-header-fact${item.mono ? ' mono' : ''}${item.key === 'host' ? ' is-host' : ''}`}
                    title={item.title}
                  >
                    {item.text}
                  </span>
                  {index < metaItems.length - 1 ? (
                    <span className="device-header-sep" aria-hidden>
                      ·
                    </span>
                  ) : null}
                </span>
              ))}
            </div>
          </div>
          <Group gap={6} wrap="wrap" className="device-header-tools">
            <RefreshControls ids={online ? [entry.id] : []} />
            <Button
              size="compact-xs"
              variant="light"
              color={paused ? 'teal' : 'gray'}
              onClick={() => {
                if (paused) {
                  session.reconnect();
                } else {
                  session.disconnect();
                }
              }}
            >
              {t(paused ? 'device.reconnect' : 'device.disconnect')}
            </Button>
            {canReboot ? (
              <Button
                size="compact-xs"
                variant="subtle"
                color="gray"
                disabled={!online}
                onClick={() => setRebootOpen(true)}
              >
                {t('device.reboot')}
              </Button>
            ) : null}
            <Menu position="bottom-end" width={200} withinPortal>
              <Menu.Target>
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  aria-label={t('device.more')}
                  title={t('device.more')}
                >
                  <MoreIcon size={18} />
                </ActionIcon>
              </Menu.Target>
              <Menu.Dropdown>
                <Menu.Item onClick={onEdit}>{t('device.edit')}</Menu.Item>
                <Menu.Item color="red" onClick={onRemove}>
                  {t('device.remove')}
                </Menu.Item>
              </Menu.Dropdown>
            </Menu>
          </Group>
        </div>
      </header>

      <Modal
        opened={rebootOpen}
        onClose={() => setRebootOpen(false)}
        title={t('device.rebootConfirmTitle')}
        centered
        size="sm"
        className="deck-modal"
      >
        <Stack gap="md">
          <Text size="sm">{t('device.rebootConfirmBody')}</Text>
          <Group justify="flex-end">
            <Button variant="default" onClick={() => setRebootOpen(false)}>
              {t('common.cancel')}
            </Button>
            <Button
              color="red"
              onClick={() => {
                setRebootOpen(false);
                session.sendAction({ op: 'system', action: 'reboot' });
              }}
            >
              {t('device.rebootConfirm')}
            </Button>
          </Group>
        </Stack>
      </Modal>

      {snapshot.error ? (
        <Alert color={status === 'refused' ? 'red' : 'yellow'} title={t(`connection.${status}`)}>
          <Group justify="space-between" align="center">
            <Text size="sm">{snapshot.error}</Text>
            {status === 'refused' ? (
              <Button size="xs" variant="light" color="red" onClick={onEdit}>
                {t('key.change')}
              </Button>
            ) : null}
          </Group>
        </Alert>
      ) : status === 'refused' ? (
        <Alert color="red" title={t('connection.refused')}>
          <Group justify="space-between" align="center">
            <Text size="sm">{t('key.refused')}</Text>
            <Button size="xs" variant="light" color="red" onClick={onEdit}>
              {t('key.change')}
            </Button>
          </Group>
        </Alert>
      ) : null}

      {status === 'lost' && !state && !awaitingPermission ? (
        <Alert color="yellow" title={t('connection.lost')}>
          {t('device.lostHint')}
        </Alert>
      ) : null}

      {bannerReasons.length > 0 ? (
        <Alert
          color={alarm ? 'red' : 'yellow'}
          title={t('device.attentionTitle')}
          className="device-attention-alert"
        >
          <Group gap="xs" wrap="wrap">
            {bannerReasons.map((reason) => (
              <Badge
                key={reason.code}
                size="xs"
                variant="light"
                color={reason.severity === 'alarm' ? 'red' : 'yellow'}
              >
                {t(`deviceList.health.attention.${reason.code}`)}
              </Badge>
            ))}
          </Group>
        </Alert>
      ) : null}

      {!state ? (
        status === 'disconnected' ? (
          <Center mih="30vh">
            <Text size="sm" c="dimmed">
              {t('device.disconnectedHint')}
            </Text>
          </Center>
        ) : snapshot.localPermission ? (
          <Center mih="30vh">
            <div style={{ maxWidth: 520, width: '100%' }}>
              <LocalAccessNotice
                permission={snapshot.localPermission}
                onAuthorize={() => session.authorize()}
              />
            </div>
          </Center>
        ) : (
          <Center mih="30vh">
            <Stack align="center" gap="xs">
              <Loader size="sm" />
              <Text size="xs" c="dimmed">
                {t('connection.connecting')}
              </Text>
            </Stack>
          </Center>
        )
      ) : (
        <Suspense
          fallback={
            <Center mih="20vh">
              <Loader size="sm" />
            </Center>
          }
        >
          <DeviceWorkspace
            entry={entry}
            selection={selection}
            onSelect={onSelect}
            onEdit={onEdit}
            onRemove={onRemove}
          />
        </Suspense>
      )}
    </Stack>
  );
}
