import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useRef,
  useState,
  type DragEvent,
  type ReactNode,
} from 'react';
import { ActionIcon, Loader, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../action';
import type { DeviceEntry } from '../devices';
import { isSameOrigin } from '../endpoint';
import type { CardSectionPrefs } from '../layout';
import type { MediaSnapshot } from '../mediaController';
import type { DeviceHistory } from '../ring';
import type { View } from '../manifest';
import type { DeviceInfo, DeviceState } from '../schemas';
import type { DeviceSession } from '../session';
import {
  groupOfSection,
  type SectionGroup,
  type SectionId,
} from '../sections';
import {
  ArrowDownIcon,
  ArrowUpIcon,
  BellIcon,
  CameraIcon,
  ChevronDownIcon,
  ChevronUpIcon,
  CodeIcon,
  DevicesIcon,
  DragIcon,
  EyeIcon,
  EyeOffIcon,
  InfoIcon,
  LampIcon,
  MicIcon,
  MotionIcon,
  MusicIcon,
  PinIcon,
  RecordIcon,
  ShieldIcon,
  SignalIcon,
  SunIcon,
  VideoIcon,
} from './Icons';
import { DeviceCapabilities } from './DeviceCapabilities';
import { Sparkline } from './Sparkline';

const DisplaySectionContent = lazy(() =>
  import('./workspace/DisplayPanel').then((module) => ({ default: module.DisplaySectionContent })),
);
const MediaSectionContent = lazy(() =>
  import('./workspace/MediaPanel').then((module) => ({ default: module.MediaSectionContent })),
);
const AttitudeSectionContent = lazy(() =>
  import('./workspace/AttitudePanel').then((module) => ({ default: module.AttitudeSectionContent })),
);
const SystemSectionContent = lazy(() =>
  import('./workspace/SystemPanel').then((module) => ({ default: module.SystemSectionContent })),
);

const TITLE_KEYS: Record<SectionId, string> = {
  'basic-info': 'basicInfo',
  'display-screen': 'displayScreen',
  'display-lamps': 'displayLamps',
  'media-playback': 'mediaPlayback',
  'media-prompt': 'mediaPrompt',
  'media-capture': 'mediaCapture',
  'media-recordings': 'mediaRecordings',
  'media-device-camera': 'mediaDeviceCamera',
  'media-browser-camera': 'mediaBrowserCamera',
  attitude: 'attitude',
  'system-network': 'systemNetwork',
  'system-device': 'systemDevice',
  'system-cert': 'systemCert',
  'system-api': 'systemApi',
};

function SectionGlyph({ id, size = 15 }: { id: SectionId; size?: number }) {
  switch (id) {
    case 'basic-info':
      return <InfoIcon size={size} />;
    case 'display-screen':
      return <SunIcon size={size} />;
    case 'display-lamps':
      return <LampIcon size={size} />;
    case 'media-playback':
      return <MusicIcon size={size} />;
    case 'media-prompt':
      return <BellIcon size={size} />;
    case 'media-capture':
      return <MicIcon size={size} />;
    case 'media-recordings':
      return <RecordIcon size={size} />;
    case 'media-device-camera':
      return <CameraIcon size={size} />;
    case 'media-browser-camera':
      return <VideoIcon size={size} />;
    case 'attitude':
      return <MotionIcon size={size} />;
    case 'system-network':
      return <SignalIcon size={size} />;
    case 'system-device':
      return <DevicesIcon size={size} />;
    case 'system-cert':
      return <ShieldIcon size={size} />;
    case 'system-api':
      return <CodeIcon size={size} />;
  }
}

function sectionRunning(id: SectionId, state: DeviceState, media: MediaSnapshot): boolean {
  switch (id) {
    case 'media-playback':
      return media.filePlaying || state.playback === 1;
    case 'media-capture':
      return media.listening || media.talking || state.audio === 1;
    case 'media-recordings':
      return media.deviceRecording;
    case 'media-device-camera':
      return media.deviceVideo;
    case 'media-browser-camera':
      return media.remote || media.cameraRecording;
    default:
      return false;
  }
}

function SectionIconButton({
  id,
  label,
  pinned,
  active,
  running,
  onActivate,
  onTogglePin,
}: {
  id: SectionId;
  label: string;
  pinned: boolean;
  active: boolean;
  running: boolean;
  onActivate: () => void;
  onTogglePin: () => void;
}) {
  const { t } = useTranslation();
  const timer = useRef<number | null>(null);
  const suppress = useRef(false);
  const clear = useCallback(() => {
    if (timer.current !== null) {
      window.clearTimeout(timer.current);
      timer.current = null;
    }
  }, []);

  useEffect(() => clear, [clear]);

  const begin = (event: React.PointerEvent<HTMLButtonElement>) => {
    if (event.pointerType === 'mouse' && event.button !== 0) {
      return;
    }
    clear();
    timer.current = window.setTimeout(() => {
      timer.current = null;
      suppress.current = true;
      onTogglePin();
    }, 500);
  };

  return (
    <button
      type="button"
      className={`card-section-icon${active ? ' active' : ''}${pinned ? ' pinned' : ''}`}
      data-section={id}
      data-pinned={pinned ? 'true' : 'false'}
      aria-label={label}
      aria-pressed={active}
      title={`${label} · ${t('device.longPressHint')}`}
      onPointerDown={begin}
      onPointerUp={clear}
      onPointerLeave={clear}
      onPointerCancel={clear}
      onPointerMove={clear}
      onClick={() => {
        if (suppress.current) {
          suppress.current = false;
          return;
        }
        onActivate();
      }}
    >
      <SectionGlyph id={id} />
      {pinned ? (
        <span className="card-section-pin" aria-hidden>
          <PinIcon size={9} />
        </span>
      ) : null}
      {running ? <span className="card-section-running" aria-hidden /> : null}
    </button>
  );
}

function SectionFallback({ label }: { label: string }) {
  return (
    <span className="card-section-loading" role="status" aria-label={label}>
      <Loader size={14} />
    </span>
  );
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

function BasicInfo({
  info,
  state,
  session,
}: {
  info: DeviceInfo;
  state: DeviceState;
  session: DeviceSession;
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
    <div className="card-basic-info">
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

function SectionBody({
  section,
  entry,
  info,
  state,
  history,
  session,
  online,
  views,
  send,
  sameOrigin,
  onEdit,
  onRemove,
}: {
  section: SectionId;
  entry: DeviceEntry;
  info: DeviceInfo;
  state: DeviceState;
  history?: DeviceHistory;
  session: DeviceSession;
  online: boolean;
  views?: readonly View[];
  send: ActionSender;
  sameOrigin: boolean;
  onEdit: () => void;
  onRemove: () => void;
}) {
  const { t } = useTranslation();
  const group: SectionGroup = groupOfSection(section);
  const fallback = <SectionFallback label={t('connection.connecting')} />;
  if (section === 'basic-info') {
    return <BasicInfo info={info} state={state} session={session} />;
  }
  if (group === 'display') {
    return (
      <Suspense fallback={fallback}>
        <DisplaySectionContent
          section={section}
          state={state}
          send={send}
          online={online}
          views={views}
        />
      </Suspense>
    );
  }
  if (group === 'media') {
    return (
      <Suspense fallback={fallback}>
        <MediaSectionContent
          section={section}
          session={session}
          state={state}
          history={history}
          send={send}
          online={online}
        />
      </Suspense>
    );
  }
  if (group === 'attitude') {
    return (
      <Suspense fallback={fallback}>
        <AttitudeSectionContent section={section} state={state} history={history} />
      </Suspense>
    );
  }
  return (
    <Suspense fallback={fallback}>
      <SystemSectionContent
        section={section}
        entry={entry}
        info={info}
        state={state}
        send={send}
        sameOrigin={sameOrigin}
        onEdit={onEdit}
        onRemove={onRemove}
        online={online}
      />
    </Suspense>
  );
}

function SectionHeading({
  id,
  title,
  collapsed,
  leading,
  children,
}: {
  id: SectionId;
  title: string;
  collapsed?: boolean;
  leading?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <div className="card-section-head">
      {leading}
      <span className="card-section-title-icon" aria-hidden>
        <SectionGlyph id={id} size={14} />
      </span>
      <Text component="h3" className="card-section-title" m={0}>
        {title}
      </Text>
      <span className="card-section-head-actions" data-collapsed={collapsed ? 'true' : undefined}>
        {children}
      </span>
    </div>
  );
}

/** Card-resident sections: an icon bar switches a transient section and pins any number for reordering. */
export function DeviceCardSections({
  entry,
  info,
  state,
  history,
  session,
  online,
  views,
  available,
  activeId,
  prefs,
  media,
  onActivate,
  onTogglePin,
  onToggleCollapse,
  onMovePinned,
  onReorderPinned,
  onSetHidden,
  onEdit,
  onRemove,
  send,
}: {
  entry: DeviceEntry;
  info: DeviceInfo;
  state: DeviceState;
  history?: DeviceHistory;
  session: DeviceSession;
  online: boolean;
  views?: readonly View[];
  available: readonly SectionId[];
  activeId: SectionId | null;
  prefs: CardSectionPrefs;
  media: MediaSnapshot;
  onActivate: (id: SectionId) => void;
  onTogglePin: (id: SectionId) => void;
  onToggleCollapse: (id: SectionId) => void;
  onMovePinned: (id: SectionId, delta: number) => void;
  onReorderPinned: (source: SectionId, target: SectionId) => void;
  onSetHidden: (hidden: boolean) => void;
  onEdit: () => void;
  onRemove: () => void;
  send: ActionSender;
}) {
  const { t } = useTranslation();
  const [dragId, setDragId] = useState<SectionId | null>(null);
  const [overId, setOverId] = useState<SectionId | null>(null);
  const availableSet = new Set(available);
  const pinned = prefs.pinned.filter((id): id is SectionId => availableSet.has(id as SectionId));
  const current = activeId;
  const temporary = !prefs.hidden && current && !pinned.includes(current) ? current : null;
  const sameOrigin = isSameOrigin(entry.address);

  const reveal = () => {
    if (prefs.hidden) {
      onSetHidden(false);
    }
  };
  const activate = (id: SectionId) => {
    reveal();
    onActivate(id);
  };
  const togglePin = (id: SectionId) => {
    reveal();
    onTogglePin(id);
  };

  if (available.length === 0) {
    return null;
  }

  const titleOf = (id: SectionId) => t(`device.sectionGroups.${TITLE_KEYS[id]}`);
  const clearDrag = () => {
    setDragId(null);
    setOverId(null);
  };
  const startDrag = (event: DragEvent<HTMLButtonElement>, id: SectionId) => {
    event.stopPropagation();
    event.dataTransfer?.setData('application/x-vanling-section', id);
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'move';
    }
    setDragId(id);
  };
  const dragOver = (event: DragEvent<HTMLElement>, id: SectionId) => {
    const source = dragId;
    if (!source || source === id) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    if (overId !== id) {
      setOverId(id);
    }
  };
  const drop = (event: DragEvent<HTMLElement>, id: SectionId) => {
    event.preventDefault();
    event.stopPropagation();
    const source =
      dragId ??
      (event.dataTransfer?.getData('application/x-vanling-section') as SectionId | undefined);
    if (source && source !== id && availableSet.has(source)) {
      onReorderPinned(source, id);
    }
    clearDrag();
  };

  const renderBody = (id: SectionId) => (
    <div className="card-section-body">
      <SectionBody
        section={id}
        entry={entry}
        info={info}
        state={state}
        history={history}
        session={session}
        online={online}
        views={views}
        send={send}
        sameOrigin={sameOrigin}
        onEdit={onEdit}
        onRemove={onRemove}
      />
    </div>
  );

  const groups: SectionGroup[] = [];
  for (const id of available) {
    const group = groupOfSection(id);
    if (groups[groups.length - 1] !== group) {
      groups.push(group);
    }
  }

  return (
    <div className="device-card-sections" data-active={current ?? ''}>
      <div className="card-section-bar" role="group" aria-label={t('device.sections')}>
        {available.map((id) => (
          <SectionIconButton
            key={id}
            id={id}
            label={titleOf(id)}
            pinned={pinned.includes(id)}
            active={current === id}
            running={sectionRunning(id, state, media)}
            onActivate={() => activate(id)}
            onTogglePin={() => togglePin(id)}
          />
        ))}
        <button
          type="button"
          className="card-section-icon card-section-visibility"
          data-hidden={prefs.hidden ? 'true' : 'false'}
          aria-label={prefs.hidden ? t('device.showAllSections') : t('device.hideAllSections')}
          aria-pressed={prefs.hidden}
          title={prefs.hidden ? t('device.showAllSections') : t('device.hideAllSections')}
          onClick={() => onSetHidden(!prefs.hidden)}
        >
          {prefs.hidden ? <EyeIcon size={15} /> : <EyeOffIcon size={15} />}
        </button>
      </div>

      {temporary ? (
        <section className="card-section card-section-temp" data-section-id={temporary}>
          <SectionHeading id={temporary} title={titleOf(temporary)}>
            <ActionIcon
              size="xs"
              variant="subtle"
              color="gray"
              aria-label={t('device.pinSection', { name: titleOf(temporary) })}
              title={t('device.pinSection', { name: titleOf(temporary) })}
              onClick={() => togglePin(temporary)}
            >
              <PinIcon size={13} />
            </ActionIcon>
          </SectionHeading>
          {renderBody(temporary)}
        </section>
      ) : null}

      {!prefs.hidden && pinned.length > 0 ? (
        <div className="card-pinned-sections" aria-label={t('device.pinnedSections')}>
          {pinned.map((id, index) => {
            const collapsed = prefs.collapsed.includes(id);
            const isActive = current === id;
            return (
              <section
                key={id}
                className={`card-section card-section-pinned${isActive ? ' is-active' : ''}${
                  dragId === id ? ' dragging' : ''
                }${overId === id ? ' drop-target' : ''}`}
                data-section-id={id}
                onDragOver={(event) => dragOver(event, id)}
                onDrop={(event) => drop(event, id)}
              >
                <SectionHeading
                  id={id}
                  title={titleOf(id)}
                  collapsed={collapsed}
                  leading={
                    <button
                      type="button"
                      className="card-section-drag"
                      draggable
                      aria-label={t('device.dragSection', { name: titleOf(id) })}
                      title={t('device.dragSection', { name: titleOf(id) })}
                      onDragStart={(event) => startDrag(event, id)}
                      onDragEnd={clearDrag}
                    >
                      <DragIcon size={14} />
                    </button>
                  }
                >
                  <ActionIcon
                    size="xs"
                    variant={collapsed ? 'subtle' : 'light'}
                    color="gray"
                    aria-label={
                      collapsed
                        ? t('device.expandSection', { name: titleOf(id) })
                        : t('device.collapseSection', { name: titleOf(id) })
                    }
                    title={
                      collapsed
                        ? t('device.expandSection', { name: titleOf(id) })
                        : t('device.collapseSection', { name: titleOf(id) })
                    }
                    onClick={() => onToggleCollapse(id)}
                  >
                    {collapsed ? <ChevronDownIcon size={13} /> : <ChevronUpIcon size={13} />}
                  </ActionIcon>
                  <ActionIcon
                    size="xs"
                    variant="subtle"
                    color="gray"
                    disabled={index === 0}
                    aria-label={t('device.moveSectionUp', { name: titleOf(id) })}
                    title={t('device.moveSectionUp', { name: titleOf(id) })}
                    onClick={() => onMovePinned(id, -1)}
                  >
                    <ArrowUpIcon size={13} />
                  </ActionIcon>
                  <ActionIcon
                    size="xs"
                    variant="subtle"
                    color="gray"
                    disabled={index === pinned.length - 1}
                    aria-label={t('device.moveSectionDown', { name: titleOf(id) })}
                    title={t('device.moveSectionDown', { name: titleOf(id) })}
                    onClick={() => onMovePinned(id, 1)}
                  >
                    <ArrowDownIcon size={13} />
                  </ActionIcon>
                  <ActionIcon
                    size="xs"
                    variant="subtle"
                    color="gray"
                    aria-label={t('device.unpinSection', { name: titleOf(id) })}
                    title={t('device.unpinSection', { name: titleOf(id) })}
                    onClick={() => onTogglePin(id)}
                  >
                    <PinIcon size={13} />
                  </ActionIcon>
                </SectionHeading>
                {collapsed ? null : renderBody(id)}
              </section>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}

