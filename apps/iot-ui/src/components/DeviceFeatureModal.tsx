import { lazy, Suspense, useEffect, useId, useMemo, useState } from 'react';
import {
  Badge,
  Center,
  Group,
  Loader,
  Modal,
  Popover,
  Stack,
  Text,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../action';
import { createBatchMediaController, createBatchSender } from '../batchMedia';
import {
  capabilityLabelKey,
  hasCapability,
  type CapabilityId,
} from '../capabilities';
import {
  hasActiveMediaTasks,
  stopBatchTasks,
} from '../deviceBatch';
import type { DeviceEntry } from '../devices';
import { isSameOrigin } from '../endpoint';
import { useSessionFields } from '../hooks';
import { sessionFor } from '../hub';
import { displayDeviceTitle } from '../identity';
import { KNOWN_FIELDS, resolveManifest, supportsAction, type View } from '../manifest';
import { BACKED, type DeviceInfo, type DeviceState } from '../schemas';
import {
  canHoldServerStop,
  serverStopAction,
  type ServerStopMode,
} from '../serverInfo';
import {
  useDeviceSnapshot,
  type DeviceSession,
} from '../session';
import { mediaControllerFor } from '../mediaController';
import { CapabilityIcon } from './CapabilityIcon';
import { CommandFeedback } from './CommandFeedback';
import {
  reportFeedback,
  reportStopResults,
  StopTasksButton,
} from './DeviceControls';
import { LocalAccessNotice } from './LocalAccessNotice';
import { ServerPanel } from './ServerPanel';
import { ServerStopDialog, useServerStopConfirm, type ServerStopDialogMode } from './ServerStopDialog';

const DeviceWorkspace = lazy(() =>
  import('./DeviceWorkspace').then((module) => ({ default: module.DeviceWorkspace })),
);
const DisplaySectionContent = lazy(() =>
  import('./workspace/DisplayPanel').then((module) => ({
    default: module.DisplaySectionContent,
  })),
);
const MediaSectionContent = lazy(() =>
  import('./workspace/MediaPanel').then((module) => ({
    default: module.MediaSectionContent,
  })),
);
const AttitudePanel = lazy(() => import('./workspace/AttitudePanel'));
const SystemSectionContent = lazy(() =>
  import('./workspace/SystemPanel').then((module) => ({
    default: module.SystemSectionContent,
  })),
);

export interface FeatureAnchor {
  left: number;
  top: number;
  width: number;
  height: number;
}

export type DeviceFeatureModalTarget =
  | { kind: 'detail'; entry: DeviceEntry }
  | { kind: 'feature'; entry: DeviceEntry; capability: CapabilityId; anchor?: FeatureAnchor }
  | { kind: 'batch'; capability: CapabilityId; entries: readonly DeviceEntry[] };

const STOP_CAPABILITIES: readonly CapabilityId[] = [
  'playback',
  'audio',
  'camera',
  'recording',
];

const LOCAL_HINT_CAPABILITIES: readonly CapabilityId[] = [
  'playback',
  'audio',
  'camera',
  'recording',
];

const BATCH_MEDIA_CAPABILITIES: readonly CapabilityId[] = [
  'playback',
  'audio',
  'camera',
  'recording',
];

const WIDE_QUERY = '(min-width: 768px)';

function useWideViewport(): boolean {
  const [wide, setWide] = useState(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
      return true;
    }
    return window.matchMedia(WIDE_QUERY).matches;
  });
  useEffect(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
      return;
    }
    const media = window.matchMedia(WIDE_QUERY);
    const sync = () => setWide(media.matches);
    sync();
    if (typeof media.addEventListener === 'function') {
      media.addEventListener('change', sync);
      return () => media.removeEventListener('change', sync);
    }
    if (typeof media.addListener === 'function') {
      media.addListener(sync);
      return () => media.removeListener(sync);
    }
    return undefined;
  }, []);
  return wide;
}

function reportBatch(id: string, feedback: Parameters<typeof reportFeedback>[0]): void {
  reportFeedback(feedback, id);
}

