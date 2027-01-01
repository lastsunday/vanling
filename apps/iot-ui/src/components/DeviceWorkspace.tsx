import { lazy, Suspense, useEffect, useId, useMemo, useState } from 'react';
import { Alert, Button, Center, Group, Loader, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../action';
import type { DeviceEntry } from '../devices';
import { displayDeviceTitle } from '../identity';
import { isSameOrigin } from '../endpoint';
import { useSessionFields } from '../hooks';
import { sessionFor } from '../hub';
import {
  fieldsForModule,
  fieldsForView,
  KNOWN_FIELDS,
  normalizeSelection,
  resolveManifest,
  SUMMARY_FIELDS,
  type ResolvedManifest,
  type View,
} from '../manifest';
import {
  availableSections,
  consoleTabs,
  tabForSelection,
  type ConsoleTabId,
  type ConsoleTabInfo,
} from '../sections';
import { useDeviceSnapshot } from '../session';
import type { DeviceInfo } from '../schemas';
import { CommandFeedback } from './CommandFeedback';
import { reportFeedback } from './DeviceControls';
import { GenericModule } from './GenericModule';
import { LocalAccessNotice } from './LocalAccessNotice';

const DeviceOverview = lazy(() =>
  import('./DeviceOverview').then((module) => ({ default: module.DeviceOverview })),
);
const MonitorPanel = lazy(() =>
  import('./workspace/MonitorPanel').then((module) => ({ default: module.MonitorPanel })),
);
const DisplayPanel = lazy(() => import('./workspace/DisplayPanel'));
const MediaPanel = lazy(() =>
  import('./workspace/MediaPanel').then((module) => ({ default: module.MediaPanel })),
);
const AttitudePanel = lazy(() => import('./workspace/AttitudePanel'));
const SystemPanel = lazy(() => import('./workspace/SystemPanel'));
const FilesPanel = lazy(() =>
  import('./workspace/FilesPanel').then((module) => ({ default: module.FilesPanel })),
);
const RemoteMirrorPage = lazy(() =>
  import('../pages/RemoteMirrorPage').then((module) => ({ default: module.RemoteMirrorPage })),
);
const RemoteScenePage = lazy(() =>
  import('../pages/RemoteScenePage').then((module) => ({ default: module.RemoteScenePage })),
);

type WorkspaceTab = ConsoleTabInfo & { label: string };

function fallbackInfo(entry: DeviceEntry): DeviceInfo {
  return {
    name: displayDeviceTitle(entry.id, entry.label),
    mac: '—',
    setup: false,
    fw: '—',
    chip: '—',
    heap: 0,
    heapTotal: 0,
  };
}

function fieldsForTab(
  tab: ConsoleTabId,
  resolved: ResolvedManifest,
  normalized: string,
  generics: readonly ResolvedManifest['modules'][number][],
): string[] {
  if (!resolved.supported || tab === 'overview' || tab === 'monitor') {
    return [...KNOWN_FIELDS];
  }
  const present = new Set(resolved.views);
  if (tab === 'modules') {
    const fields: string[] = [];
    for (const item of generics) {
      const next = fieldsForModule(item.module);
      if (!next) {
        return [...KNOWN_FIELDS];
      }
      for (const field of next) {
        if (!fields.includes(field)) {
          fields.push(field);
        }
      }
    }
    return fields.length > 0 ? fields : [...KNOWN_FIELDS];
  }
  if (tab === 'mirror' || tab === 'scene' || tab === 'files') {
    return fieldsForView(tab) ?? [];
  }
  const group: readonly View[] =
    tab === 'display'
      ? ['display', 'rgb']
      : tab === 'media'
        ? ['audio', 'camera']
        : tab === 'attitude'
          ? ['attitude']
          : ['network', 'system'];
  const fields: string[] = [];
  for (const view of group) {
    if (!present.has(view)) {
      continue;
    }
    const next = fieldsForView(view);
    if (next === null) {
      return [...KNOWN_FIELDS];
    }
    for (const field of next) {
      if (!fields.includes(field)) {
        fields.push(field);
      }
    }
  }
  if (fields.length === 0) {
    return normalized === 'overview' ? [...SUMMARY_FIELDS] : [...KNOWN_FIELDS];
  }
  return fields;
}

function PanelFallback() {
  return (
    <Center mih="20vh">
      <Loader size="sm" />
    </Center>
  );
}

/** Shared tabbed device workspace; panels split into lazily loaded chunks. */
export function DeviceWorkspace({
  entry,
  selection,
  onSelect,
  onEdit,
  onRemove,
  onExpand,
  onOpenPage,
}: {
  entry: DeviceEntry;
  selection?: string;
  onSelect?: (selection: string) => void;
  onEdit: () => void;
  onRemove: () => void;
  onExpand?: () => void;
  onOpenPage?: () => void;
}) {
  const { t } = useTranslation();
  const owner = useId();
  const [localSelection, setLocalSelection] = useState('overview');
  const normalized = normalizeSelection(selection ?? localSelection);
  const session = sessionFor(entry);
  const snapshot = useDeviceSnapshot(session);
  const state = snapshot.state;
  const resolved = useMemo(
    () => resolveManifest(snapshot.manifest, state),
    [snapshot.manifest, state],
  );
  const generics = useMemo(
    () => resolved.modules.filter((item) => item.generic),
    [resolved.modules],
  );
  const tabs = useMemo<WorkspaceTab[]>(
    () =>
      consoleTabs(resolved, state).map((tab) => ({
        ...tab,
        label: t(tab.labelKey),
      })),
    [resolved, state, t],
  );
  const mediaSections = useMemo(
    () => availableSections(resolved, state).filter((id) => id.startsWith('media-')),
    [resolved, state],
  );
  const mappedTab = tabForSelection(normalized);
  const current: ConsoleTabId =
    mappedTab && tabs.some((tab) => tab.id === mappedTab) ? mappedTab : 'overview';

  const select = (next: string) => {
    if (selection === undefined) {
      setLocalSelection(next);
    }
    onSelect?.(next);
  };

  const selectTab = (tab: WorkspaceTab) => {
    if (tab.id === current) {
      return;
    }
    select(tab.selection);
  };

  useEffect(() => {
    if (mappedTab && tabs.some((tab) => tab.id === mappedTab)) {
      return;
    }
    if (selection === undefined) {
      setLocalSelection('overview');
    }
    onSelect?.('overview');
  }, [mappedTab, tabs, selection, onSelect]);

  const fields = fieldsForTab(current, resolved, normalized, generics);
  useSessionFields(session, fields, `workspace:${owner}`);

  const online = snapshot.status === 'open';
  const send: ActionSender = (action) => {
    if (!online) {
      reportFeedback('offline', entry.id);
      return false;
    }
    const ok = session.sendAction(action);
    reportFeedback(ok ? 'sent' : 'failed', entry.id);
    return ok;
  };
  const info = snapshot.device ?? fallbackInfo(entry);

  return (
    <div className="device-workspace">
      <div className="workspace-bar">
        <div className="workspace-tabs" role="tablist" aria-label={t('device.workspace')}>
          {tabs.map((tab, index) => {
            const groupStart = index > 0 && tabs[index - 1]!.group !== tab.group;
            return (
              <button
                key={tab.id}
                type="button"
                role="tab"
                data-group={tab.group}
                aria-selected={tab.id === current}
                className={`workspace-tab${groupStart ? ' group-start' : ''}${tab.id === current ? ' active' : ''}`}
                onClick={() => selectTab(tab)}
              >
                {tab.label}
              </button>
            );
          })}
        </div>
        <Group gap={6} wrap="nowrap" className="workspace-actions">
          <CommandFeedback scope={entry.id} />
          {onExpand ? (
            <Button size="compact-xs" variant="light" onClick={onExpand}>
              {t('device.expandDialog')}
            </Button>
          ) : null}
          {onOpenPage ? (
            <Button size="compact-xs" variant="subtle" color="gray" onClick={onOpenPage}>
              {t('device.openConsole')}
            </Button>
          ) : null}
        </Group>
      </div>

      <div className="workspace-body" role="tabpanel">
        {!state ? (
          snapshot.status === 'disconnected' ? (
            <Center mih="20vh">
              <Text size="sm" c="dimmed">
                {t('device.disconnectedHint')}
              </Text>
            </Center>
          ) : snapshot.localPermission ? (
            <Center mih="20vh">
              <div style={{ maxWidth: 520, width: '100%' }}>
                <LocalAccessNotice
                  permission={snapshot.localPermission}
                  onAuthorize={() => session.authorize()}
                />
              </div>
            </Center>
          ) : (
            <Center mih="20vh">
              <Stack align="center" gap="xs">
                <Loader size="sm" />
                <Text size="xs" c="dimmed">
                  {t('connection.connecting')}
                </Text>
              </Stack>
            </Center>
          )
        ) : !resolved.supported && current === 'overview' ? (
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
        ) : current === 'overview' ? (
          <Suspense fallback={<PanelFallback />}>
            <DeviceOverview
              info={info}
              state={state}
              session={session}
              tabs={tabs}
              onSelect={select}
              online={snapshot.status === 'open'}
            />
          </Suspense>
        ) : current === 'monitor' ? (
          <Suspense fallback={<PanelFallback />}>
            <MonitorPanel info={info} state={state} history={session.history} />
          </Suspense>
        ) : current === 'modules' ? (
          <Stack gap="md">
            {generics.map((item) => (
              <GenericModule
                key={item.key}
                resolved={item}
                state={state}
                manifestVersion={snapshot.manifest?.version ?? resolved.version}
              />
            ))}
          </Stack>
        ) : current === 'display' ? (
          <Suspense fallback={<PanelFallback />}>
            <DisplayPanel state={state} send={send} online={online} views={resolved.views} />
          </Suspense>
        ) : current === 'media' ? (
          <Suspense fallback={<PanelFallback />}>
            <MediaPanel
              session={session}
              state={state}
              history={session.history}
              send={send}
              online={online}
              sections={mediaSections}
            />
          </Suspense>
        ) : current === 'attitude' ? (
          <Suspense fallback={<PanelFallback />}>
            <AttitudePanel state={state} />
          </Suspense>
        ) : current === 'mirror' ? (
          <Suspense fallback={<PanelFallback />}>
            <RemoteMirrorPage
              entry={entry}
              display={{ state, send, online, views: resolved.views }}
            />
          </Suspense>
        ) : current === 'scene' ? (
          <Suspense fallback={<PanelFallback />}>
            <RemoteScenePage
              entry={entry}
              display={{ state, send, online, views: resolved.views }}
            />
          </Suspense>
        ) : current === 'files' ? (
          <Suspense fallback={<PanelFallback />}>
            <FilesPanel session={session} online={online} state={state} send={send} />
          </Suspense>
        ) : current === 'system' ? (
          <Suspense fallback={<PanelFallback />}>
            <SystemPanel
              entry={entry}
              info={info}
              state={state}
              send={send}
              sameOrigin={entry.addresses.some((address) => isSameOrigin(address))}
              onEdit={onEdit}
              onRemove={onRemove}
              views={resolved.views}
              manifestVersion={snapshot.manifest?.version ?? resolved.version}
            />
          </Suspense>
        ) : (
          <Suspense fallback={<PanelFallback />}>
            <DeviceOverview
              info={info}
              state={state}
              session={session}
              tabs={tabs}
              onSelect={select}
              online={snapshot.status === 'open'}
            />
          </Suspense>
        )}
      </div>
    </div>
  );
}
