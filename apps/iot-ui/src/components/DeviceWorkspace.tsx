import { lazy, Suspense, useEffect, useId, useMemo, useState } from 'react';
import { Alert, Button, Center, Group, Loader, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../action';
import type { DeviceEntry } from '../devices';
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
import { useDeviceSnapshot } from '../session';
import type { DeviceInfo } from '../schemas';
import { CommandFeedback } from './CommandFeedback';
import { reportFeedback } from './DeviceControls';
import { GenericModule } from './GenericModule';
import { LocalAccessNotice } from './LocalAccessNotice';

const DeviceOverview = lazy(() =>
  import('./DeviceOverview').then((module) => ({ default: module.DeviceOverview })),
);
const DisplayPanel = lazy(() => import('./workspace/DisplayPanel'));
const AttitudePanel = lazy(() => import('./workspace/AttitudePanel'));
const SystemPanel = lazy(() => import('./workspace/SystemPanel'));

type WorkspaceTabId = 'overview' | 'display' | 'attitude' | 'system' | 'modules';

const SELECTION_TAB: Record<string, WorkspaceTabId> = {
  overview: 'overview',
  display: 'display',
  rgb: 'display',
  attitude: 'attitude',
  state: 'attitude',
  network: 'system',
  system: 'system',
};

function tabIdForSelection(selection: string): WorkspaceTabId | null {
  if (selection.startsWith('module:')) {
    return 'modules';
  }
  return SELECTION_TAB[selection] ?? null;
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

interface WorkspaceTab {
  id: WorkspaceTabId;
  label: string;
}

function tabsOf(resolved: ResolvedManifest, t: (key: string) => string): WorkspaceTab[] {
  if (!resolved.supported) {
    return [{ id: 'overview', label: t('device.tabs.overview') }];
  }
  const present = new Set(resolved.views);
  const tabs: WorkspaceTab[] = [{ id: 'overview', label: t('device.tabs.overview') }];
  if (present.has('display') || present.has('rgb')) {
    tabs.push({ id: 'display', label: t('device.tabs.display') });
  }
  if (present.has('attitude')) {
    tabs.push({ id: 'attitude', label: t('device.tabs.attitude') });
  }
  if (present.has('network') || present.has('system')) {
    tabs.push({ id: 'system', label: t('device.tabs.system') });
  }
  if (resolved.modules.some((item) => item.generic)) {
    tabs.push({ id: 'modules', label: t('device.tabs.modules') });
  }
  return tabs;
}

function selectionForTab(tab: WorkspaceTabId, resolved: ResolvedManifest): string {
  const has = (view: View) => resolved.views.includes(view);
  if (tab === 'overview') {
    return 'overview';
  }
  if (tab === 'display') {
    return has('display') ? 'display' : 'rgb';
  }
  if (tab === 'attitude') {
    return 'attitude';
  }
  if (tab === 'system') {
    return has('system') ? 'system' : 'network';
  }
  const first = resolved.modules.find((item) => item.generic);
  return first ? `module:${first.key}` : 'overview';
}

function fieldsForTab(
  tab: WorkspaceTabId,
  resolved: ResolvedManifest,
  normalized: string,
  generics: readonly ResolvedManifest['modules'][number][],
): string[] {
  if (!resolved.supported) {
    return [...KNOWN_FIELDS];
  }
  if (tab === 'overview') {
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
  const group: readonly View[] =
    tab === 'display'
      ? ['display', 'rgb']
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
  summaryAbove = false,
}: {
  entry: DeviceEntry;
  selection?: string;
  onSelect?: (selection: string) => void;
  onEdit: () => void;
  onRemove: () => void;
  onExpand?: () => void;
  onOpenPage?: () => void;
  summaryAbove?: boolean;
}) {
  const { t } = useTranslation();
  const owner = useId();
  const [localSelection, setLocalSelection] = useState('overview');
  const normalized = normalizeSelection(selection ?? localSelection);
  const session = sessionFor(entry);
  const snapshot = useDeviceSnapshot(session);
  const resolved = useMemo(
    () => resolveManifest(snapshot.manifest, snapshot.state),
    [snapshot.manifest, snapshot.state],
  );
  const generics = useMemo(
    () => resolved.modules.filter((item) => item.generic),
    [resolved.modules],
  );
  const tabs = useMemo(() => tabsOf(resolved, t), [resolved, t]);
  const mappedTab = tabIdForSelection(normalized);
  const current: WorkspaceTabId =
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
    select(selectionForTab(tab.id, resolved));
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
      reportFeedback('offline', entry.address);
      return false;
    }
    const ok = session.sendAction(action);
    reportFeedback(ok ? 'sent' : 'failed', entry.address);
    return ok;
  };
  const info = snapshot.device ?? fallbackInfo(entry);
  const state = snapshot.state;

  return (
    <div className="device-workspace">
      <div className="workspace-bar">
        <div className="workspace-tabs" role="tablist" aria-label={t('device.workspace')}>
          {tabs.map((tab) => (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={tab.id === current}
              className={`workspace-tab${tab.id === current ? ' active' : ''}`}
              onClick={() => selectTab(tab)}
            >
              {tab.label}
            </button>
          ))}
        </div>
        <Group gap={6} wrap="nowrap" className="workspace-actions">
          <CommandFeedback scope={entry.address} />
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
              entry={entry}
              info={info}
              state={state}
              session={session}
              manifestVersion={snapshot.manifest?.version ?? resolved.version}
              summaryAbove={summaryAbove}
            />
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
            <DisplayPanel state={state} send={send} online={online} />
          </Suspense>
        ) : current === 'attitude' ? (
          <Suspense fallback={<PanelFallback />}>
            <AttitudePanel state={state} history={session.history} />
          </Suspense>
        ) : current === 'system' ? (
          <Suspense fallback={<PanelFallback />}>
            <SystemPanel
              entry={entry}
              info={info}
              state={state}
              send={send}
              sameOrigin={isSameOrigin(entry.address)}
              onEdit={onEdit}
              onRemove={onRemove}
              views={resolved.views}
            />
          </Suspense>
        ) : (
          <Suspense fallback={<PanelFallback />}>
            <DeviceOverview
              entry={entry}
              info={info}
              state={state}
              session={session}
              manifestVersion={snapshot.manifest?.version ?? resolved.version}
              summaryAbove={summaryAbove}
            />
          </Suspense>
        )}
      </div>
    </div>
  );
}
