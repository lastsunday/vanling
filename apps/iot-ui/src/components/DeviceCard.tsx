import { useMemo, useState, type DragEvent } from 'react';
import {
  ActionIcon,
  Affix,
  Button,
  Menu,
  Popover,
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
import { BACKED, ROLE_LAMP, ROLE_SCREEN, type Action, type DeviceInfo, type DeviceState } from '../schemas';
import { availableSections, selectionForSection, type SectionId } from '../sections';
import { useDeviceSnapshot, type DeviceSession } from '../session';
import { flashFeedback } from '../feedback';
import { useCardSectionPrefs, useGridPrefs, type CardSize } from '../layout';
import { CommandFeedback } from './CommandFeedback';
import { DeviceCapabilities } from './DeviceCapabilities';
import { DeviceCardSections } from './DeviceCardSections';
import { DeviceFacts } from './DeviceFacts';
import { DeviceSummaryActions } from './DeviceSummaryActions';
import { DeviceTaskIndicator } from './DeviceTaskIndicator';
import { reportFeedback } from './DeviceControls';
import {
  DragIcon,
  InfoIcon,
  MoreIcon,
  PlusIcon,
} from './Icons';
import { Sparkline } from './Sparkline';

const SIZES: readonly CardSize[] = ['half', 'wide', 'full', 'compact'];

function shortHost(address: string): string {
  try {
    return new URL(address).host;
  } catch {
    return address;
  }
}

function kib(bytes: number): string {
  return `${Math.round(bytes / 1024)} KiB`;
}

function duration(seconds: number): string {
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const rest = seconds % 60;
  return hours > 0 ? `${hours}h ${minutes}m` : minutes > 0 ? `${minutes}m ${rest}s` : `${rest}s`;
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

function CardSummary({
  entry,
  info,
  state,
  session,
  manifestVersion,
  size,
}: {
  entry: DeviceEntry;
  info: DeviceInfo;
  state: DeviceState;
  session: DeviceSession;
  manifestVersion: number;
  size: CardSize;
}) {
  const { t } = useTranslation();
  const samples = session.history.ring.toArray();
  const link = state.link;
  const health = state.health;
  const heapValues = samples.map((sample) => sample.heapFree);
  const rssiValues = samples
    .map((sample) => sample.rssi)
    .filter((value): value is number => value !== null);
  const levelValues = samples.map((sample) => sample.level);
  const total = info.heapTotal;
  const used = Math.max(total - health.heapFree, 0);
  const usedPct = total > 0 ? Math.min((used * 100) / total, 100) : 0;
  const rssi = link.rssi;
  const lastRssi = rssiValues[rssiValues.length - 1];

  return (
    <div className="device-card-summary" data-size={size}>
      <section className="card-overview" aria-label={t('device.telemetry')}>
        <div className="card-overview-head">
          <div className="card-identity mono">
            <span>{info.chip}</span>
            <span aria-hidden>·</span>
            <span>{info.fw}</span>
            <span aria-hidden>·</span>
            <span>{state.page.name || t('common.none')}</span>
            <span aria-hidden>·</span>
            <span>{link.ssid || t('common.none')}</span>
          </div>
          <Popover position="bottom-end" offset={6} shadow="md" withinPortal hideDetached={false} width={460}>
            <Popover.Target>
              <ActionIcon
                size="xs"
                variant="subtle"
                color="gray"
                aria-label={t('device.info')}
                title={t('device.info')}
              >
                <InfoIcon size={14} />
              </ActionIcon>
            </Popover.Target>
            <Popover.Dropdown className="card-popover card-facts-popover">
              <DeviceFacts
                entry={entry}
                info={info}
                state={state}
                manifestVersion={manifestVersion}
              />
            </Popover.Dropdown>
          </Popover>
        </div>
        <div className="card-capabilities">
          <DeviceCapabilities state={state} compact />
        </div>
        <div className="card-metrics">
          <div className="card-metric">
            <span className="metric-label">{t('system.heap')}</span>
            <span className="metric-value mono">
              {kib(used)}
              <span className="metric-sub"> / {kib(total)}</span>
            </span>
            <div className="meter card-metric-meter" aria-hidden>
              <div className="meter-fill" style={{ width: `${usedPct}%` }} />
            </div>
            <Sparkline
              values={heapValues}
              height={14}
              label={t('system.heapFree')}
              color="var(--deck-accent)"
            />
          </div>
          <div className="card-metric">
            <span className="metric-label">{t('link.signal')}</span>
            <span className="metric-value mono">{rssi === null ? '—' : `${rssi} dBm`}</span>
            <Sparkline
              values={rssiValues}
              height={14}
              min={-95}
              max={-30}
              label={t('link.signal')}
              color={lastRssi !== undefined && lastRssi < -70 ? 'var(--deck-warn)' : 'var(--deck-ok)'}
            />
          </div>
          <div className="card-metric">
            <span className="metric-label">{t('overview.level')}</span>
            <span className="metric-value mono">{state.level} LSB</span>
            <Sparkline
              values={levelValues}
              height={14}
              label={t('overview.level')}
              color="var(--deck-warn)"
            />
          </div>
          <div className="card-metric">
            <span className="metric-label">{t('system.uptime')}</span>
            <span className="metric-value mono">{duration(health.uptime)}</span>
            <span className="card-metric-note mono">
              {t('overview.dropped')} {state.dropped} · {t('system.served')} {health.served}
            </span>
          </div>
        </div>
      </section>

    </div>
  );
}

export function DeviceCard({
  entry,
  index,
  total,
  size = 'half',
  dragging,
  dropTarget,
  onOpen,
  onEdit,
  onRemove,
  onMove,
  onSize,
  onDragStart,
  onDragEnd,
  onDragOver,
  onDrop,
}: {
  entry: DeviceEntry;
  index: number;
  total: number;
  size?: CardSize;
  dragging: boolean;
  dropTarget: boolean;
  onOpen: (selection?: string) => void;
  onEdit: () => void;
  onRemove: () => void;
  onMove: (delta: number) => void;
  onSize?: (size: CardSize) => void;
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
  const manifestVersion = snapshot.manifest?.version ?? resolved.version;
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
  const openAudio = () => openFirst(['media-playback', 'media-capture', 'media-recordings']);
  const openCamera = () => {
    if (online) {
      controller.setDeviceVideo(true);
    }
    openFirst(['media-device-camera', 'media-browser-camera']);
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
    `size-${size}`,
    dragging ? 'dragging' : '',
    dropTarget ? 'drop-target' : '',
  ]
    .filter(Boolean)
    .join(' ');

  return (
    <article
      className={classes}
      data-address={entry.address}
      data-size={size}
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
              onVolume={(volume) => controller.setDeviceVolume(volume)}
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
            {onSize ? (
              <>
                <Menu.Divider />
                <Menu.Label>{t('device.sizeLabel')}</Menu.Label>
                {SIZES.map((option) => (
                  <Menu.Item
                    key={option}
                    onClick={() => onSize(option)}
                    aria-checked={size === option}
                    fw={size === option ? 600 : undefined}
                  >
                    {size === option ? '✓ ' : ''}
                    {t(`device.size.${option}`)}
                  </Menu.Item>
                ))}
              </>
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
        <>
          <CardSummary
            entry={entry}
            info={info}
            state={state}
            session={session}
            manifestVersion={manifestVersion}
            size={size}
          />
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
        </>
      ) : (
        <div className="device-card-summary">
          <Text size="xs" c="dimmed">
            {t('connection.connecting')}
          </Text>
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
  const { prefs, setColumns, setSize } = useGridPrefs();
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
              size={prefs.sizes[entry.address] ?? 'half'}
              dragging={drag === entry.address}
              dropTarget={over === entry.address && drag !== entry.address}
              onOpen={(selection) => onOpen(entry, selection)}
              onEdit={() => onEdit(entry)}
              onRemove={() => onRemove(entry)}
              onMove={(delta) => deviceStore.move(entry.address, delta)}
              onSize={(size) => setSize(entry.address, size)}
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
