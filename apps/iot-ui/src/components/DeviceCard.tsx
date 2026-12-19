import { lazy, Suspense, useMemo, useState, type DragEvent } from 'react';
import {
  ActionIcon,
  Affix,
  Button,
  Center,
  Drawer,
  Group,
  Loader,
  Menu,
  Modal,
  Stack,
  Text,
  Tooltip,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { deviceStore } from '../devices';
import { useSessionFields } from '../hooks';
import { sessionFor } from '../hub';
import { resolveManifest, SUMMARY_FIELDS } from '../manifest';
import {
  activeMediaTasks,
  useMediaController,
  useMediaSnapshot,
} from '../mediaController';
import { normalizeSelection } from '../manifest';
import { BACKED, ROLE_LAMP, ROLE_SCREEN, type Action, type DeviceInfo } from '../schemas';
import { useDeviceSnapshot } from '../session';
import { notify } from '../toast';
import { useGridPrefs, type CardSize } from '../layout';
import { DeviceFacts } from './DeviceFacts';
import { DeviceMotionSummary } from './DeviceMotionSummary';
import { DeviceSummaryActions } from './DeviceSummaryActions';
import { DeviceTaskStatus } from './DeviceTaskStatus';
import { reportFeedback } from './DeviceControls';
import { ChevronDownIcon, DragIcon, MoreIcon, PlusIcon } from './Icons';
import { Sparkline } from './Sparkline';

const DeviceWorkspace = lazy(() =>
  import('./DeviceWorkspace').then((module) => ({ default: module.DeviceWorkspace })),
);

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
  onOpenWorkspace,
}: {
  entry: DeviceEntry;
  onOpenWorkspace: (selection: string) => void;
}) {
  const { t } = useTranslation();
  const session = sessionFor(entry);
  const snapshot = useDeviceSnapshot(session);
  const controller = useMediaController(session);
  const media = useMediaSnapshot(controller);
  const resolved = useMemo(
    () => resolveManifest(snapshot.manifest, snapshot.state),
    [snapshot.manifest, snapshot.state],
  );
  const online = snapshot.status === 'open';
  const state = snapshot.state;
  const samples = session.history.ring.toArray();
  const heapValues = samples.map((sample) => sample.heapFree);
  const rssiValues = samples
    .map((sample) => sample.rssi)
    .filter((value): value is number => value !== null);
  const levelValues = samples.map((sample) => sample.level);

  if (!state) {
    return (
      <div className="device-card-summary">
        <Text size="xs" c="dimmed">
          {t('connection.connecting')}
        </Text>
      </div>
    );
  }

  const info = snapshot.device ?? fallbackInfo(entry);
  const total = info.heapTotal;
  const used = Math.max(total - state.health.heapFree, 0);
  const usedPct = total > 0 ? Math.min((used * 100) / total, 100) : 0;
  const rssi = state.link.rssi;
  const hasMotion = (state.backed & BACKED.motion) !== 0;
  const views = resolved.supported ? resolved.views : [];
  const canAudio = views.includes('audio') && (state.backed & BACKED.audio) !== 0;
  const canCamera = views.includes('camera') && (state.backed & BACKED.camera) !== 0;
  const canRecord = (state.backed & BACKED.recording) !== 0;
  const canBacklight =
    views.includes('display') && state.roles.includes(ROLE_SCREEN);
  const canBrightness = views.includes('rgb') && state.roles.includes(ROLE_LAMP);

  const send = (actions: Action[]) => {
    if (!online) {
      reportFeedback('offline');
      return;
    }
    if (actions.length === 0) {
      reportFeedback('unsupported');
      return;
    }
    let ok = true;
    for (const action of actions) {
      ok = session.sendAction(action) && ok;
    }
    reportFeedback(ok ? 'sent' : 'failed');
  };

  const stopTask = (task: Parameters<typeof controller.stopTask>[0]) => {
    controller.stopTask(task);
    reportFeedback('stopped');
  };

  const openCamera = () => {
    if (online) {
      controller.setDeviceVideo(true);
    }
    onOpenWorkspace('camera');
  };

  const tasks = activeMediaTasks(media, state);
  const hasFileTask = media.filePlaying || media.filePosition > 0;
  const hasTasks = tasks.length > 0 || hasFileTask;
  const stopTasks = () => {
    for (const task of tasks) {
      if (task !== 'file') {
        controller.stopTask(task);
      }
    }
    if (hasFileTask) {
      controller.stopFile();
    }
    reportFeedback('stopped');
  };

  const toggleRecording = () => {
    if (!online) {
      reportFeedback('offline');
      return;
    }
    const ok = media.deviceRecording ? controller.stopRecording() : controller.startRecording();
    if (!ok) {
      reportFeedback('failed');
      return;
    }
    notify(
      media.deviceRecording ? 'media.recordingStopped' : 'media.recordingStarted',
      'ok',
    );
  };

  return (
    <div className="device-card-summary">
      <section className="summary-block summary-telemetry">
        <Group justify="space-between" gap="xs" wrap="wrap">
          <Text className="summary-title">{t('device.telemetry')}</Text>
          <Text size="xs" c="dimmed" className="mono summary-page">
            {t('overview.page')} · {state.page.name || t('common.none')}
          </Text>
        </Group>
        <div className="summary-metrics">
          <div className="summary-metric">
            <span className="metric-label">{t('system.heap')}</span>
            <span className="metric-value mono">
              {kib(used)} / {kib(total)}
            </span>
            <div className="meter summary-meter" aria-hidden>
              <div className="meter-fill" style={{ width: `${usedPct}%` }} />
            </div>
            <Sparkline values={heapValues} height={20} label={t('system.heapFree')} />
          </div>
          <div className="summary-metric">
            <span className="metric-label">{t('link.signal')}</span>
            <span className="metric-value mono">{rssi === null ? '—' : `${rssi} dBm`}</span>
            <Sparkline
              values={rssiValues}
              min={-95}
              max={-30}
              height={28}
              label={t('link.signal')}
              color="var(--deck-ok)"
            />
          </div>
          <div className="summary-metric">
            <span className="metric-label">{t('overview.level')}</span>
            <span className="metric-value mono">{state.level} LSB</span>
            <Sparkline
              values={levelValues}
              height={24}
              label={t('overview.level')}
              color="var(--deck-warn)"
            />
          </div>
          <div className="summary-metric">
            <span className="metric-label">{t('system.uptime')}</span>
            <span className="metric-value mono">{duration(state.health.uptime)}</span>
            <span className="summary-note mono">
              {t('overview.dropped')} {state.dropped} · {t('system.served')} {state.health.served}
            </span>
          </div>
        </div>
      </section>

      <div className="summary-lower">
        {hasMotion ? (
          <section className="summary-block summary-motion">
            <DeviceMotionSummary state={state} />
          </section>
        ) : null}

        <section className="summary-block summary-tasks">
          <Group justify="space-between" gap="xs" wrap="wrap">
            <Text className="summary-title">{t('device.tasks')}</Text>
            <span className={`status-pill status-${snapshot.status}`}>
              <span className="status-dot" />
              {t(`connection.${snapshot.status}`)}
            </span>
          </Group>
          <DeviceTaskStatus
            media={media}
            state={state}
            history={session.history}
            onStopTask={stopTask}
            onStopFile={() => {
              controller.stopFile();
              reportFeedback('stopped');
            }}
          />
        </section>
      </div>

      <section className="summary-block summary-media-dock" aria-label={t('device.mediaDock')}>
        <Group justify="space-between" gap="xs" wrap="nowrap">
          <Text className="summary-title">{t('device.mediaDock')}</Text>
          <Text size="xs" c="dimmed" truncate>
            {media.fileName ?? t('device.mediaIdle')}
          </Text>
        </Group>
        <div className="media-dock-actions">
          {canAudio ? (
            <Button
              size="compact-xs"
              variant="light"
              onClick={() => onOpenWorkspace(normalizeSelection('audio'))}
            >
              {t('media.localAudio')}
            </Button>
          ) : null}
          {canCamera ? (
            <Button size="compact-xs" variant="light" onClick={openCamera}>
              {t('media.deviceCamera')}
            </Button>
          ) : null}
          {media.file ? (
            <>
              <Button
                size="compact-xs"
                variant="light"
                disabled={!online}
                onClick={() => void controller.toggleFile()}
              >
                {media.filePlaying ? t('media.pauseFile') : t('media.playFile')}
              </Button>
              <Button
                size="compact-xs"
                variant="light"
                disabled={!online || (!media.filePlaying && media.filePosition === 0)}
                onClick={() => controller.stopFile()}
              >
                {t('media.stopFile')}
              </Button>
            </>
          ) : null}
          {canRecord ? (
            <Button
              size="compact-xs"
              variant={media.deviceRecording ? 'filled' : 'light'}
              color={media.deviceRecording ? 'red' : 'gray'}
              disabled={!online}
              onClick={toggleRecording}
            >
              {media.deviceRecording ? t('media.recordStop') : t('media.recordStart')}
            </Button>
          ) : null}
          {media.recordingPlayback !== null ? (
            <Button
              size="compact-xs"
              variant="light"
              disabled={!online}
              onClick={() => controller.stopRecordingPlayback()}
            >
              {t('media.recordingStopPlay')}
            </Button>
          ) : null}
          <Text size="xs" c="dimmed" className="mono">
            {media.deviceRecording
              ? t('media.recordingActive')
              : `${t('media.deviceRecordings')} ${media.recordings.length}`}
          </Text>
        </div>
        {media.file ? (
          <input
            type="range"
            className="media-dock-seek"
            min={0}
            max={100}
            value={Math.round(media.filePosition)}
            disabled={!online}
            aria-label={t('media.filePlayback')}
            onChange={(event) => controller.seekFile(Number(event.currentTarget.value) / 100)}
          />
        ) : null}
      </section>

      <section className="summary-block summary-facts">
        <Text className="summary-title">{t('device.basicInfo')}</Text>
        <DeviceFacts
          entry={entry}
          info={info}
          state={state}
          manifestVersion={snapshot.manifest?.version ?? resolved.version}
        />
      </section>

      <DeviceSummaryActions
        state={state}
        online={online}
        canAudio={canAudio}
        canCamera={canCamera}
        canBacklight={canBacklight}
        canBrightness={canBrightness}
        canRecord={canRecord}
        recording={media.deviceRecording}
        hasTasks={hasTasks}
        onSend={send}
        onOpen={(selection) => onOpenWorkspace(normalizeSelection(selection))}
        onCamera={openCamera}
        onRecord={toggleRecording}
        onStopTasks={stopTasks}
      />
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
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [modalOpen, setModalOpen] = useState(false);
  const [selection, setSelection] = useState('overview');
  const title = entry.label || snapshot.device?.name || shortHost(entry.address);
  const status = snapshot.status;
  const openDrawer = (next?: string) => {
    if (next) {
      setSelection(normalizeSelection(next));
    }
    setModalOpen(false);
    setDrawerOpen(true);
  };
  const openModal = () => {
    setDrawerOpen(false);
    setModalOpen(true);
  };
  const openPage = () => {
    setDrawerOpen(false);
    setModalOpen(false);
    onOpen(selection);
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

        <button
          type="button"
          className="device-card-main"
          aria-expanded={drawerOpen}
          aria-label={`${t('device.openDrawer')} ${title}`}
          title={t('device.openDrawer')}
          onClick={() => openDrawer()}
        >
          <span className="device-card-head">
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
            <span className="device-card-chevron" aria-hidden>
              <ChevronDownIcon size={16} />
            </span>
          </span>
        </button>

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
            <Menu.Item onClick={() => openDrawer()}>{t('device.openDrawer')}</Menu.Item>
            <Menu.Item onClick={openModal}>{t('device.openModal')}</Menu.Item>
            <Menu.Item onClick={openPage}>{t('device.openPage')}</Menu.Item>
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

      {snapshot.state ? (
        <CardSummary entry={entry} onOpenWorkspace={openDrawer} />
      ) : (
        <div className="device-card-summary">
          <Text size="xs" c="dimmed">
            {t('connection.connecting')}
          </Text>
        </div>
      )}

      <Drawer
        opened={drawerOpen}
        onClose={() => setDrawerOpen(false)}
        position="right"
        size="min(640px, 100vw)"
        title={t('device.drawerTitle', { name: title })}
        className="deck-drawer"
        classNames={{ content: 'workspace-drawer', body: 'workspace-drawer-body' }}
      >
        <Suspense
          fallback={
            <Center mih="12vh">
              <Loader size="sm" />
            </Center>
          }
        >
          <DeviceWorkspace
            entry={entry}
            selection={selection}
            onSelect={setSelection}
            onEdit={onEdit}
            onRemove={onRemove}
            onExpand={openModal}
            onOpenPage={openPage}
          />
        </Suspense>
      </Drawer>

      {modalOpen ? (
        <Modal
          opened
          onClose={() => setModalOpen(false)}
          title={t('device.dialogTitle', { name: title })}
          centered
          className="deck-modal"
          classNames={{ content: 'workspace-modal', body: 'workspace-modal-body' }}
        >
          <Suspense
            fallback={
              <Center mih="12vh">
                <Loader size="sm" />
              </Center>
            }
          >
            <DeviceWorkspace
              entry={entry}
              selection={selection}
              onSelect={setSelection}
              onEdit={onEdit}
              onRemove={onRemove}
              onOpenPage={openPage}
            />
          </Suspense>
        </Modal>
      ) : null}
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
