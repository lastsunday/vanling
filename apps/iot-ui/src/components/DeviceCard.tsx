import { lazy, Suspense, useEffect, useId, useMemo, useState, type DragEvent } from 'react';
import {
  ActionIcon,
  Button,
  Group,
  Loader,
  Menu,
  Modal,
  Stack,
  Text,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../action';
import { isSameOrigin } from '../endpoint';
import type { ServerStopMode } from '../serverInfo';
import type { DeviceEntry } from '../devices';
import { deviceStore } from '../devices';
import { useSessionFields } from '../hooks';
import { sessionFor } from '../hub';
import { displayDeviceTitle, shortDeviceId } from '../identity';
import { formatChipRevision } from '../deviceMetrics';
import { resolveManifest, supportsAction, SUMMARY_FIELDS } from '../manifest';
import {
  useMediaController,
  useMediaSnapshot,
  type MediaTask,
} from '../mediaController';
import type { DeviceInfo } from '../schemas';
import { availableSections, selectionForSection, type SectionId } from '../sections';
import { useDeviceSnapshot } from '../session';
import { useCardSectionPrefs, type ColumnMode, type DeviceViewPrefs } from '../layout';
import { CommandFeedback } from './CommandFeedback';
import { CopyValueButton } from './CopyValueButton';
import { DeviceCardSections } from './DeviceCardSections';
import { LocalAccessNotice } from './LocalAccessNotice';
import { DeviceTaskIndicator } from './DeviceTaskIndicator';
import { reportFeedback } from './DeviceControls';
import { useServerStopConfirm } from './ServerStopDialog';
import { CloseIcon, DragIcon, MoreIcon } from './Icons';
import type { RemoteForm } from '../remoteProtocol';

const RemoteMirrorPage = lazy(() =>
  import('../pages/RemoteMirrorPage').then((module) => ({ default: module.RemoteMirrorPage })),
);
const RemoteSemanticPage = lazy(() =>
  import('../pages/RemoteSemanticPage').then((module) => ({ default: module.RemoteSemanticPage })),
);
const RemoteScenePage = lazy(() =>
  import('../pages/RemoteScenePage').then((module) => ({ default: module.RemoteScenePage })),
);

const REMOTE_FORMS: readonly RemoteForm[] = ['mirror', 'semantic', 'scene'];

function fallbackInfo(entry: DeviceEntry): DeviceInfo {
  return {
    name: displayDeviceTitle(entry.id, entry.label),
    mac: entry.mac,
    setup: false,
    fw: '—',
    chip: '—',
    heap: 0,
    heapTotal: 0,
  };
}

export function DeviceCard({
  entry,
  index,
  total,
  dragging,
  dropTarget,
  onOpen,
  onEdit,
  onRemove,
  onMove,
  onDragStart,
  onDragEnd,
  onDragOver,
  onDrop,
}: {
  entry: DeviceEntry;
  index: number;
  total: number;
  dragging: boolean;
  dropTarget: boolean;
  onOpen: (selection?: string) => void;
  onEdit: () => void;
  onRemove: () => void;
  onMove: (delta: number) => void;
  onDragStart: (event: DragEvent<HTMLButtonElement>) => void;
  onDragEnd: () => void;
  onDragOver: (event: DragEvent<HTMLElement>) => void;
  onDrop: (event: DragEvent<HTMLElement>) => void;
}) {
  const { t } = useTranslation();
  const session = sessionFor(entry);
  const snapshot = useDeviceSnapshot(session);
  useSessionFields(session, [...SUMMARY_FIELDS], `summary:${entry.id}`);
  const controller = useMediaController(session);
  const media = useMediaSnapshot(controller);
  const resolved = useMemo(
    () => resolveManifest(snapshot.manifest, snapshot.state),
    [snapshot.manifest, snapshot.state],
  );
  const state = snapshot.state;
  const available = useMemo(() => availableSections(resolved, state), [resolved, state]);
  const { prefs, update } = useCardSectionPrefs(entry.id);
  const [activeId, setActiveId] = useState<SectionId | null>(null);
  const [remotePreview, setRemotePreview] = useState<RemoteForm | null>(null);
  const [rebootOpen, setRebootOpen] = useState(false);
  const previewId = useId();
  const title = displayDeviceTitle(entry.id, entry.label, snapshot.device?.name);
  const status = snapshot.status;
  const info = snapshot.device ?? fallbackInfo(entry);
  const chipRevision = formatChipRevision(
    state?.health.chipRevisionMajor,
    state?.health.chipRevisionMinor,
  );
  const online = status === 'open';
  const disconnected = status === 'disconnected';
  const canReboot = supportsAction(resolved, 'system', 'reboot');
  const canServerControl = supportsAction(resolved, 'system', 'web');
  const canServerConfig = supportsAction(resolved, 'system', 'web-config');
  const sameOrigin = entry.addresses.some((address) => isSameOrigin(address));
  const views = resolved.supported ? resolved.views : [];
  const remoteForms = REMOTE_FORMS.filter((form) => views.includes(form));
  useEffect(() => {
    if (remotePreview && !remoteForms.includes(remotePreview)) {
      setRemotePreview(null);
    }
  }, [remotePreview, remoteForms]);
  useEffect(() => {
    if (prefs.hidden) {
      setRemotePreview(null);
    }
  }, [prefs.hidden]);
  const toggleRemote = (form: RemoteForm) => {
    if (prefs.hidden) {
      setHidden(false);
    }
    setRemotePreview((current) => (current === form ? null : form));
  };
  const sendAction: ActionSender = (action) => {
    if (!online) {
      reportFeedback('offline', entry.id);
      return false;
    }
    const ok = session.sendAction(action);
    reportFeedback(ok ? 'sent' : 'failed', entry.id);
    return ok;
  };
  const stopTask = (task: MediaTask, mode?: ServerStopMode) => {
    controller.stopTask(task, mode);
    reportFeedback('stopped', entry.id);
  };
  const serverConfirm = useServerStopConfirm({
    state,
    selfHosted: sameOrigin,
    onConfirm: (mode) => stopTask('server', mode),
  });
  const stopFile = () => {
    controller.stopFile();
    reportFeedback('stopped', entry.id);
  };
  const stopAllTasks = (mode?: ServerStopMode) => {
    reportFeedback(controller.stopAllTasks(mode), entry.id);
  };
  const setHidden = (hidden: boolean) => {
    update((current) => ({ ...current, hidden }));
  };
  const activateSection = (id: SectionId) => {
    if (!available.includes(id)) {
      return;
    }
    if (prefs.hidden) {
      setHidden(false);
    }
    setActiveId((current) =>
      !prefs.hidden && current === id && !prefs.pinned.includes(id) ? null : id,
    );
  };
  const togglePin = (id: SectionId) => {
    if (!available.includes(id)) {
      return;
    }
    const wasPinned = prefs.pinned.includes(id);
    update((current) => {
      if (current.pinned.includes(id)) {
        return {
          ...current,
          pinned: current.pinned.filter((item) => item !== id),
          collapsed: current.collapsed.filter((item) => item !== id),
        };
      }
      return { ...current, pinned: [...current.pinned, id] };
    });
    if (wasPinned) {
      if (activeId === id) {
        setActiveId(null);
      }
    } else {
      setActiveId(id);
    }
  };
  const toggleCollapse = (id: SectionId) => {
    update((current) => ({
      ...current,
      collapsed: current.collapsed.includes(id)
        ? current.collapsed.filter((item) => item !== id)
        : [...current.collapsed, id],
    }));
  };
  const movePinned = (id: SectionId, delta: number) => {
    update((current) => {
      const order = current.pinned.filter((item) =>
        available.includes(item as SectionId),
      );
      const at = order.indexOf(id);
      const target = at + delta;
      if (at < 0 || target < 0 || target >= order.length) {
        return current;
      }
      const next = [...order];
      const moved = next[at]!;
      next[at] = next[target]!;
      next[target] = moved;
      const stale = current.pinned.filter(
        (item) => !available.includes(item as SectionId),
      );
      return { ...current, pinned: [...next, ...stale] };
    });
  };
  const reorderPinned = (source: SectionId, target: SectionId) => {
    update((current) => {
      const order = current.pinned.filter((item) =>
        available.includes(item as SectionId),
      );
      const from = order.indexOf(source);
      const to = order.indexOf(target);
      if (from < 0 || to < 0 || from === to) {
        return current;
      }
      const next = [...order];
      const [moved] = next.splice(from, 1);
      if (!moved) {
        return current;
      }
      next.splice(to, 0, moved);
      const stale = current.pinned.filter(
        (item) => !available.includes(item as SectionId),
      );
      return { ...current, pinned: [...next, ...stale] };
    });
  };
  const classes = [
    'device-card',
    status === 'open' ? 'online' : '',
    dragging ? 'dragging' : '',
    dropTarget ? 'drop-target' : '',
  ]
    .filter(Boolean)
    .join(' ');

  const visibleRemotePreview = prefs.hidden ? null : remotePreview;
  const remotePreviewNode = visibleRemotePreview ? (
    <section
      id={`${previewId}-${visibleRemotePreview}`}
      className="device-card-remote-preview"
      data-remote-view={visibleRemotePreview}
      aria-label={t(`nav.${visibleRemotePreview}`)}
    >
      <div className="device-card-remote-preview-head">
        <span className="device-card-remote-preview-title">
          {t(`remote.${visibleRemotePreview}.title`)}
        </span>
        <Group gap={4} wrap="nowrap">
          <Button
            size="compact-xs"
            variant="light"
            onClick={() => onOpen(visibleRemotePreview)}
          >
            {t('device.openPage')}
          </Button>
          <ActionIcon
            size="sm"
            variant="subtle"
            color="gray"
            aria-label={t('device.closePreview')}
            title={t('device.closePreview')}
            onClick={() => setRemotePreview(null)}
          >
            <CloseIcon size={14} />
          </ActionIcon>
        </Group>
      </div>
      <Suspense
        fallback={
          <div className="device-card-remote-loading">
            <Loader size="sm" />
          </div>
        }
      >
        {visibleRemotePreview === 'mirror' ? (
          <RemoteMirrorPage entry={entry} compact />
        ) : visibleRemotePreview === 'semantic' ? (
          <RemoteSemanticPage entry={entry} compact />
        ) : (
          <RemoteScenePage entry={entry} compact />
        )}
      </Suspense>
    </section>
  ) : null;

  return (
    <article
      className={classes}
      data-id={entry.id}
      onDragOver={onDragOver}
      onDrop={onDrop}
    >
      <div className="device-card-top">
        <button
          type="button"
          className="device-card-handle"
          draggable
          aria-label={t('device.drag', { name: title })}
          title={t('device.drag', { name: title })}
          onDragStart={onDragStart}
          onDragEnd={onDragEnd}
        >
          <DragIcon size={16} />
        </button>

        <div className="device-card-main">
          <div className="device-card-head">
            <span className={`status-pill status-${status}`}>
              <span className="status-dot" />
              {t(`connection.${status}`)}
            </span>
            <span className="device-card-title">
              <span className="device-card-name">{title}</span>
              <span className="device-card-id-row">
                <span
                  className="device-card-id mono"
                  title={entry.id}
                  aria-label={`${t('device.deviceId')} ${entry.id}`}
                >
                  {shortDeviceId(entry.id)}
                </span>
                <CopyValueButton value={entry.id} />
              </span>
            </span>
            <span className="device-card-meta mono">
              {snapshot.device?.chip ?? '—'} {t('diagnostics.revisionShort')} {chipRevision} ·{' '}
              {snapshot.device?.fw ?? '—'}
            </span>
          </div>
        </div>

        {state ? (
          <div className="device-card-actions">
            <CommandFeedback scope={entry.id} />
            <DeviceTaskIndicator
              media={media}
              state={state}
              online={online}
              onStopTask={stopTask}
              onStopFile={stopFile}
              onStopAll={stopAllTasks}
              selfHosted={sameOrigin}
            />
          </div>
        ) : null}

        <Menu position="bottom-end" withinPortal>
          <Menu.Target>
            <ActionIcon
              variant="subtle"
              color="gray"
              size="sm"
              className="device-card-menu"
              aria-label={`${t('device.more')} ${title}`}
            >
              <MoreIcon size={16} />
            </ActionIcon>
          </Menu.Target>
          <Menu.Dropdown>
            <Menu.Item onClick={() => onOpen(selectionForSection(activeId))}>
              {t('device.openPage')}
            </Menu.Item>
            <Menu.Divider />
            <Menu.Item
              onClick={() => {
                if (disconnected) {
                  session.reconnect();
                } else {
                  session.disconnect();
                }
              }}
            >
              {t(disconnected ? 'device.reconnect' : 'device.disconnect')}
            </Menu.Item>
            {canReboot ? (
              <Menu.Item disabled={!online} onClick={() => setRebootOpen(true)}>
                {t('device.reboot')}
              </Menu.Item>
            ) : null}
            <Menu.Divider />
            <Menu.Item onClick={onEdit}>{t('device.edit')}</Menu.Item>
            <Menu.Item disabled={index === 0} onClick={() => onMove(-1)}>
              {t('device.moveUp')}
            </Menu.Item>
            <Menu.Item disabled={index === total - 1} onClick={() => onMove(1)}>
              {t('device.moveDown')}
            </Menu.Item>
            <Menu.Divider />
            <Menu.Item color="red" onClick={onRemove}>
              {t('device.remove')}
            </Menu.Item>
          </Menu.Dropdown>
        </Menu>
      </div>


      {state ? (
        <DeviceCardSections
          entry={entry}
          info={info}
          state={state}
          history={session.history}
          session={session}
          media={media}
          updatedAt={snapshot.updatedAt}
          online={online}
          views={views}
          available={available}
          remoteForms={remoteForms}
          remotePreview={visibleRemotePreview}
          onToggleRemote={toggleRemote}
          remotePreviewId={previewId}
          remotePreviewNode={remotePreviewNode}
          activeId={activeId}
          status={status}
          provisional={snapshot.device === null}
          serverPauseUntil={snapshot.serverPauseUntil}
          prefs={prefs}
          onActivate={activateSection}
          onTogglePin={togglePin}
          onToggleCollapse={toggleCollapse}
          onMovePinned={movePinned}
          onReorderPinned={reorderPinned}
          onSetHidden={setHidden}
          onEdit={onEdit}
          onRemove={onRemove}
          onOpenAttitude={() => onOpen(selectionForSection('attitude'))}
          canServerControl={canServerControl}
          canServerConfig={canServerConfig}
          onRequestServerStop={serverConfirm.request}
          send={sendAction}
        />
      ) : (
        <div className="device-card-summary">
          {disconnected ? (
            <Text size="xs" c="dimmed">
              {t('device.disconnectedHint')}
            </Text>
          ) : snapshot.localPermission ? (
            <LocalAccessNotice
              permission={snapshot.localPermission}
              onAuthorize={() => session.authorize()}
              compact
            />
          ) : (
            <Text size="xs" c="dimmed">
              {t('connection.connecting')}
            </Text>
          )}
        </div>
      )}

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
                sendAction({ op: 'system', action: 'reboot' });
              }}
            >
              {t('device.rebootConfirm')}
            </Button>
          </Group>
        </Stack>
      </Modal>
      {serverConfirm.dialog}
    </article>
  );
}

