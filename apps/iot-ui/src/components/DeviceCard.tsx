import { useMemo, useState, type DragEvent } from 'react';
import {
  ActionIcon,
  Affix,
  Button,
  Menu,
  Stack,
  Text,
  Tooltip,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../action';
import type { DeviceEntry } from '../devices';
import { deviceStore } from '../devices';
import { useSessionFields } from '../hooks';
import { sessionFor } from '../hub';
import { resolveManifest, SUMMARY_FIELDS } from '../manifest';
import {
  activeMediaTasks,
  useMediaController,
  useMediaSnapshot,
  type MediaTask,
} from '../mediaController';
import { BACKED, ROLE_LAMP, ROLE_SCREEN, type Action, type DeviceInfo } from '../schemas';
import { availableSections, selectionForSection, type SectionId } from '../sections';
import { useDeviceSnapshot } from '../session';
import { flashFeedback } from '../feedback';
import { useCardSectionPrefs, useGridPrefs } from '../layout';
import { CommandFeedback } from './CommandFeedback';
import { DeviceCardSections } from './DeviceCardSections';
import { LocalAccessNotice } from './LocalAccessNotice';
import { DeviceSummaryActions } from './DeviceSummaryActions';
import { DeviceTaskIndicator } from './DeviceTaskIndicator';
import { reportFeedback } from './DeviceControls';
import { DragIcon, MoreIcon, PlusIcon } from './Icons';

function shortHost(address: string): string {
  try {
    return new URL(address).host;
  } catch {
    return address;
  }
}

function fallbackInfo(entry: DeviceEntry): DeviceInfo {
  return {
    name: entry.label || shortHost(entry.address),
    mac: '—',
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
  useSessionFields(session, [...SUMMARY_FIELDS], `summary:${entry.address}`);
  const controller = useMediaController(session);
  const media = useMediaSnapshot(controller);
  const resolved = useMemo(
    () => resolveManifest(snapshot.manifest, snapshot.state),
    [snapshot.manifest, snapshot.state],
  );
  const state = snapshot.state;
  const available = useMemo(() => availableSections(resolved, state), [resolved, state]);
  const { prefs, update } = useCardSectionPrefs(entry.address);
  const [activeId, setActiveId] = useState<SectionId | null>(null);
  const title = entry.label || snapshot.device?.name || shortHost(entry.address);
  const status = snapshot.status;
  const info = snapshot.device ?? fallbackInfo(entry);
  const online = status === 'open';
  const views = resolved.supported ? resolved.views : [];
  const canAudio = Boolean(state) && views.includes('audio') && (state!.backed & BACKED.audio) !== 0;
  const canCamera =
    Boolean(state) && views.includes('camera') && (state!.backed & BACKED.camera) !== 0;
  const canRecord = Boolean(state) && (state!.backed & BACKED.recording) !== 0;
  const canBacklight =
    Boolean(state) && views.includes('display') && state!.roles.includes(ROLE_SCREEN);
  const canBrightness =
    Boolean(state) && views.includes('rgb') && state!.roles.includes(ROLE_LAMP);
  const address = entry.address;
  const send = (actions: Action[]) => {
    if (!online) {
      reportFeedback('offline', address);
      return;
    }
    if (actions.length === 0) {
      reportFeedback('unsupported', address);
      return;
    }
    let ok = true;
    for (const action of actions) {
      ok = session.sendAction(action) && ok;
    }
    reportFeedback(ok ? 'sent' : 'failed', address);
  };
  const sendAction: ActionSender = (action) => {
    if (!online) {
      reportFeedback('offline', address);
      return;
    }
    const ok = session.sendAction(action);
    reportFeedback(ok ? 'sent' : 'failed', address);
  };
  const stopTask = (task: MediaTask) => {
    controller.stopTask(task);
    reportFeedback('stopped', address);
  };
  const stopFile = () => {
    controller.stopFile();
    reportFeedback('stopped', address);
  };
  const stopAllTasks = () => {
    if (state) {
      for (const task of activeMediaTasks(media, state)) {
        if (task !== 'file') {
          controller.stopTask(task);
        }
      }
    }
    if (media.filePlaying || media.filePosition > 0) {
      controller.stopFile();
    }
    reportFeedback('stopped', address);
  };
  const setHidden = (hidden: boolean) => {
    update((current) => ({ ...current, hidden }));
  };
  const openFirst = (candidates: readonly SectionId[]) => {
    const next = candidates.find((id) => available.includes(id));
    if (next) {
      if (prefs.hidden) {
        setHidden(false);
      }
      setActiveId(next);
    }
    return next;
  };
  const openAudio = () => openFirst(['media-playback', 'media-mic']);
  const openCamera = () => {
    if (online) {
      controller.setDeviceVideo(true);
    }
    openFirst(['media-video']);
  };
  const openDisplay = () => openFirst(['display-screen', 'display-lamps']);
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
  const toggleRecording = () => {
    if (!online) {
      reportFeedback('offline', address);
      return;
    }
    const ok = media.deviceRecording ? controller.stopRecording() : controller.startRecording();
    if (!ok) {
      reportFeedback('failed', address);
      return;
    }
    flashFeedback(
      address,
      media.deviceRecording ? 'media.recordingStopped' : 'media.recordingStarted',
      'ok',
    );
  };
  const classes = [
    'device-card',
    status === 'open' ? 'online' : '',
    dragging ? 'dragging' : '',
    dropTarget ? 'drop-target' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <article
      className={classes}
      data-address={entry.address}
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
              <span className="device-card-address mono">{entry.address}</span>
            </span>
            <span className="device-card-meta mono">
              {snapshot.device?.chip ?? '—'} · {snapshot.device?.fw ?? '—'}
            </span>
          </div>
        </div>

        {state ? (
          <div className="device-card-actions">
            <CommandFeedback scope={entry.address} />
            <DeviceTaskIndicator
              media={media}
              state={state}
              history={session.history}
              online={online}
              onStopTask={stopTask}
              onStopFile={stopFile}
              onStopAll={stopAllTasks}
            />
            <DeviceSummaryActions
              state={state}
              online={online}
              canAudio={canAudio}
              canCamera={canCamera}
              canBacklight={canBacklight}
              canBrightness={canBrightness}
              canRecord={canRecord}
              recording={media.deviceRecording}
              onSend={send}
              onOpen={(selection) => {
                if (selection === 'audio') {
                  openAudio();
                } else if (selection === 'camera') {
                  openCamera();
                } else {
                  openDisplay();
                }
              }}
              onCamera={openCamera}
              onRecord={toggleRecording}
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
          online={online}
          views={views}
          available={available}
          activeId={activeId}
          prefs={prefs}
          media={media}
          onActivate={activateSection}
          onTogglePin={togglePin}
          onToggleCollapse={toggleCollapse}
          onMovePinned={movePinned}
          onReorderPinned={reorderPinned}
          onSetHidden={setHidden}
          onEdit={onEdit}
          onRemove={onRemove}
          send={sendAction}
        />
      ) : (
        <div className="device-card-summary">
          {snapshot.localPermission ? (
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
    </article>
  );
}

export function DevicesView({
  entries,
  onOpen,
  onAdd,
  onEdit,
  onRemove,
}: {
  entries: readonly DeviceEntry[];
  onOpen: (entry: DeviceEntry, selection?: string) => void;
  onAdd: () => void;
  onEdit: (entry: DeviceEntry) => void;
  onRemove: (entry: DeviceEntry) => void;
}) {
  const { t } = useTranslation();
  const { prefs, setColumns } = useGridPrefs();
  const [drag, setDrag] = useState<string | null>(null);
  const [over, setOver] = useState<string | null>(null);

  const clearDrag = () => {
    setDrag(null);
    setOver(null);
  };

  const startDrag = (event: DragEvent<HTMLButtonElement>, entry: DeviceEntry) => {
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'move';
      event.dataTransfer.setData('text/plain', entry.address);
    }
    setDrag(entry.address);
  };

  const dragOver = (event: DragEvent<HTMLElement>, entry: DeviceEntry) => {
    if (!drag || drag === entry.address) {
      return;
    }
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = 'move';
    }
    if (over !== entry.address) {
      setOver(entry.address);
    }
  };

  const drop = (event: DragEvent<HTMLElement>, entry: DeviceEntry) => {
    event.preventDefault();
    const source = drag ?? event.dataTransfer?.getData('text/plain') ?? '';
    if (source && source !== entry.address) {
      deviceStore.place(source, entry.address);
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
              key={entry.address}
              entry={entry}
              index={index}
              total={entries.length}
              dragging={drag === entry.address}
              dropTarget={over === entry.address && drag !== entry.address}
              onOpen={(selection) => onOpen(entry, selection)}
              onEdit={() => onEdit(entry)}
              onRemove={() => onRemove(entry)}
              onMove={(delta) => deviceStore.move(entry.address, delta)}
              onDragStart={(event) => startDrag(event, entry)}
              onDragEnd={clearDrag}
              onDragOver={(event) => dragOver(event, entry)}
              onDrop={(event) => drop(event, entry)}
            />
          ))}
        </div>
      )}

      {entries.length > 0 ? (
        <Affix position={{ bottom: 24, right: 24 }} zIndex={90} className="device-add-affix">
          <Tooltip label={t('device.add')}>
            <ActionIcon
              size="xl"
              radius="xl"
              variant="default"
              color="gray"
              aria-label={t('device.add')}
              className="device-add-fab"
              onClick={onAdd}
            >
              <PlusIcon size={22} />
            </ActionIcon>
          </Tooltip>
        </Affix>
      ) : null}
    </Stack>
  );
}