function fallbackInfo(entry: DeviceEntry, snapshot: ReturnType<DeviceSession['getSnapshot']>): DeviceInfo {
  return (
    snapshot.device ?? {
      name: displayDeviceTitle(entry.id, entry.label),
      mac: entry.mac,
      setup: false,
      fw: '—',
      chip: '—',
      heap: 0,
      heapTotal: 0,
    }
  );
}

function PanelLoader() {
  return (
    <Center mih="20vh">
      <Loader size="sm" />
    </Center>
  );
}

function useBatchActivity(entries: readonly DeviceEntry[]): boolean {
  const [, setTick] = useState(0);
  const ids = entries.map((entry) => entry.id).join('\n');
  useEffect(() => {
    const notify = () => setTick((tick) => tick + 1);
    const unsubs: Array<() => void> = [];
    for (const entry of entries) {
      const session = sessionFor(entry);
      unsubs.push(session.subscribe(notify));
      unsubs.push(mediaControllerFor(session).subscribe(notify));
    }
    notify();
    return () => {
      for (const off of unsubs) {
        off();
      }
    };
    // Session and controller subscriptions stay stable while the target ids are unchanged.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ids]);
  return entries.some((entry) => {
    const session = sessionFor(entry);
    const snapshot = session.getSnapshot();
    return hasActiveMediaTasks(
      mediaControllerFor(session).getSnapshot(),
      snapshot.state,
    );
  });
}

function entrySupports(entry: DeviceEntry, capability: CapabilityId): boolean {
  const snapshot = sessionFor(entry).getSnapshot();
  return snapshot.state !== null && hasCapability(snapshot.state, capability);
}

function representativeEntry(
  entries: readonly DeviceEntry[],
  capability: CapabilityId,
): DeviceEntry {
  const withState = entries.filter((entry) => sessionFor(entry).getSnapshot().state !== null);
  return (
    withState.find((entry) => {
      const snapshot = sessionFor(entry).getSnapshot();
      return snapshot.status === 'open' && hasCapability(snapshot.state, capability);
    }) ??
    withState.find((entry) => hasCapability(sessionFor(entry).getSnapshot().state, capability)) ??
    withState[0] ??
    entries[0]!
  );
}

function featureBody({
  capability,
  entry,
  info,
  state,
  session,
  online,
  send,
  controller,
  localDisabled,
  sameOrigin,
  serverPauseUntil,
  onEdit,
  onRemove,
  views,
  canServerControl = true,
  canServerConfig = true,
  onRequestServerStop,
}: {
  capability: CapabilityId;
  entry: DeviceEntry;
  info: DeviceInfo;
  state: DeviceState;
  session: DeviceSession;
  online: boolean;
  send: ActionSender;
  controller?: ReturnType<typeof mediaControllerFor>;
  localDisabled?: boolean;
  sameOrigin: boolean;
  serverPauseUntil?: number | null;
  onEdit: () => void;
  onRemove: () => void;
  views?: readonly View[];
  canServerControl?: boolean;
  canServerConfig?: boolean;
  onRequestServerStop?: (mode: ServerStopMode) => void;
}) {
  switch (capability) {
    case 'screen':
      return (
        <DisplaySectionContent
          section="display-screen"
          state={state}
          send={send}
          online={online}
          views={views}
        />
      );
    case 'lamp':
      return (
        <DisplaySectionContent
          section="display-lamps"
          state={state}
          send={send}
          online={online}
          views={views}
        />
      );
    case 'motion':
      return <AttitudePanel state={state} />;
    case 'audio':
    case 'recording':
      return (
        <MediaSectionContent
          section="media-mic"
          session={session}
          state={state}
          history={session.history}
          send={send}
          online={online}
          controller={controller}
          localDisabled={localDisabled}
        />
      );
    case 'playback':
      return (
        <MediaSectionContent
          section="media-playback"
          session={session}
          state={state}
          history={session.history}
          send={send}
          online={online}
          controller={controller}
          localDisabled={localDisabled}
        />
      );
    case 'camera':
      return (
        <MediaSectionContent
          section="media-video"
          session={session}
          state={state}
          history={session.history}
          send={send}
          online={online}
          controller={controller}
          localDisabled={localDisabled}
        />
      );
    case 'network':
      return (
        <SystemSectionContent
          section="system-network"
          entry={entry}
          info={info}
          state={state}
          send={send}
          online={online}
          sameOrigin={sameOrigin}
          onEdit={onEdit}
          onRemove={onRemove}
        />
      );
    case 'server':
      return (
        <ServerPanel
          entry={entry}
          state={state}
          send={send}
          online={online}
          pauseUntil={serverPauseUntil}
          sameOrigin={sameOrigin}
          canControl={canServerControl}
          canConfig={canServerConfig}
          onRequestStop={onRequestServerStop ?? (() => undefined)}
        />
      );
  }
  return null;
}

function FeatureHeading({
  capability,
  title,
  status,
  label,
}: {
  capability: CapabilityId;
  title: string;
  status?: string;
  label?: string;
}) {
  const { t } = useTranslation();
  return (
    <Group gap="xs" wrap="nowrap" className="device-feature-heading">
      <CapabilityIcon id={capability} size={16} />
      <Text size="sm" fw={600} truncate>
        {label ?? title}
      </Text>
      {status ? (
        <span className={`status-pill status-${status}`}>
          <span className="status-dot" />
          {t(`connection.${status}`)}
        </span>
      ) : null}
    </Group>
  );
}

function SingleFeatureOverlay({
  entry,
  capability,
  anchor,
  onClose,
  onEdit,
  onRemove,
}: {
  entry: DeviceEntry;
  capability: CapabilityId;
  anchor?: FeatureAnchor;
  onClose: () => void;
  onEdit: (entry: DeviceEntry) => void;
  onRemove: (entry: DeviceEntry) => void;
}) {
  const { t } = useTranslation();
  const owner = useId();
  const wide = useWideViewport();
  const session = sessionFor(entry);
  const snapshot = useDeviceSnapshot(session);
  useSessionFields(session, [...KNOWN_FIELDS], `feature-modal:${owner}`);
  const state = snapshot.state;
  const info = fallbackInfo(entry, snapshot);
  const title = displayDeviceTitle(entry.id, entry.label, snapshot.device?.name);
  const status = snapshot.status;
  const online = status === 'open';
  const heading = `${t(capabilityLabelKey(capability))} · ${title}`;
  const resolved = useMemo(
    () => resolveManifest(snapshot.manifest, state),
    [snapshot.manifest, state],
  );
  const canServerControl = supportsAction(resolved, 'system', 'web');
  const canServerConfig = supportsAction(resolved, 'system', 'web-config');
  const selfHosted = entry.addresses.some((address) => isSameOrigin(address));
  const send: ActionSender = (action) => {
    if (!online) {
      reportFeedback('offline', entry.id);
      return false;
    }
    const ok = session.sendAction(action);
    reportFeedback(ok ? 'sent' : 'failed', entry.id);
    return ok;
  };
  const serverConfirm = useServerStopConfirm({
    state,
    selfHosted,
    onConfirm: (mode) => {
      send(serverStopAction(mode));
    },
  });
  const editEntry = () => {
    onClose();
    onEdit(entry);
  };
  const removeEntry = () => {
    onClose();
    onRemove(entry);
  };

  let body: React.ReactNode;
  if (!state) {
    body = status === 'disconnected' ? (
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
    );
  } else {
    body = (
      <Suspense fallback={<PanelLoader />}>
        {featureBody({
          capability,
          entry,
          info,
          state,
          session,
          online,
          send,
          sameOrigin: selfHosted,
          serverPauseUntil: snapshot.serverPauseUntil,
          onEdit: editEntry,
          onRemove: removeEntry,
          views: resolved.views,
          canServerControl,
          canServerConfig,
          onRequestServerStop: serverConfirm.request,
        })}
      </Suspense>
    );
  }

  const content = (
    <Stack gap={wide ? 8 : 'md'} className="device-feature-body">
      {wide ? (
        <Group
          justify="space-between"
          gap="xs"
          wrap="nowrap"
          className="device-feature-heading-row"
        >
          <FeatureHeading
            capability={capability}
            title={title}
            status={status}
            label={heading}
          />
          <CommandFeedback scope={entry.id} />
        </Group>
      ) : (
        <Group justify="space-between" gap="xs" className="device-feature-toolbar">
          <CommandFeedback scope={entry.id} />
        </Group>
      )}
      {body}
    </Stack>
  );

  if (wide) {
    const x = anchor ? anchor.left + anchor.width : 24;
    const y = anchor ? anchor.top + anchor.height : 24;
    return (
      <>
      <Popover
        opened
        onChange={(open) => {
          if (!open) {
            onClose();
          }
        }}
        position="bottom-end"
        offset={8}
        width={520}
        shadow="md"
        withinPortal
        closeOnClickOutside={!serverConfirm.asking}
        closeOnEscape={!serverConfirm.asking}
        hideDetached={false}
      >
        <Popover.Target>
          <span
            className="device-feature-anchor"
            aria-hidden
            style={{ position: 'fixed', left: x, top: y, width: 1, height: 1 }}
          />
        </Popover.Target>
        <Popover.Dropdown
          className="device-feature-popover"
          role="dialog"
          aria-label={heading}
        >
          {content}
        </Popover.Dropdown>
      </Popover>
      {serverConfirm.dialog}
      </>
    );
  }

  return (
    <>
    <Modal
      opened
      onClose={onClose}
      title={
        <FeatureHeading
          capability={capability}
          title={title}
          status={status}
          label={heading}
        />
      }
      centered
      size="xl"
      classNames={{
        content: 'deck-modal workspace-modal device-feature-modal',
        body: 'workspace-modal-body device-feature-modal-body',
      }}
    >
      {content}
    </Modal>
    {serverConfirm.dialog}
    </>
  );
}

function SingleDetailModal({
  entry,
  onClose,
  onEdit,
  onRemove,
}: {
  entry: DeviceEntry;
  onClose: () => void;
  onEdit: (entry: DeviceEntry) => void;
  onRemove: (entry: DeviceEntry) => void;
}) {
  const { t } = useTranslation();
  const session = sessionFor(entry);
  const snapshot = useDeviceSnapshot(session);
  const title = displayDeviceTitle(entry.id, entry.label, snapshot.device?.name);
  const status = snapshot.status;
  const editEntry = () => {
    onClose();
    onEdit(entry);
  };
  const removeEntry = () => {
    onClose();
    onRemove(entry);
  };
  return (
    <Modal
      opened
      onClose={onClose}
      title={
        <Group gap="xs" wrap="nowrap" className="device-feature-heading">
          <Text size="sm" fw={600} truncate>
            {title}
          </Text>
          <span className={`status-pill status-${status}`}>
            <span className="status-dot" />
            {t(`connection.${status}`)}
          </span>
        </Group>
      }
      centered
      size="xl"
      classNames={{ content: 'deck-modal workspace-modal', body: 'workspace-modal-body' }}
    >
      <Suspense fallback={<PanelLoader />}>
        <DeviceWorkspace
          entry={entry}
          onEdit={editEntry}
          onRemove={removeEntry}
        />
      </Suspense>
    </Modal>
  );
}

function BatchSummary({
  capability,
  state,
}: {
  capability: CapabilityId;
  state: DeviceState;
}) {
  const { t } = useTranslation();
  if (capability === 'motion' && (state.backed & BACKED.motion) !== 0) {
    const tilt = [0, 1, 2].map((index) => ((state.motion.tilt[index] ?? 0) / 10).toFixed(1));
    return (
      <Text size="xs" c="dimmed" className="mono">
        {state.motion.valid ? t('state.live') : t('state.stale')} · {t('state.roll')} {tilt[0]}° ·{' '}
        {t('state.pitch')} {tilt[1]}° · {t('state.yawRel')} {tilt[2]}°
      </Text>
    );
  }
  if (capability === 'network') {
    const link = state.link;
    return (
      <Text size="xs" c="dimmed" className="mono">
        {link.ssid || t('common.none')} · {link.rssi === null ? '—' : `${link.rssi} dBm`}
      </Text>
    );
  }
  return null;
}

function BatchTargetRow({
  entry,
  capability,
}: {
  entry: DeviceEntry;
  capability: CapabilityId;
}) {
  const { t } = useTranslation();
  const snapshot = useDeviceSnapshot(sessionFor(entry));
  const state = snapshot.state;
  const status = snapshot.status;
  const supported = state !== null && hasCapability(state, capability);
  const unsupported = state !== null && !supported;
  const title = displayDeviceTitle(entry.id, entry.label, snapshot.device?.name);
  const readOnly = capability === 'motion' || capability === 'network';

  return (
    <div className="device-feature-target" data-id={entry.id}>
      <Group justify="space-between" gap="xs" wrap="nowrap">
        <Text size="xs" fw={600} truncate>
          {title}
        </Text>
        <Group gap="xs" wrap="nowrap">
          {unsupported ? (
            <Badge size="xs" color="yellow" variant="light">
              {t('deviceFeedback.unsupported')}
            </Badge>
          ) : null}
          <span className={`status-pill status-${status}`}>
            <span className="status-dot" />
            {t(`connection.${status}`)}
          </span>
          <CommandFeedback scope={entry.id} />
        </Group>
      </Group>
      {readOnly && supported && state ? (
        <BatchSummary capability={capability} state={state} />
      ) : null}
    </div>
  );
}

function BatchFeatureModal({
  capability,
  entries,
  onClose,
}: {
  capability: CapabilityId;
  entries: readonly DeviceEntry[];
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const entry = representativeEntry(entries, capability);
  const session = sessionFor(entry);
  const snapshot = useDeviceSnapshot(session);
  const baseController = mediaControllerFor(session);
  const state = snapshot.state;
  const info = fallbackInfo(entry, snapshot);
  const featureLabel = t(capabilityLabelKey(capability));
  const ids = entries.map((item) => item.id).join('\n');
  const report = reportBatch;
  const send = useMemo(
    () => createBatchSender(entries, capability, report),
    // The selected ids and capability define the broadcast target set.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [ids, capability],
  );
  const controller = useMemo(
    () =>
      BATCH_MEDIA_CAPABILITIES.includes(capability)
        ? createBatchMediaController(baseController, entries, capability, report)
        : undefined,
    // Rebuild only when the target set or capability changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [baseController, ids, capability],
  );
  const anyOnline = entries.some(
    (item) => sessionFor(item).getSnapshot().status === 'open',
  );
  const stopApplicable = STOP_CAPABILITIES.includes(capability);
  const activeTasks = useBatchActivity(entries);
  const localHint = LOCAL_HINT_CAPABILITIES.includes(capability);
  const readOnly = capability === 'motion' || capability === 'network';
  const supportedTargets = entries.some((item) => entrySupports(item, capability));
  const online = anyOnline && supportedTargets;
  const stopScope = useId();
  const [serverStop, setServerStop] = useState<{
    kind: 'server' | 'tasks';
    mode: ServerStopDialogMode;
  } | null>(null);
  const batchResolved = useMemo(
    () => resolveManifest(snapshot.manifest, state),
    [snapshot.manifest, state],
  );
  const canServerControl = supportsAction(batchResolved, 'system', 'web');
  const canServerConfig = supportsAction(batchResolved, 'system', 'web-config');
  const servingStates = () =>
    entries
      .map((item) => sessionFor(item).getSnapshot().state)
      .filter((item): item is DeviceState => Boolean(item?.server?.serving));
  const stopModeFor = (states: DeviceState[], preferred?: ServerStopMode): ServerStopDialogMode => {
    if (preferred === 'pause') {
      return 'pause';
    }
    const holds = states.filter(canHoldServerStop).length;
    const pauses = states.length - holds;
    return holds > 0 && pauses > 0 ? 'mixed' : holds > 0 ? 'hold' : 'pause';
  };
  const requestServerStop = (mode: ServerStopMode) => {
    setServerStop({ kind: 'server', mode: stopModeFor(servingStates(), mode) });
  };
  const runStopSelected = () => {
    const feedback = stopBatchTasks(entries, capability);
    reportStopResults(feedback, stopScope);
  };
  const stopSelected = () => {
    const serving = servingStates();
    if (serving.length > 0) {
      setServerStop({ kind: 'tasks', mode: stopModeFor(serving) });
      return;
    }
    runStopSelected();
  };
  const confirmServerStop = () => {
    const pending = serverStop;
    setServerStop(null);
    if (!pending) {
      return;
    }
    if (pending.kind === 'server') {
      send(serverStopAction(pending.mode === 'pause' ? 'pause' : 'hold'));
    } else {
      runStopSelected();
    }
  };

  return (
    <Modal
      opened
      onClose={onClose}
      title={
        <Group gap="xs" wrap="nowrap" className="device-feature-heading">
          <CapabilityIcon id={capability} size={16} />
          <Text size="sm" fw={600} truncate>
            {t('deviceList.batchFeatureTitle', { feature: featureLabel, count: entries.length })}
          </Text>
        </Group>
      }
      centered
      size="xl"
      classNames={{
        content: 'deck-modal workspace-modal device-feature-batch-modal',
        body: 'workspace-modal-body device-feature-batch-body',
      }}
    >
      <Stack gap="md" className="device-feature-batch">
        <Group justify="space-between" gap="xs" className="device-feature-toolbar">
          {localHint ? (
            <Text size="xs" c="dimmed" className="device-feature-local-hint">
              {t('deviceList.batchLocalHint')}
            </Text>
          ) : (
            <span />
          )}
          {stopApplicable ? (
            <StopTasksButton
              scope={stopScope}
              disabled={!online || !activeTasks}
              onClick={stopSelected}
            />
          ) : null}
        </Group>
        {readOnly ? (
          <Text size="xs" c="dimmed">
            {t('deviceList.batchReadOnly')}
          </Text>
        ) : supportedTargets && state ? (
          <Suspense fallback={<PanelLoader />}>
            {featureBody({
              capability,
              entry,
              info,
              state,
              session,
              online,
              send,
              controller,
              localDisabled: localHint,
              sameOrigin: entry.addresses.some((address) => isSameOrigin(address)),
              serverPauseUntil: snapshot.serverPauseUntil,
              onEdit: () => undefined,
              onRemove: () => undefined,
              views: batchResolved.views,
              canServerControl,
              canServerConfig,
              onRequestServerStop: requestServerStop,
            })}
          </Suspense>
        ) : (
          <Text size="xs" c="dimmed">
            {t('deviceList.batchNoControls')}
          </Text>
        )}
        <Stack gap="xs" className="device-feature-targets">
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('deviceList.batchTargets')}
          </Text>
          {entries.map((item) => (
            <BatchTargetRow key={item.id} entry={item} capability={capability} />
          ))}
        </Stack>
      </Stack>
      <ServerStopDialog
        opened={serverStop !== null}
        mode={serverStop?.mode ?? 'pause'}
        selfHosted={entries.some((item) =>
          item.addresses.some((address) => isSameOrigin(address)),
        )}
        alsoStopsTasks={serverStop?.kind === 'tasks'}
        onCancel={() => setServerStop(null)}
        onConfirm={confirmServerStop}
      />
    </Modal>
  );
}

export function DeviceFeatureModal({
  target,
  onClose,
  onEdit,
  onRemove,
}: {
  target: DeviceFeatureModalTarget;
  onClose: () => void;
  onEdit: (entry: DeviceEntry) => void;
  onRemove: (entry: DeviceEntry) => void;
}) {
  if (target.kind === 'batch') {
    return (
      <BatchFeatureModal
        capability={target.capability}
        entries={target.entries}
        onClose={onClose}
      />
    );
  }
  if (target.kind === 'feature') {
    return (
      <SingleFeatureOverlay
        entry={target.entry}
        capability={target.capability}
        anchor={target.anchor}
        onClose={onClose}
        onEdit={onEdit}
        onRemove={onRemove}
      />
    );
  }
  return (
    <SingleDetailModal
      entry={target.entry}
      onClose={onClose}
      onEdit={onEdit}
      onRemove={onRemove}
    />
  );
}
