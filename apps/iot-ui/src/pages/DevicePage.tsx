import { lazy, Suspense, useMemo } from 'react';
import { Alert, Badge, Button, Center, Group, Loader, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { sessionFor } from '../hub';
import { displayDeviceTitle, shortDeviceId } from '../identity';
import { normalizeSelection, resolveManifest } from '../manifest';
import { useDeviceSnapshot } from '../session';
import { ChevronLeftIcon } from '../components/Icons';
import { LocalAccessNotice } from '../components/LocalAccessNotice';
import { CopyValueButton } from '../components/CopyValueButton';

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
  const selection = normalizeSelection(rawSelection);
  const session = sessionFor(entry);
  const snapshot = useDeviceSnapshot(session);
  const resolved = useMemo(
    () => resolveManifest(snapshot.manifest, snapshot.state),
    [snapshot.manifest, snapshot.state],
  );
  const manifestUnsupported = snapshot.manifest !== null && !resolved.supported;
  const info = snapshot.device;
  const title = displayDeviceTitle(entry.id, entry.label, info?.name);
  const status = snapshot.status;
  const state = snapshot.state;
  const awaitingPermission =
    snapshot.localPermission !== null && snapshot.localPermission !== 'granted';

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
              <span className="device-header-fact">
                <span className="device-header-label">{t('device.deviceId')}</span>
                <span className="mono device-header-id" title={entry.id}>
                  {shortDeviceId(entry.id)}
                </span>
                <CopyValueButton value={entry.id} />
              </span>
              <span className="device-header-fact">
                <span className="device-header-label">{t('link.mac')}</span>
                <span className="mono device-header-mac" title={entry.mac}>
                  {entry.mac}
                </span>
              </span>
              <span className="device-header-fact device-header-fact-address">
                <span className="device-header-label">{t('device.addresses')}</span>
                <span
                  className="mono device-header-address"
                  title={entry.addresses.join('\n')}
                >
                  {entry.addresses.join(' · ')}
                </span>
              </span>
            </div>
            {manifestUnsupported ? (
              <Text size="xs" c="dimmed" className="mono">
                {info?.chip ?? '—'} · {info?.fw ?? '—'}
              </Text>
            ) : null}
          </div>
        </div>
      </header>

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
