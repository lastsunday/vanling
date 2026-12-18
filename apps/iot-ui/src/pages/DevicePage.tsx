import { lazy, Suspense, useEffect, useMemo } from 'react';
import { Alert, Badge, Button, Center, Group, Loader, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../action';
import { GenericModule } from '../components/GenericModule';
import type { DeviceEntry } from '../devices';
import { isSameOrigin } from '../endpoint';
import { sessionFor } from '../hub';
import {
  fieldsForModule,
  fieldsForView,
  normalizeSelection,
  resolveManifest,
  VIEWS,
  type View,
} from '../manifest';
import { useDeviceSnapshot } from '../session';
import { BACKED, type DeviceInfo } from '../schemas';
import { Display } from './Display';
import { Network } from './Network';
import { Overview } from './Overview';

const Media = lazy(() => import('./Media').then((module) => ({ default: module.Media })));
const Sense = lazy(() => import('./State').then((module) => ({ default: module.Sense })));
const Rgb = lazy(() => import('./Rgb').then((module) => ({ default: module.Rgb })));
const System = lazy(() => import('./System').then((module) => ({ default: module.System })));

function isView(value: string): value is View {
  return (VIEWS as readonly string[]).includes(value);
}

function hostOf(address: string): string {
  try {
    return new URL(address).host;
  } catch {
    return address;
  }
}

function fallbackInfo(entry: DeviceEntry): DeviceInfo {
  return {
    name: entry.label || hostOf(entry.address),
    mac: '—',
    setup: false,
    fw: '—',
    chip: '—',
    heap: 0,
    heapTotal: 0,
  };
}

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
  const genericKey = selection.startsWith('module:') ? selection.slice('module:'.length) : null;
  const genericModule = genericKey
    ? (resolved.modules.find((item) => item.key === genericKey && item.generic) ?? null)
    : null;
  const view: View | null = isView(selection) ? selection : null;
  const manifestUnsupported = snapshot.manifest !== null && !resolved.supported;

  useEffect(() => {
    if (selection.startsWith('module:')) {
      session.setFields(genericModule ? fieldsForModule(genericModule.module) : null);
    } else if (view && !manifestUnsupported) {
      session.setFields(fieldsForView(view));
    } else {
      session.setFields(null);
    }
  }, [session, selection, view, genericModule, manifestUnsupported]);

  // Leaving the device page returns the shared socket to the full state the cards expect.
  useEffect(() => () => session.setFields(null), [session]);

  useEffect(() => {
    if (selection === 'overview' || selection.startsWith('module:')) {
      return;
    }
    if (view === null) {
      onSelect('overview');
      return;
    }
    if (manifestUnsupported && snapshot.manifest !== null) {
      onSelect('overview');
      return;
    }
    if (snapshot.manifest !== null && resolved.supported && !resolved.views.includes(view)) {
      onSelect('overview');
    }
  }, [selection, view, resolved, manifestUnsupported, snapshot.manifest, onSelect]);

  const send: ActionSender = (action) => {
    session.sendAction(action);
  };
  const info = snapshot.device ?? fallbackInfo(entry);
  const title = entry.label || snapshot.device?.name || hostOf(entry.address);
  const status = snapshot.status;
  const state = snapshot.state;

  return (
    <Stack gap="md" className="device-page">
      <header className="device-header panel">
        <Group justify="space-between" align="flex-start" wrap="wrap" gap="sm">
          <Stack gap={2} style={{ minWidth: 0 }}>
            <Group gap="xs" wrap="nowrap">
              <Button size="compact-xs" variant="subtle" color="gray" onClick={onBack} className="back-btn">
                ← {t('nav.devices')}
              </Button>
              <Text size="xs" c="dimmed" className="mono">
                {entry.address}
              </Text>
            </Group>
            <Text className="view-title">{title}</Text>
            <Text size="xs" c="dimmed" className="mono">
              {info.chip} · {info.fw} · {info.mac}
            </Text>
          </Stack>
          <Group gap="xs">
            <span className={`status-pill status-${status}`}>
              <span className="status-dot" />
              {t(`connection.${status}`)}
            </span>
            {manifestUnsupported ? (
              <Badge size="xs" variant="light" color="yellow">
                manifest v{resolved.version}
              </Badge>
            ) : null}
            <Text size="xs" c="dimmed" className="mono">
              {new Date(snapshot.updatedAt).toLocaleTimeString()}
            </Text>
          </Group>
        </Group>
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

      {status === 'lost' && !state ? (
        <Alert color="yellow" title={t('connection.lost')}>
          {t('device.lostHint')}
        </Alert>
      ) : null}

      {!state ? (
        <Center mih="30vh">
          <Stack align="center" gap="xs">
            <Loader size="sm" />
            <Text size="xs" c="dimmed">
              {t('connection.connecting')}
            </Text>
          </Stack>
        </Center>
      ) : selection.startsWith('module:') && genericModule ? (
        <GenericModule
          resolved={genericModule}
          state={state}
          manifestVersion={snapshot.manifest?.version ?? resolved.version}
        />
      ) : manifestUnsupported && selection === 'overview' ? (
        <Stack gap="md">
          <Alert color="yellow" title={t('device.unsupportedManifest', { version: resolved.version })}>
            {t('device.genericHint')}
          </Alert>
          {resolved.modules.map((item) => (
            <GenericModule
              key={item.key}
              resolved={item}
              state={state}
              manifestVersion={snapshot.manifest?.version ?? resolved.version}
            />
          ))}
        </Stack>
      ) : view === 'audio' || view === 'camera' ? (
        <Suspense fallback={<Center mih="20vh"><Loader size="sm" /></Center>}>
          <Media
            session={session}
            volume={state.volume}
            speaker={(state.backed & BACKED.playback) !== 0}
            state={state}
            history={session.history}
            view={view}
            onSelect={(pane) => onSelect(pane)}
            send={send}
          />
        </Suspense>
      ) : view === 'attitude' ? (
        <Suspense fallback={<Center mih="20vh"><Loader size="sm" /></Center>}>
          <Sense state={state} history={session.history} />
        </Suspense>
      ) : view === 'display' ? (
        <Display state={state} send={send} goRgb={() => onSelect('rgb')} />
      ) : view === 'rgb' ? (
        <Suspense fallback={<Center mih="20vh"><Loader size="sm" /></Center>}>
          <Rgb state={state} send={send} />
        </Suspense>
      ) : view === 'network' ? (
        <Network state={state} send={send} />
      ) : view === 'system' ? (
        <Suspense fallback={<Center mih="20vh"><Loader size="sm" /></Center>}>
          <System
            entry={entry}
            info={info}
            state={state}
            send={send}
            sameOrigin={isSameOrigin(entry.address)}
            onEdit={onEdit}
            onRemove={onRemove}
          />
        </Suspense>
      ) : (
        <Overview info={info} state={state} history={session.history} />
      )}
    </Stack>
  );
}