export function DevicesView({
  entries,
  prefs,
  setColumns,
  onOpen,
  onAdd,
  onEdit,
  onRemove,
}: {
  entries: readonly DeviceEntry[];
  prefs: DeviceViewPrefs;
  setColumns: (columns: ColumnMode) => void;
  onOpen: (entry: DeviceEntry, selection?: string) => void;
  onAdd: () => void;
  onEdit: (entry: DeviceEntry) => void;
  onRemove: (entry: DeviceEntry) => void;
}) {
  const { t } = useTranslation();
  const [drag, setDrag] = useState<string | null>(null);
  const [over, setOver] = useState<string | null>(null);

  const clearDrag = () => {
    setDrag(null);
    setOver(null);
  };

  const startDrag = (event: DragEvent<HTMLButtonElement>, entry: DeviceEntry) => {
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'move';
      event.dataTransfer.setData('text/plain', entry.id);
    }
    setDrag(entry.id);
  };

  const dragOver = (event: DragEvent<HTMLElement>, entry: DeviceEntry) => {
    if (!drag || drag === entry.id) {
      return;
    }
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = 'move';
    }
    if (over !== entry.id) {
      setOver(entry.id);
    }
  };

  const drop = (event: DragEvent<HTMLElement>, entry: DeviceEntry) => {
    event.preventDefault();
    const source = drag ?? event.dataTransfer?.getData('text/plain') ?? '';
    if (source && source !== entry.id) {
      deviceStore.place(source, entry.id);
    }
    clearDrag();
  };

  return (
    <Stack gap="md" className="devices-view">
      {entries.length > 0 ? (
        <div className="grid-toolbar" role="toolbar" aria-label={t('device.columnsLabel')}>
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('device.columnsLabel')}
          </Text>
          <div className="grid-columns" role="group" aria-label={t('device.columnsLabel')}>
            {(['auto', '1', '2', '3', '4'] as const).map((mode) => (
              <button
                key={mode}
                type="button"
                className={`grid-column-btn${prefs.columns === mode ? ' active' : ''}`}
                aria-pressed={prefs.columns === mode}
                onClick={() => setColumns(mode)}
              >
                {t(`device.columnsMode.${mode}`)}
              </button>
            ))}
          </div>
        </div>
      ) : null}

      {entries.length === 0 ? (
        <section className="panel empty-state">
          <Text className="view-title">{t('device.emptyTitle')}</Text>
          <Text size="sm" c="dimmed" maw={460}>
            {t('device.emptyHint')}
          </Text>
          <Button onClick={onAdd}>{t('device.add')}</Button>
        </section>
      ) : (
        <div className="device-grid" data-columns={prefs.columns}>
          {entries.map((entry, index) => (
            <DeviceCard
              key={entry.id}
              entry={entry}
              index={index}
              total={entries.length}
              dragging={drag === entry.id}
              dropTarget={over === entry.id && drag !== entry.id}
              onOpen={(selection) => onOpen(entry, selection)}
              onEdit={() => onEdit(entry)}
              onRemove={() => onRemove(entry)}
              onMove={(delta) => deviceStore.move(entry.id, delta)}
              onDragStart={(event) => startDrag(event, entry)}
              onDragEnd={clearDrag}
              onDragOver={(event) => dragOver(event, entry)}
              onDrop={(event) => drop(event, entry)}
            />
          ))}
        </div>
      )}
    </Stack>
  );
}
