import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ChangeEvent,
  type DragEvent,
  type ReactNode,
} from 'react';
import {
  ActionIcon,
  Alert,
  Anchor,
  Badge,
  Button,
  Group,
  Menu,
  Popover,
  SegmentedControl,
  Select,
  Slider,
  Stack,
  Switch,
  Text,
  UnstyledButton,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../../action';
import { DeviceVolumePopover } from '../DeviceVolumePopover';
import { RemoteSlider } from '../RemoteSlider';
import {
  FileWaveform,
  LiveFileWaveform,
  WAVEFORM_STYLES,
  isLiveWaveform,
  readWaveformStyle,
  saveWaveformStyle,
  type WaveformStyle,
} from '../Waveform';
import {
  ArrowDownIcon,
  ArrowUpIcon,
  BellIcon,
  CheckIcon,
  ChevronDownIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  ChevronUpIcon,
  CloseIcon,
  DownloadIcon,
  DragIcon,
  FolderIcon,
  HeadphonesIcon,
  HelpIcon,
  ListIcon,
  MicIcon,
  MoreIcon,
  MusicIcon,
  PauseIcon,
  PlayIcon,
  PlusIcon,
  RecordIcon,
  RepeatIcon,
  RepeatOneIcon,
  ShuffleIcon,
  SlidersIcon,
  SpeakerIcon,
  StopIcon,
  TrashIcon,
  WaveIcon,
} from '../Icons';
import {
  CAMERA_HEIGHT,
  CAMERA_WIDTH,
  FILE_BATCH_OPTIONS,
  FILE_BITRATES,
  FRAME_MS_OPTIONS,
  LIVE_BITRATES,
  VIDEO_QUALITIES,
  VIDEO_RESOLUTIONS,
  RESOURCE_TIERS,
  type ResourceTier,
  formatClock,
  type AudioConfig,
  type FrameMs,
  type VideoSettings,
} from '../../media';
import {
  consumeDownloadedRecording,
  mediaActiveTasks,
  useMediaController,
  useMediaSnapshot,
  type MediaController,
  type MediaSnapshot,
} from '../../mediaController';
import {
  isPickerAbort,
  pickAudioDirectory,
  pickAudioFiles,
  supportsDirectoryPicker,
  supportsFilePicker,
} from '../../playlistFiles';
import {
  useAudioSourceCollapsed,
  useAudioSourcePrefs,
  type AudioSourceId,
} from '../../layout';
import type { DeviceHistory } from '../../ring';
import { BACKED, PROMPT_TONES, type DeviceState } from '../../schemas';
import type { DeviceSession } from '../../session';
import { flashFeedback } from '../../feedback';
import { groupOfSection, type SectionId } from '../../sections';

export interface MediaSectionProps {
  session: DeviceSession;
  state: DeviceState;
  history?: DeviceHistory;
  send: ActionSender;
  online?: boolean;
  /** Batch panels pass a broadcast controller in place of the device's own. */
  controller?: MediaController;
  /** Disables browser-local sources/playback when broadcasting to several devices. */
  localDisabled?: boolean;
}

const FRAME_CHOICES = FRAME_MS_OPTIONS.map((value) => ({
  value: String(value),
  label: `${value} ms`,
}));
const LIVE_RATE_CHOICES = LIVE_BITRATES.map((value) => ({
  value: String(value),
  label: `${value / 1_000} kbit/s`,
}));
const FILE_RATE_CHOICES = FILE_BITRATES.map((value) => ({
  value: String(value),
  label: `${value / 1_000} kbit/s`,
}));
const VIDEO_RESOLUTION_CHOICES = VIDEO_RESOLUTIONS.map((entry) => ({
  value: entry.value,
  label: `${entry.width}×${entry.height}`,
}));
const VIDEO_QUALITY_CHOICES = VIDEO_QUALITIES.map((value) => ({
  value: String(value),
  label: `${value}%`,
}));
const VIDEO_FORMAT_CHOICES = [
  { value: 'color', key: 'media.videoColor' },
  { value: 'gray', key: 'media.videoGray' },
] as const;
const BATCH_CHOICES = FILE_BATCH_OPTIONS.map((value) => ({
  value: String(value),
  label: String(value),
}));
/** These Selects sit inside a Popover. A portaled option list counts as an outside click, so
 * the Popover would close before the option's onChange runs. */
const INLINE_COMBOBOX = { withinPortal: false } as const;
const AUDIO_SOURCES: readonly AudioSourceId[] = ['file', 'mic', 'tone'];

function kib(bytes: number): string {
  return `${Math.round(bytes / 1024)} KiB`;
}

function AdvancedPopover({
  children,
  icon = false,
}: {
  children: ReactNode;
  icon?: boolean;
}) {
  const { t } = useTranslation();
  return (
    <Popover
      position="bottom-end"
      offset={6}
      shadow="md"
      withinPortal
      width={320}
    >
      <Popover.Target>
        {icon ? (
          <ActionIcon
            size="md"
            variant="subtle"
            color="gray"
            aria-label={t('media.advancedParams')}
            title={t('media.advancedParams')}
          >
            <SlidersIcon size={18} />
          </ActionIcon>
        ) : (
          <Button size="compact-xs" variant="light">
            {t('media.advancedParams')}
          </Button>
        )}
      </Popover.Target>
      <Popover.Dropdown className="card-popover media-advanced-popover">
        <Stack gap="sm">{children}</Stack>
      </Popover.Dropdown>
    </Popover>
  );
}

function LevelHelpPopover() {
  const { t } = useTranslation();
  return (
    <Popover
      position="bottom-end"
      offset={6}
      shadow="md"
      withinPortal
      width={240}
    >
      <Popover.Target>
        <ActionIcon
          size="md"
          variant="subtle"
          color="gray"
          aria-label={t('media.levelHelp')}
          title={t('media.levelHelp')}
        >
          <HelpIcon size={18} />
        </ActionIcon>
      </Popover.Target>
      <Popover.Dropdown className="card-popover media-advanced-popover">
        <Text size="xs" c="dimmed">
          {t('media.levelHint')}
        </Text>
      </Popover.Dropdown>
    </Popover>
  );
}

function FileAdvancedControls({
  audioConfig,
  onChange,
}: {
  audioConfig: AudioConfig;
  onChange: (patch: Partial<AudioConfig>) => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
        {t('media.fileTransport')}
      </Text>
      <Group grow align="flex-start">
        <Select
          label={t('media.frameMs')}
          value={String(audioConfig.frameMs)}
          onChange={(next) =>
            next && onChange({ frameMs: Number(next) as FrameMs })
          }
          data={FRAME_CHOICES}
          allowDeselect={false}
          comboboxProps={INLINE_COMBOBOX}
        />
        <Select
          label={t('media.fileBitrate')}
          value={String(audioConfig.fileBitrate)}
          onChange={(next) => next && onChange({ fileBitrate: Number(next) })}
          data={FILE_RATE_CHOICES}
          allowDeselect={false}
          comboboxProps={INLINE_COMBOBOX}
        />
      </Group>
      <Select
        label={t('media.fileBatch')}
        value={String(audioConfig.fileBatch)}
        onChange={(next) => next && onChange({ fileBatch: Number(next) })}
        data={BATCH_CHOICES}
        allowDeselect={false}
        comboboxProps={INLINE_COMBOBOX}
      />
      <Text size="xs" c="dimmed">
        {t('media.fileParamsHint')}
      </Text>
      <Text size="xs" c="dimmed">
        {t('media.fixedFormatHint')}
      </Text>
      <Text size="xs" c="dimmed">
        {t('media.playerHint')}
      </Text>
    </>
  );
}

function WaveformStyleChoices({
  value,
  onChange,
}: {
  value: WaveformStyle;
  onChange: (style: WaveformStyle) => void;
}) {
  const { t } = useTranslation();
  return (
    <Stack gap={2}>
      {WAVEFORM_STYLES.map((style) => (
        <UnstyledButton
          key={style}
          className="waveform-style-option"
          data-active={value === style ? 'true' : 'false'}
          onClick={() => onChange(style)}
        >
          <Group justify="space-between" gap="xs" wrap="nowrap">
            <Text size="xs">{t(`media.waveform.${style}`)}</Text>
            {value === style ? <CheckIcon size={14} /> : null}
          </Group>
        </UnstyledButton>
      ))}
    </Stack>
  );
}

function WaveformStylePopover({
  value,
  onChange,
}: {
  value: WaveformStyle;
  onChange: (style: WaveformStyle) => void;
}) {
  const { t } = useTranslation();
  return (
    <Popover
      position="bottom-end"
      offset={6}
      shadow="md"
      withinPortal
      width={190}
    >
      <Popover.Target>
        <ActionIcon
          size="md"
          variant="subtle"
          color="gray"
          aria-label={t('media.waveform.label')}
          title={t('media.waveform.label')}
        >
          <WaveIcon size={18} />
        </ActionIcon>
      </Popover.Target>
      <Popover.Dropdown className="card-popover">
        <Stack gap="xs">
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('media.waveform.label')}
          </Text>
          <WaveformStyleChoices value={value} onChange={onChange} />
        </Stack>
      </Popover.Dropdown>
    </Popover>
  );
}

// Mantine `md` ActionIcon is 28px; the text copy needs at least 72px beside the 34px icon.
const ACTION_SIZE = 28;
const ACTION_GAP = 2;
const ROW_BASE = 34 + 10 + 72;
const ROW_GAPS = 10 * 2;
const COMPACT_COPY = 96;
const RECORDINGS_PAGE_SIZES = ['4', '8'];

function actionRowWidth(count: number): number {
  return count === 0 ? 0 : count * ACTION_SIZE + (count - 1) * ACTION_GAP;
}

type FileRowLayout = 'wide' | 'medium' | 'narrow';

// Narrow cards keep only add/play/more so copy stays readable at 4-column widths.
function fileRowLayout(width: number): FileRowLayout {
  if (width === 0) {
    return 'wide';
  }
  if (width >= ROW_BASE + actionRowWidth(8)) {
    return 'wide';
  }
  if (width >= 34 + ROW_GAPS + actionRowWidth(6) + COMPACT_COPY) {
    return 'medium';
  }
  return 'narrow';
}

/** Extrapolates the true 200 ms progress report with the wall clock while playing. */
function useSmoothProgress(
  playing: boolean,
  position: number,
  total: number,
): number {
  const [smooth, setSmooth] = useState(position);
  useEffect(() => {
    if (!playing || total <= 0) {
      setSmooth(position);
      return;
    }
    const started = performance.now();
    const base = position;
    let frame = 0;
    const tick = (now: number) => {
      const next = Math.min(100, base + ((now - started) / total) * 100);
      setSmooth(next);
      if (next < 100) {
        frame = requestAnimationFrame(tick);
      }
    };
    setSmooth(base);
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [playing, position, total]);
  return playing && total > 0 ? smooth : position;
}

interface SourceOrderProps {
  index: number;
  count: number;
  collapsed: boolean;
  title: string;
  onToggleCollapse: () => void;
  onDragStart: () => void;
  onDragEnd: () => void;
  onMove: (from: number, to: number) => void;
  onRemove: () => void;
}

function SourceDragHandle({
  index,
  onDragStart,
  onDragEnd,
}: Pick<SourceOrderProps, 'index' | 'onDragStart' | 'onDragEnd'>) {
  const { t } = useTranslation();
  return (
    <ActionIcon
      size="sm"
      variant="subtle"
      color="gray"
      draggable
      className="media-source-drag"
      aria-label={t('media.reorderSource')}
      title={t('media.reorderSource')}
      onDragStart={(event) => {
        event.dataTransfer.effectAllowed = 'move';
        event.dataTransfer.setData('text/plain', String(index));
        onDragStart();
      }}
      onDragEnd={onDragEnd}
    >
      <DragIcon size={14} />
    </ActionIcon>
  );
}

function SourceControls({
  order,
  extra,
}: {
  order: SourceOrderProps;
  extra?: ReactNode;
}) {
  const { t } = useTranslation();
  const { index, count, collapsed, title } = order;
  return (
    <Group gap={2} wrap="nowrap" className="media-source-controls">
      {extra}
      <ActionIcon
        size="sm"
        variant={collapsed ? 'subtle' : 'light'}
        color="gray"
        aria-label={
          collapsed
            ? t('media.expandSource', { name: title })
            : t('media.collapseSource', { name: title })
        }
        title={
          collapsed
            ? t('media.expandSource', { name: title })
            : t('media.collapseSource', { name: title })
        }
        onClick={order.onToggleCollapse}
      >
        {collapsed ? (
          <ChevronDownIcon size={14} />
        ) : (
          <ChevronUpIcon size={14} />
        )}
      </ActionIcon>
      <ActionIcon
        size="sm"
        variant="subtle"
        color="gray"
        disabled={index === 0}
        aria-label={t('media.moveSourceUp', { name: title })}
        title={t('media.moveSourceUp', { name: title })}
        onClick={() => order.onMove(index, index - 1)}
      >
        <ArrowUpIcon size={14} />
      </ActionIcon>
      <ActionIcon
        size="sm"
        variant="subtle"
        color="gray"
        disabled={index === count - 1}
        aria-label={t('media.moveSourceDown', { name: title })}
        title={t('media.moveSourceDown', { name: title })}
        onClick={() => order.onMove(index, index + 1)}
      >
        <ArrowDownIcon size={14} />
      </ActionIcon>
      <ActionIcon
        size="sm"
        variant="subtle"
        color="gray"
        onClick={order.onRemove}
        aria-label={t('media.removeSource', { name: title })}
        title={t('media.removeSource', { name: title })}
      >
        <CloseIcon size={14} />
      </ActionIcon>
    </Group>
  );
}

function FileSourceCard({
  controller,
  snapshot,
  online,
  order,
  localDisabled = false,
}: {
  controller: MediaController;
  snapshot: MediaSnapshot;
  online: boolean;
  order: SourceOrderProps;
  localDisabled?: boolean;
}) {
  const { t } = useTranslation();
  const [dragging, setDragging] = useState<number | null>(null);
  const [waveformStyle, setWaveformStyle] =
    useState<WaveformStyle>(readWaveformStyle);
  const [moreOpen, setMoreOpen] = useState(false);
  const [morePane, setMorePane] = useState<'menu' | 'advanced' | 'waveform'>(
    'menu',
  );
  const [playlistOpen, setPlaylistOpen] = useState(true);
  const [authorizingId, setAuthorizingId] = useState<number | null>(null);
  const [rowWidth, setRowWidth] = useState(0);
  const rowRef = useRef<HTMLDivElement>(null);
  const playlistRef = useRef<HTMLDivElement>(null);
  const filesRef = useRef<HTMLInputElement>(null);
  const folderRef = useRef<HTMLInputElement>(null);
  const {
    file,
    fileName,
    fileEnvelope,
    filePlaying,
    filePreparing,
    filePosition,
    fileElapsed,
    fileTotal,
    fileLevel,
    playlist,
    playlistReady,
    playlistAvailability,
    playlistError,
    currentTrackId,
    selectedTrackId,
    playMode,
    connected,
    audioConfig,
  } = snapshot;
  const active = connected && online;
  const hasFile = file !== null || fileName !== null;
  const currentAvailability =
    currentTrackId === null ? undefined : playlistAvailability[currentTrackId];
  const currentIndex = playlist.findIndex((track) => track.id === currentTrackId);
  const canPrevious = controller.canStepTrack(-1);
  const canNext = controller.canStepTrack(1);
  const smooth = useSmoothProgress(filePlaying, filePosition, fileTotal);
  const layout = fileRowLayout(rowWidth);
  const compact = layout !== 'wide';
  const displayName = hasFile
    ? (fileName ?? file?.name ?? t('common.none'))
    : t('media.noFile');

  useEffect(() => {
    const node = rowRef.current;
    if (!node) {
      return;
    }
    const measure = () => setRowWidth(node.clientWidth);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    if (!compact && morePane !== 'menu') {
      setMorePane('menu');
    }
  }, [compact, morePane]);

  useEffect(() => {
    const input = folderRef.current as
      | (HTMLInputElement & { webkitdirectory: boolean })
      | null;
    if (input) {
      input.webkitdirectory = true;
    }
  }, []);

  useEffect(() => {
    if (!playlistOpen) {
      return;
    }
    const list = playlistRef.current;
    const focusId = selectedTrackId ?? currentTrackId;
    if (!list || focusId === null) {
      return;
    }
    const node = list.querySelector<HTMLElement>(
      `[data-track-id="${focusId}"]`,
    );
    if (node && typeof node.scrollIntoView === 'function') {
      node.scrollIntoView({ block: 'nearest' });
    }
  }, [currentTrackId, selectedTrackId, playlistOpen, playlist.length]);

  const choose = (event: ChangeEvent<HTMLInputElement>) => {
    const files = event.currentTarget.files;
    if (files) {
      setDragging(null);
      controller.addFiles(files);
    }
    event.currentTarget.value = '';
  };

  const pickFiles = async () => {
    try {
      const selection = await pickAudioFiles();
      if (selection) {
        controller.addPickedSelection(selection, 'files');
      }
    } catch (error) {
      if (!isPickerAbort(error)) {
        flashFeedback(controller.deviceId, 'media.filePickerFailed', 'warn');
        filesRef.current?.click();
      }
    }
  };

  const pickFolder = async () => {
    try {
      const selection = await pickAudioDirectory();
      if (selection) {
        controller.addPickedSelection(selection, 'folder');
      }
    } catch (error) {
      if (!isPickerAbort(error)) {
        flashFeedback(controller.deviceId, 'media.filePickerFailed', 'warn');
        folderRef.current?.click();
      }
    }
  };

  const elapsed =
    dragging === null
      ? fileTotal > 0
        ? (smooth / 100) * fileTotal
        : fileElapsed
      : (dragging / 100) * fileTotal;
  const status = !playlistReady
    ? t('media.playlistRestoring')
    : currentAvailability === 'needs-permission'
      ? t('media.needsPermission')
      : currentAvailability === 'missing'
        ? t('media.missingTrack')
        : filePreparing
          ? t('media.filePreparing')
          : filePlaying
            ? t('tasks.filePlaying')
            : fileTotal > 0
              ? t('tasks.filePaused')
              : t('tasks.fileReady');
  const summary = t('media.fileSummary', {
    bitrate: audioConfig.fileBitrate / 1_000,
    batch: audioConfig.fileBatch,
  });
  const statusLine = !playlistReady
    ? t('media.playlistRestoring')
    : playlistError !== null
      ? `${status} · ${t('media.playlistStorageError')}`
      : hasFile
        ? currentIndex >= 0
          ? `${status} · ${t('media.trackOf', {
              current: currentIndex + 1,
              total: playlist.length,
            })}`
          : status
        : null;
  const setAudioConfig = (patch: Partial<AudioConfig>) =>
    controller.setAudioConfig({ ...audioConfig, ...patch });
  const changeWaveformStyle = (style: WaveformStyle) => {
    setWaveformStyle(style);
    saveWaveformStyle(style);
  };
  const closeMore = () => {
    setMoreOpen(false);
    setMorePane('menu');
  };
  const modeIcon =
    playMode === 'repeat-all' ? (
      <RepeatIcon size={14} />
    ) : playMode === 'repeat-one' ? (
      <RepeatOneIcon size={14} />
    ) : playMode === 'shuffle' ? (
      <ShuffleIcon size={14} />
    ) : (
      <ListIcon size={14} />
    );
  const PLAY_MODES = ['order', 'repeat-all', 'repeat-one', 'shuffle'] as const;

  if (localDisabled) {
    return (
      <section
        className="panel audio-player media-source-card batch-local-card"
        data-source="file"
        aria-disabled="true"
      >
        <Group justify="space-between" gap="xs" wrap="nowrap">
          <Group gap={4} wrap="nowrap" className="media-source-title">
            <MusicIcon size={15} />
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {t('media.fileSource')}
            </Text>
          </Group>
          <Badge size="xs" variant="light" color="gray">
            {t('deviceList.batchLocalDisabled')}
          </Badge>
        </Group>
        <Text size="xs" c="dimmed" mt="xs">
          {t('deviceList.batchLocalFile')}
        </Text>
      </section>
    );
  }

  return (
    <section
      className="panel audio-player media-source-card"
      data-source="file"
    >
      <Group justify="space-between" gap="xs" wrap="nowrap">
        <Group gap={4} wrap="nowrap" className="media-source-title">
          <SourceDragHandle
            index={order.index}
            onDragStart={order.onDragStart}
            onDragEnd={order.onDragEnd}
          />
          <MusicIcon size={15} />
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('media.fileSource')}
          </Text>
        </Group>
        <SourceControls order={order} />
      </Group>
      {order.collapsed ? null : (
        <>
          <input
            ref={filesRef}
            type="file"
            accept="audio/*"
            multiple
            hidden
            onChange={choose}
          />
          <input
            ref={folderRef}
            type="file"
            multiple
            hidden
            onChange={choose}
          />
          <div ref={rowRef} className={`audio-player-row is-${layout}`}>
            <span className="audio-player-icon" aria-hidden>
              <MusicIcon size={18} />
            </span>
            <div className="audio-player-copy">
              <Text size="sm" fw={600} truncate title={displayName}>
                {displayName}
              </Text>
              {statusLine !== null ? (
                <Text
                  size="xs"
                  c="dimmed"
                  className="mono audio-player-status"
                  title={statusLine}
                >
                  {statusLine}
                </Text>
              ) : null}
              <Text
                size="xs"
                c="dimmed"
                className="mono audio-player-status"
                title={summary}
              >
                {summary}
              </Text>
            </div>
            <Group
              gap={ACTION_GAP}
              wrap="nowrap"
              className="audio-player-actions"
            >
              <Menu position="bottom-end" withinPortal>
                <Menu.Target>
                  <ActionIcon
                    size="md"
                    variant="subtle"
                    color="gray"
                    disabled={!playlistReady}
                    aria-label={t('media.addAudio')}
                    title={t('media.addAudio')}
                  >
                    <PlusIcon size={18} />
                  </ActionIcon>
                </Menu.Target>
                <Menu.Dropdown>
                  <Menu.Item
                    leftSection={<MusicIcon size={14} />}
                    onClick={() => {
                      if (supportsFilePicker()) {
                        void pickFiles();
                      } else {
                        filesRef.current?.click();
                      }
                    }}
                  >
                    {t('media.addFiles')}
                  </Menu.Item>
                  <Menu.Item
                    leftSection={<FolderIcon size={14} />}
                    onClick={() => {
                      if (supportsDirectoryPicker()) {
                        void pickFolder();
                      } else {
                        folderRef.current?.click();
                      }
                    }}
                  >
                    {t('media.addDirectory')}
                  </Menu.Item>
                </Menu.Dropdown>
              </Menu>
              {layout === 'narrow' ? null : (
                <ActionIcon
                  size="md"
                  variant="subtle"
                  color="gray"
                  disabled={!active || !canPrevious}
                  onClick={() => controller.stepTrack(-1)}
                  aria-label={t('media.previousTrack')}
                  title={t('media.previousTrack')}
                >
                  <ChevronLeftIcon size={18} />
                </ActionIcon>
              )}
              <ActionIcon
                size="md"
                variant="subtle"
                color="gray"
                disabled={!file || !active || filePreparing}
                onClick={() => void controller.toggleFile()}
                aria-label={
                  filePlaying ? t('media.pauseFile') : t('media.playFile')
                }
                title={filePlaying ? t('media.pauseFile') : t('media.playFile')}
              >
                {filePlaying ? <PauseIcon size={18} /> : <PlayIcon size={18} />}
              </ActionIcon>
              {layout === 'narrow' ? null : (
                <>
                  <ActionIcon
                    size="md"
                    variant="subtle"
                    color="gray"
                    disabled={!active || !canNext}
                    onClick={() => controller.stepTrack(1)}
                    aria-label={t('media.nextTrack')}
                    title={t('media.nextTrack')}
                  >
                    <ChevronRightIcon size={18} />
                  </ActionIcon>
                  <ActionIcon
                    size="md"
                    variant="subtle"
                    color="gray"
                    disabled={
                      !file ||
                      !active ||
                      (!filePreparing && !filePlaying && filePosition === 0)
                    }
                    onClick={() => controller.stopFile()}
                    aria-label={t('media.stopFile')}
                    title={t('media.stopFile')}
                  >
                    <StopIcon size={18} />
                  </ActionIcon>
                </>
              )}
              {layout === 'wide' ? (
                <>
                  <AdvancedPopover icon>
                    <FileAdvancedControls
                      audioConfig={audioConfig}
                      onChange={setAudioConfig}
                    />
                  </AdvancedPopover>
                  <WaveformStylePopover
                    value={waveformStyle}
                    onChange={changeWaveformStyle}
                  />
                </>
              ) : null}
              <Popover
                opened={moreOpen}
                onChange={(next) => {
                  setMoreOpen(next);
                  if (!next) {
                    setMorePane('menu');
                  }
                }}
                position="bottom-end"
                offset={6}
                shadow="md"
                withinPortal
                width={
                  morePane === 'menu'
                    ? 220
                    : morePane === 'waveform'
                      ? 200
                      : 300
                }
              >
                <Popover.Target>
                  <ActionIcon
                    size="md"
                    variant="subtle"
                    color="gray"
                    onClick={() => setMoreOpen((open) => !open)}
                    aria-label={t('media.moreActions')}
                    title={t('media.moreActions')}
                  >
                    <MoreIcon size={18} />
                  </ActionIcon>
                </Popover.Target>
                <Popover.Dropdown className="card-popover media-advanced-popover">
                  {morePane === 'menu' ? (
                    <Stack gap={2} className="media-more-list">
                      {layout === 'narrow' ? (
                        <>
                          <Button
                            size="compact-sm"
                            variant="subtle"
                            color="gray"
                            justify="flex-start"
                            fullWidth
                            leftSection={<ChevronLeftIcon size={14} />}
                            disabled={!active || !canPrevious}
                            aria-label={t('media.previousTrack')}
                            onClick={() => {
                              controller.stepTrack(-1);
                              closeMore();
                            }}
                          >
                            {t('media.previousTrack')}
                          </Button>
                          <Button
                            size="compact-sm"
                            variant="subtle"
                            color="gray"
                            justify="flex-start"
                            fullWidth
                            leftSection={<ChevronRightIcon size={14} />}
                            disabled={!active || !canNext}
                            aria-label={t('media.nextTrack')}
                            onClick={() => {
                              controller.stepTrack(1);
                              closeMore();
                            }}
                          >
                            {t('media.nextTrack')}
                          </Button>
                          <Button
                            size="compact-sm"
                            variant="subtle"
                            color="gray"
                            justify="flex-start"
                            fullWidth
                            leftSection={<StopIcon size={14} />}
                            disabled={
                              !file ||
                              !active ||
                              (!filePreparing &&
                                !filePlaying &&
                                filePosition === 0)
                            }
                            aria-label={t('media.stopFile')}
                            onClick={() => {
                              controller.stopFile();
                              closeMore();
                            }}
                          >
                            {t('media.stopFile')}
                          </Button>
                          <div
                            className="media-more-divider"
                            role="separator"
                          />
                        </>
                      ) : null}
                      {compact ? (
                        <>
                          <Button
                            size="compact-sm"
                            variant="subtle"
                            color="gray"
                            justify="flex-start"
                            fullWidth
                            leftSection={<SlidersIcon size={14} />}
                            aria-label={t('media.advancedParams')}
                            onClick={() => setMorePane('advanced')}
                          >
                            {t('media.advancedParams')}
                          </Button>
                          <Button
                            size="compact-sm"
                            variant="subtle"
                            color="gray"
                            justify="flex-start"
                            fullWidth
                            leftSection={<WaveIcon size={14} />}
                            aria-label={t('media.waveform.label')}
                            onClick={() => setMorePane('waveform')}
                          >
                            {t('media.waveform.label')}
                          </Button>
                          <div
                            className="media-more-divider"
                            role="separator"
                          />
                        </>
                      ) : null}
                      <Button
                        size="compact-sm"
                        variant="subtle"
                        color="red"
                        justify="flex-start"
                        fullWidth
                        leftSection={<CloseIcon size={14} />}
                        aria-label={t('media.removeSource', {
                          name: order.title,
                        })}
                        onClick={() => {
                          closeMore();
                          order.onRemove();
                        }}
                      >
                        {t('media.removeSource', { name: order.title })}
                      </Button>
                      <div
                        className="media-more-divider"
                        role="separator"
                      />
                      <Button
                        size="compact-sm"
                        variant="subtle"
                        color="red"
                        justify="flex-start"
                        fullWidth
                        leftSection={<TrashIcon size={14} />}
                        disabled={playlist.length === 0 || !playlistReady}
                        aria-label={t('media.clearPlaylist')}
                        onClick={() => {
                          controller.clearFile();
                          closeMore();
                        }}
                      >
                        {t('media.clearPlaylist')}
                      </Button>
                    </Stack>
                  ) : (
                    <Stack gap="xs">
                      <Group
                        gap={4}
                        wrap="nowrap"
                        className="media-more-header"
                      >
                        <ActionIcon
                          size="sm"
                          variant="subtle"
                          color="gray"
                          onClick={() => setMorePane('menu')}
                          aria-label={t('media.back')}
                          title={t('media.back')}
                        >
                          <ChevronLeftIcon size={15} />
                        </ActionIcon>
                        <Text
                          size="xs"
                          c="dimmed"
                          tt="uppercase"
                          className="eyebrow"
                        >
                          {morePane === 'advanced'
                            ? t('media.advancedParams')
                            : t('media.waveform.label')}
                        </Text>
                      </Group>
                      {morePane === 'advanced' ? (
                        <Stack gap="sm">
                          <FileAdvancedControls
                            audioConfig={audioConfig}
                            onChange={setAudioConfig}
                          />
                        </Stack>
                      ) : null}
                      {morePane === 'waveform' ? (
                        <WaveformStyleChoices
                          value={waveformStyle}
                          onChange={changeWaveformStyle}
                        />
                      ) : null}
                    </Stack>
                  )}
                </Popover.Dropdown>
              </Popover>
            </Group>
          </div>
          {waveformStyle !== 'off' ? (
            isLiveWaveform(waveformStyle) ? (
              hasFile ? (
                <LiveFileWaveform
                  controller={controller}
                  variant={waveformStyle}
                  playing={filePlaying}
                  position={filePosition}
                  total={fileTotal}
                  className="audio-player-waveform"
                />
              ) : (
                <div className="audio-player-waveform is-empty" aria-hidden />
              )
            ) : fileEnvelope.length > 0 ? (
              <FileWaveform
                variant={waveformStyle}
                values={fileEnvelope}
                progress={dragging ?? smooth}
                level={fileLevel}
                active={filePlaying}
                className="audio-player-waveform"
              />
            ) : (
              <div className="audio-player-waveform is-empty" aria-hidden />
            )
          ) : null}
          <Slider
            mt={waveformStyle === 'off' ? 'md' : 'sm'}
            value={dragging ?? Math.round(smooth)}
            disabled={!file || !active}
            thumbLabel={t('tasks.fileProgress', { name: fileName ?? '' })}
            onChange={(next) => setDragging(next)}
            onChangeEnd={(next) => {
              setDragging(null);
              controller.seekFile(next / 100);
            }}
            label={(value) => formatClock((value / 100) * fileTotal)}
            marks={[{ value: 0 }, { value: 50 }, { value: 100 }]}
          />
          <Group justify="space-between" mt="xs">
            <Text size="xs" className="mono">
              {formatClock(elapsed)}
            </Text>
            <Text size="xs" c="dimmed" className="mono">
              {formatClock(fileTotal)}
            </Text>
          </Group>
          {playlist.length > 0 ? (
            <div className="audio-playlist">
              <Group justify="space-between" gap="xs" wrap="nowrap">
                <UnstyledButton
                  className="audio-playlist-toggle"
                  onClick={() => setPlaylistOpen((open) => !open)}
                  aria-expanded={playlistOpen}
                  aria-label={
                    playlistOpen
                      ? t('media.playlistCollapse')
                      : t('media.playlistExpand')
                  }
                  title={
                    playlistOpen
                      ? t('media.playlistCollapse')
                      : t('media.playlistExpand')
                  }
                >
                  <Group gap={4} wrap="nowrap">
                    {playlistOpen ? (
                      <ChevronUpIcon size={14} />
                    ) : (
                      <ChevronDownIcon size={14} />
                    )}
                    <Text size="xs" c="dimmed" className="eyebrow">
                      {t('media.playlist')} ·{' '}
                      {t('media.trackOf', {
                        current: Math.max(0, currentIndex + 1),
                        total: playlist.length,
                      })}
                    </Text>
                  </Group>
                </UnstyledButton>
                <Menu position="bottom-end" withinPortal>
                  <Menu.Target>
                    <ActionIcon
                      size="sm"
                      variant="subtle"
                      color="gray"
                      aria-label={t('media.playMode')}
                      title={`${t('media.playMode')} · ${t(
                        `media.playModes.${playMode}`,
                      )}`}
                    >
                      {modeIcon}
                    </ActionIcon>
                  </Menu.Target>
                  <Menu.Dropdown>
                    {PLAY_MODES.map((mode) => (
                      <Menu.Item
                        key={mode}
                        leftSection={
                          mode === 'repeat-all' ? (
                            <RepeatIcon size={14} />
                          ) : mode === 'repeat-one' ? (
                            <RepeatOneIcon size={14} />
                          ) : mode === 'shuffle' ? (
                            <ShuffleIcon size={14} />
                          ) : (
                            <ListIcon size={14} />
                          )
                        }
                        rightSection={
                          playMode === mode ? <CheckIcon size={14} /> : null
                        }
                        onClick={() => controller.setPlayMode(mode)}
                      >
                        {t(`media.playModes.${mode}`)}
                      </Menu.Item>
                    ))}
                  </Menu.Dropdown>
                </Menu>
              </Group>
              {playlistOpen ? (
                <div
                  ref={playlistRef}
                  className="audio-playlist-items"
                  role="list"
                >
                  {playlist.map((track, index) => {
                    const isCurrent = track.id === currentTrackId;
                    const isSelected = track.id === selectedTrackId;
                    const rowPlaying = isCurrent && filePlaying;
                    const availability = playlistAvailability[track.id];
                    const unavailable = availability !== undefined;
                    return (
                      <div
                        key={track.id}
                        role="listitem"
                        data-track-id={track.id}
                        className={`audio-playlist-item${
                          isCurrent ? ' is-current' : ''
                        }${isSelected ? ' is-selected' : ''}${
                          unavailable ? ' is-unavailable' : ''
                        }`}
                      >
                        <UnstyledButton
                          className="audio-playlist-track"
                          onClick={() => controller.selectTrack(track.id)}
                          onDoubleClick={() => {
                            if (active) {
                              controller.playTrack(track.id);
                            }
                          }}
                          aria-label={t('media.selectTrack', {
                            name: track.name,
                          })}
                          aria-pressed={isSelected}
                        >
                          <Text size="xs" className="mono audio-playlist-index">
                            {index + 1}
                          </Text>
                          <span className="audio-playlist-name">
                            <Text size="xs" truncate>
                              {track.name}
                            </Text>
                            {track.path !== track.name ? (
                              <Text size="xs" c="dimmed" truncate>
                                {track.path}
                              </Text>
                            ) : null}
                            {availability === 'needs-permission' ? (
                              <Text size="xs" c="yellow" truncate>
                                {t('media.needsPermission')}
                              </Text>
                            ) : availability === 'missing' ? (
                              <Text size="xs" c="red" truncate>
                                {t('media.missingTrack')}
                              </Text>
                            ) : null}
                          </span>
                        </UnstyledButton>
                        {availability === 'needs-permission' ? (
                          <ActionIcon
                            size="sm"
                            variant="light"
                            color="yellow"
                            disabled={authorizingId === track.id}
                            onClick={() => {
                              setAuthorizingId(track.id);
                              void controller
                                .authorizeTrack(track.id)
                                .finally(() => setAuthorizingId(null));
                            }}
                            aria-label={t('media.authorizeTrack', {
                              name: track.name,
                            })}
                            title={t('media.authorizeTrack', {
                              name: track.name,
                            })}
                          >
                            <CheckIcon size={14} />
                          </ActionIcon>
                        ) : null}
                        <ActionIcon
                          size="sm"
                          variant="subtle"
                          color={rowPlaying ? 'teal' : 'gray'}
                          disabled={
                            !active ||
                            unavailable ||
                            (isCurrent && filePreparing)
                          }
                          onClick={() => {
                            if (isCurrent) {
                              void controller.toggleFile();
                            } else {
                              controller.playTrack(track.id);
                            }
                          }}
                          aria-label={
                            rowPlaying
                              ? t('media.pauseFile')
                              : t('media.playTrack', { name: track.name })
                          }
                          title={
                            rowPlaying
                              ? t('media.pauseFile')
                              : t('media.playTrack', { name: track.name })
                          }
                        >
                          {rowPlaying ? (
                            <PauseIcon size={14} />
                          ) : (
                            <PlayIcon size={14} />
                          )}
                        </ActionIcon>
                        <ActionIcon
                          size="sm"
                          variant="subtle"
                          color="gray"
                          className="audio-playlist-remove"
                          onClick={() => controller.removeTrack(track.id)}
                          aria-label={t('media.removeTrack', {
                            name: track.name,
                          })}
                          title={t('media.removeTrack', { name: track.name })}
                        >
                          <CloseIcon size={14} />
                        </ActionIcon>
                      </div>
                    );
                  })}
                </div>
              ) : null}
            </div>
          ) : null}
        </>
      )}
    </section>
  );
}

function MicSourceCard({
  controller,
  snapshot,
  online,
  order,
  localDisabled = false,
}: {
  controller: MediaController;
  snapshot: MediaSnapshot;
  online: boolean;
  order: SourceOrderProps;
  localDisabled?: boolean;
}) {
  const { t } = useTranslation();
  const { connected, talking, audioConfig } = snapshot;
  const active = connected && online;
  const setAudioConfig = (patch: Partial<AudioConfig>) =>
    controller.setAudioConfig({ ...audioConfig, ...patch });
  const title = t('media.micSource');
  if (localDisabled) {
    return (
      <section
        className="panel media-section media-source-card batch-local-card"
        data-source="mic"
        aria-disabled="true"
      >
        <Group justify="space-between" gap="xs" wrap="nowrap">
          <Group gap={4} wrap="nowrap" className="media-source-title">
            <MicIcon size={15} />
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {title}
            </Text>
          </Group>
          <Badge size="xs" variant="light" color="gray">
            {t('deviceList.batchLocalDisabled')}
          </Badge>
        </Group>
        <Text size="xs" c="dimmed" mt="xs">
          {t('deviceList.batchLocalMic')}
        </Text>
      </section>
    );
  }
  return (
    <section
      className="panel media-section media-source-card"
      data-source="mic"
    >
      <Group
        justify="space-between"
        gap="xs"
        mb={order.collapsed ? 0 : 'sm'}
        wrap="nowrap"
      >
        <Group gap={4} wrap="nowrap" className="media-source-title">
          <SourceDragHandle
            index={order.index}
            onDragStart={order.onDragStart}
            onDragEnd={order.onDragEnd}
          />
          <MicIcon size={15} />
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {title}
          </Text>
        </Group>
        <SourceControls
          order={order}
          extra={
            <AdvancedPopover icon>
              <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
                {t('media.liveLink')}
              </Text>
              <Group grow align="flex-start">
                <Select
                  label={t('media.frameMs')}
                  value={String(audioConfig.frameMs)}
                  onChange={(next) =>
                    next && setAudioConfig({ frameMs: Number(next) as FrameMs })
                  }
                  data={FRAME_CHOICES}
                  allowDeselect={false}
                  comboboxProps={INLINE_COMBOBOX}
                />
                <Select
                  label={t('media.liveBitrate')}
                  value={String(audioConfig.liveBitrate)}
                  onChange={(next) =>
                    next && setAudioConfig({ liveBitrate: Number(next) })
                  }
                  data={LIVE_RATE_CHOICES}
                  allowDeselect={false}
                  comboboxProps={INLINE_COMBOBOX}
                />
              </Group>
              <Text size="xs" c="dimmed">
                {t('media.liveParamsHint')}
              </Text>
              <Text size="xs" c="dimmed">
                {t('media.fixedFormatHint')}
              </Text>
            </AdvancedPopover>
          }
        />
      </Group>
      {order.collapsed ? null : (
        <>
          <Text
            size="xs"
            c="dimmed"
            className="mono media-param-summary"
            mb="sm"
          >
            {t('media.liveSummary', {
              frameMs: audioConfig.frameMs,
              bitrate: audioConfig.liveBitrate / 1_000,
            })}
          </Text>
          <Switch
            checked={talking}
            disabled={!active}
            onChange={(event) =>
              void controller.setTalking(event.currentTarget.checked)
            }
            label={t('media.talk')}
            description={t('media.talkHint')}
          />
        </>
      )}
    </section>
  );
}

function ToneSourceCard({
  snapshot,
  send,
  online,
  playbackAbsent,
  order,
}: {
  snapshot: MediaSnapshot;
  send: ActionSender;
  online: boolean;
  playbackAbsent: boolean;
  order: SourceOrderProps;
}) {
  const { t } = useTranslation();
  const disabled = !snapshot.connected || playbackAbsent || !online;
  return (
    <section
      className="panel media-section media-source-card"
      data-source="tone"
    >
      <Group
        justify="space-between"
        gap="xs"
        mb={order.collapsed ? 0 : 'sm'}
        wrap="nowrap"
      >
        <Group gap={4} wrap="nowrap" className="media-source-title">
          <SourceDragHandle
            index={order.index}
            onDragStart={order.onDragStart}
            onDragEnd={order.onDragEnd}
          />
          <BellIcon size={15} />
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('media.promptTones')}
          </Text>
        </Group>
        <SourceControls order={order} />
      </Group>
      {order.collapsed ? null : (
        <Group gap="xs" wrap="wrap" className="media-tone-row">
          {PROMPT_TONES.map((tone) => (
            <Button
              key={tone}
              size="compact-sm"
              variant="light"
              disabled={disabled}
              onClick={() =>
                void send({ op: 'playback', action: 'play', sound: tone })
              }
            >
              <Group gap={6} wrap="nowrap">
                <BellIcon size={14} />
                <span>{t(`media.tone.${tone}`)}</span>
              </Group>
            </Button>
          ))}
        </Group>
      )}
    </section>
  );
}

export function MediaPlaybackSection({
  session,
  state,
  send,
  online = true,
  controller: override,
  localDisabled = false,
}: MediaSectionProps) {
  const { t } = useTranslation();
  const liveController = useMediaController(session);
  const controller = override ?? liveController;
  const batch = controller !== liveController;
  const snapshot = useMediaSnapshot(controller);
  const { sources, update } = useAudioSourcePrefs(controller.deviceId);
  const {
    collapsed,
    toggle: toggleCollapsed,
    prune: pruneCollapsed,
  } = useAudioSourceCollapsed(controller.deviceId);
  const [dragFrom, setDragFrom] = useState<number | null>(null);
  const [dragOver, setDragOver] = useState<number | null>(null);
  const missing = AUDIO_SOURCES.filter((id) => !sources.includes(id));
  const playbackAbsent = (state.backed & BACKED.playback) === 0;
  const addable = missing.filter((id) => id !== 'tone' || !playbackAbsent);
  const sourceTitle = (id: AudioSourceId) =>
    id === 'file'
      ? t('media.fileSource')
      : id === 'mic'
        ? t('media.micSource')
        : t('media.promptTones');
  const addSource = (id: AudioSourceId) => {
    update((current) => (current.includes(id) ? current : [...current, id]));
  };
  const removeSource = (id: AudioSourceId) => {
    if (id === 'file') {
      controller.clearFile();
    } else if (id === 'mic') {
      void controller.setTalking(false);
    }
    const remaining = sources.filter((item) => item !== id);
    update(() => remaining);
    pruneCollapsed(remaining);
  };
  const moveSource = (from: number, to: number) => {
    update((current) => {
      if (
        from === to ||
        from < 0 ||
        to < 0 ||
        from >= current.length ||
        to >= current.length
      ) {
        return current;
      }
      const next = [...current];
      const [item] = next.splice(from, 1);
      if (!item) {
        return current;
      }
      next.splice(to, 0, item);
      return next;
    });
  };
  const orderProps = (
    index: number,
    source: AudioSourceId,
  ): SourceOrderProps => ({
    index,
    count: sources.length,
    collapsed: collapsed.includes(source),
    title: sourceTitle(source),
    onToggleCollapse: () => toggleCollapsed(source),
    onDragStart: () => setDragFrom(index),
    onDragEnd: () => {
      setDragFrom(null);
      setDragOver(null);
    },
    onMove: moveSource,
    onRemove: () => removeSource(source),
  });
  const dropSource = (event: DragEvent<HTMLDivElement>, target: number) => {
    event.preventDefault();
    const from = dragFrom ?? Number(event.dataTransfer.getData('text/plain'));
    if (Number.isInteger(from)) {
      moveSource(from, target);
    }
    setDragFrom(null);
    setDragOver(null);
  };

  return (
    <Stack gap="md" className="media-section">
      <section className="panel media-section media-source-list">
        <Group
          justify="space-between"
          gap="xs"
          wrap="nowrap"
          className="media-source-list-head"
        >
          <Group gap={6} wrap="nowrap">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {t('media.sources')}
            </Text>
            {state.muted ? (
              <Badge size="xs" variant="light" color="yellow">
                {t('media.mutedBadge')}
              </Badge>
            ) : null}
          </Group>
          <Group gap={4} wrap="nowrap">
            <DeviceVolumePopover
              controller={controller}
              state={state}
              online={online}
              scope={controller.deviceId}
              disabled={!snapshot.connected || !online}
              localFeedback={!batch}
              size="md"
              iconSize={18}
            />
            {addable.length > 0 ? (
              <Menu position="bottom-end" withinPortal>
                <Menu.Target>
                  <ActionIcon
                    size="sm"
                    variant="subtle"
                    color="gray"
                    aria-label={t('media.addSource')}
                    title={t('media.addSource')}
                  >
                    <PlusIcon size={16} />
                  </ActionIcon>
                </Menu.Target>
                <Menu.Dropdown>
                  {addable.includes('file') ? (
                    <Menu.Item
                      leftSection={<MusicIcon size={14} />}
                      onClick={() => addSource('file')}
                    >
                      {t('media.fileSource')}
                    </Menu.Item>
                  ) : null}
                  {addable.includes('mic') ? (
                    <Menu.Item
                      leftSection={<MicIcon size={14} />}
                      onClick={() => addSource('mic')}
                    >
                      {t('media.micSource')}
                    </Menu.Item>
                  ) : null}
                  {addable.includes('tone') ? (
                    <Menu.Item
                      leftSection={<BellIcon size={14} />}
                      onClick={() => addSource('tone')}
                    >
                      {t('media.promptTones')}
                    </Menu.Item>
                  ) : null}
                </Menu.Dropdown>
              </Menu>
            ) : null}
          </Group>
        </Group>
        {sources.length === 0 ? (
          <Text size="xs" c="dimmed" py="xs">
            {t('media.sourcesEmpty')}
          </Text>
        ) : (
          sources.map((source, index) => (
            <div
              key={source}
              className={[
                'media-source-slot',
                dragFrom === index ? 'dragging' : '',
                dragOver === index && dragFrom !== index ? 'drop-target' : '',
              ]
                .filter(Boolean)
                .join(' ')}
              onDragOver={(event) => {
                if (dragFrom === null) {
                  return;
                }
                event.preventDefault();
                event.dataTransfer.dropEffect = 'move';
                if (dragOver !== index) {
                  setDragOver(index);
                }
              }}
              onDragLeave={() =>
                setDragOver((current) => (current === index ? null : current))
              }
              onDrop={(event) => dropSource(event, index)}
            >
              {source === 'file' ? (
                <FileSourceCard
                  controller={controller}
                  snapshot={snapshot}
                  online={online}
                  order={orderProps(index, source)}
                  localDisabled={localDisabled}
                />
              ) : source === 'mic' ? (
                <MicSourceCard
                  controller={controller}
                  snapshot={snapshot}
                  online={online}
                  order={orderProps(index, source)}
                  localDisabled={localDisabled}
                />
              ) : (
                <ToneSourceCard
                  snapshot={snapshot}
                  send={send}
                  online={online}
                  playbackAbsent={playbackAbsent}
                  order={orderProps(index, source)}
                />
              )}
            </div>
          ))
        )}
      </section>
    </Stack>
  );
}

const SPECTRUM_BANDS = 24;

function MicSpectrum({
  controller,
  listening,
}: {
  controller: MediaController;
  listening: boolean;
}) {
  const [bands, setBands] = useState<number[]>([]);

  useEffect(() => {
    if (!listening || typeof requestAnimationFrame !== 'function') {
      setBands([]);
      return;
    }
    let frame = 0;
    const tick = () => {
      setBands(controller.readSpectrum(SPECTRUM_BANDS));
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [controller, listening]);

  const values =
    bands.length === SPECTRUM_BANDS
      ? bands
      : new Array<number>(SPECTRUM_BANDS).fill(0);
  return (
    <div
      className="mic-spectrum audio-player-waveform"
      data-live={listening ? 'true' : 'false'}
      aria-hidden
    >
      {values.map((value, index) => (
        <span
          key={index}
          className="mic-spectrum-bar"
          style={{
            height: listening
              ? `${Math.max(4, Math.round(value * 100))}%`
              : '6%',
          }}
        />
      ))}
    </div>
  );
}

export function MicSection({
  session,
  state,
  online = true,
  controller: override,
  localDisabled = false,
}: MediaSectionProps) {
  const { t } = useTranslation();
  const liveController = useMediaController(session);
  const controller = override ?? liveController;
  const batch = controller !== liveController;
  const snapshot = useMediaSnapshot(controller);
  const {
    connected,
    listening,
    playVolume,
    audioConfig,
    deviceRecording,
    recordingPlayback,
    localRecordingPlayback,
  } = snapshot;
  const canAudio = (state.backed & BACKED.audio) !== 0;
  const canRecord = (state.backed & BACKED.recording) !== 0;
  const scope = session.getEntry().id;
  const [recordingsOpen, setRecordingsOpen] = useState(false);
  const [recordingsPage, setRecordingsPage] = useState(0);
  const [recordingsPageSize, setRecordingsPageSize] = useState(4);
  const [rowWidth, setRowWidth] = useState(0);
  const rowRef = useRef<HTMLDivElement>(null);
  const [moreOpen, setMoreOpen] = useState(false);
  const [morePane, setMorePane] = useState<'menu' | 'volume' | 'level'>('menu');
  const recordingsPageCount = Math.max(
    1,
    Math.ceil(snapshot.recordings.length / recordingsPageSize),
  );
  const fullCount = canRecord ? 5 : 3;
  const micCompact =
    canAudio && rowWidth > 0 && rowWidth < ROW_BASE + actionRowWidth(fullCount);

  useEffect(() => {
    void consumeDownloadedRecording(controller, scope);
  });

  useEffect(() => {
    const node = rowRef.current;
    if (!node) {
      return;
    }
    const measure = () => setRowWidth(node.clientWidth);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, [canAudio]);

  useEffect(() => {
    if (!micCompact) {
      setMoreOpen(false);
      setMorePane('menu');
    }
  }, [micCompact]);

  useEffect(() => {
    setRecordingsPage((page) =>
      Math.min(page, recordingsPageCount - 1),
    );
  }, [recordingsPageCount]);

  const toggleRecordings = () => {
    if (!recordingsOpen) {
      controller.refreshRecordings();
    }
    setRecordingsOpen(!recordingsOpen);
  };

  const changeRecordingsPageSize = (size: number) => {
    setRecordingsPageSize(size);
    setRecordingsPage(0);
  };

  if (!canAudio && !canRecord) {
    return null;
  }
  const active = connected && online;
  const live = listening && active;
  const micTasks = mediaActiveTasks(snapshot, state).filter((task) =>
    ['listen', 'talk', 'recording', 'deviceRecording', 'deviceRecordingPlayback', 'localRecordingPlayback'].includes(task),
  );
  const level = t('media.levelValue', { level: state.level });
  const summary = canAudio
    ? micTasks.length > 0
      ? `${micTasks.map((task) => t(`tasks.names.${task}`)).join(' · ')} · ${level}`
      : `${t('media.idle')} · ${t('media.liveSummary', {
          frameMs: audioConfig.frameMs,
          bitrate: audioConfig.liveBitrate / 1_000,
        })} · ${level}`
    : t('media.recordSaveHint');
  const recordingsColor =
    localRecordingPlayback !== null
      ? 'blue'
      : recordingPlayback !== null
        ? 'teal'
        : 'gray';
  const toggleDeviceRecording = () => {
    if (!connected || !online) {
      if (!batch) {
        flashFeedback(scope, 'deviceFeedback.offline', 'error');
      }
      return;
    }
    const stopping = deviceRecording;
    const ok = stopping
      ? controller.stopRecording()
      : controller.startRecording();
    if (batch) {
      return;
    }
    if (!ok) {
      flashFeedback(scope, 'deviceFeedback.failed', 'error');
      return;
    }
    flashFeedback(
      scope,
      stopping ? 'media.recordingStopped' : 'media.recordingStarted',
      'ok',
    );
  };

  return (
    <section
      className="panel audio-player media-section media-source-card media-recorder"
      data-source="device-mic"
    >
      {canAudio ? (
        <>
          <div ref={rowRef} className="audio-player-row">
            <span className="audio-player-icon" aria-hidden>
              <MicIcon size={18} />
            </span>
            <div className="audio-player-copy">
              <Text size="sm" fw={600} truncate>
                {t('media.deviceMic')}
              </Text>
              <Text size="xs" c="dimmed" className="mono" truncate>
                {summary}
              </Text>
            </div>
            <Group
              gap={ACTION_GAP}
              wrap="nowrap"
              className="audio-player-actions"
            >
              <ActionIcon
                size="md"
                variant="subtle"
                color="gray"
                disabled={!active}
                onClick={() => controller.setListening(!listening)}
                aria-label={
                  listening ? t('media.stopListening') : t('media.listen')
                }
                title={listening ? t('media.stopListening') : t('media.listen')}
              >
                {listening ? <StopIcon size={18} /> : <PlayIcon size={18} />}
              </ActionIcon>
              {canRecord ? (
                <ActionIcon
                  size="md"
                  variant="subtle"
                  color={deviceRecording ? 'red' : 'gray'}
                  disabled={!active}
                  onClick={toggleDeviceRecording}
                  aria-label={
                    deviceRecording
                      ? t('media.recordStop')
                      : t('media.recordStart')
                  }
                  title={
                    deviceRecording
                      ? t('media.recordStop')
                      : t('media.recordStart')
                  }
                >
                  {deviceRecording ? (
                    <StopIcon size={18} />
                  ) : (
                    <RecordIcon size={18} />
                  )}
                </ActionIcon>
              ) : null}
              {canRecord ? (
                <RecordingsToggle
                  open={recordingsOpen}
                  color={recordingsColor}
                  onToggle={toggleRecordings}
                />
              ) : null}
              {micCompact ? (
                <MicMorePopover
                  playVolume={playVolume}
                  onPlayVolume={(next) => controller.setPlayVolume(next)}
                  opened={moreOpen}
                  onOpenedChange={setMoreOpen}
                  pane={morePane}
                  onPaneChange={setMorePane}
                />
              ) : (
                <>
                  <AdvancedPopover icon>
                    <Text
                      size="xs"
                      c="dimmed"
                      tt="uppercase"
                      className="eyebrow"
                    >
                      {t('media.playbackVolume')}
                    </Text>
                    <RemoteSlider
                      label={t('media.playbackVolume')}
                      value={playVolume}
                      onCommit={(next) => controller.setPlayVolume(next)}
                    />
                    <Text size="xs" c="dimmed">
                      {t('media.playbackVolumeHint')}
                    </Text>
                  </AdvancedPopover>
                  <LevelHelpPopover />
                </>
              )}
            </Group>
          </div>
          <MicSpectrum controller={controller} listening={live} />
          {canRecord && recordingsOpen ? (
            <RecordingsList
              controller={controller}
              snapshot={snapshot}
              online={online}
              scope={scope}
              localDisabled={localDisabled}
              batch={batch}
              page={recordingsPage}
              onPageChange={setRecordingsPage}
              pageSize={recordingsPageSize}
              onPageSizeChange={changeRecordingsPageSize}
            />
          ) : null}
        </>
      ) : null}
      {canRecord && !canAudio ? (
        <RecordOnlyRecordings
          controller={controller}
          snapshot={snapshot}
          online={online}
          localDisabled={localDisabled}
          batch={batch}
          open={recordingsOpen}
          onToggle={toggleRecordings}
          onToggleRecord={toggleDeviceRecording}
          page={recordingsPage}
          onPageChange={setRecordingsPage}
          pageSize={recordingsPageSize}
          onPageSizeChange={changeRecordingsPageSize}
          scope={scope}
        />
      ) : null}
    </section>
  );
}

function RecordingsToggle({
  open,
  color,
  onToggle,
}: {
  open: boolean;
  color: string;
  onToggle: () => void;
}) {
  const { t } = useTranslation();
  const label = open ? t('media.recordingsClose') : t('media.recordingsOpen');
  return (
    <ActionIcon
      size="md"
      variant={open ? 'light' : 'subtle'}
      color={color}
      onClick={onToggle}
      aria-label={label}
      title={label}
      aria-expanded={open}
    >
      <ListIcon size={18} />
    </ActionIcon>
  );
}

function MicMorePopover({
  playVolume,
  onPlayVolume,
  opened,
  onOpenedChange,
  pane,
  onPaneChange,
}: {
  playVolume: number;
  onPlayVolume: (value: number) => void;
  opened: boolean;
  onOpenedChange: (open: boolean) => void;
  pane: 'menu' | 'volume' | 'level';
  onPaneChange: (pane: 'menu' | 'volume' | 'level') => void;
}) {
  const { t } = useTranslation();
  const width = pane === 'menu' ? 132 : pane === 'volume' ? 300 : 240;
  return (
    <Popover
      opened={opened}
      onChange={(next) => {
        onOpenedChange(next);
        if (!next) {
          onPaneChange('menu');
        }
      }}
      position="bottom-end"
      offset={6}
      shadow="md"
      withinPortal
      width={width}
    >
      <Popover.Target>
        <ActionIcon
          size="md"
          variant="subtle"
          color="gray"
          onClick={() => onOpenedChange(!opened)}
          aria-label={t('media.moreActions')}
          title={t('media.moreActions')}
        >
          <MoreIcon size={18} />
        </ActionIcon>
      </Popover.Target>
      <Popover.Dropdown className="card-popover media-advanced-popover">
        {pane === 'menu' ? (
          <Group gap={4} wrap="nowrap" className="media-more-menu">
            <ActionIcon
              size="md"
              variant="subtle"
              color="gray"
              onClick={() => onPaneChange('volume')}
              aria-label={t('media.playbackVolume')}
              title={t('media.playbackVolume')}
            >
              <SlidersIcon size={18} />
            </ActionIcon>
            <ActionIcon
              size="md"
              variant="subtle"
              color="gray"
              onClick={() => onPaneChange('level')}
              aria-label={t('media.levelHelp')}
              title={t('media.levelHelp')}
            >
              <HelpIcon size={18} />
            </ActionIcon>
          </Group>
        ) : (
          <Stack gap="xs">
            <Group gap={4} wrap="nowrap" className="media-more-header">
              <ActionIcon
                size="sm"
                variant="subtle"
                color="gray"
                onClick={() => onPaneChange('menu')}
                aria-label={t('media.back')}
                title={t('media.back')}
              >
                <ChevronLeftIcon size={15} />
              </ActionIcon>
              <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
                {pane === 'volume'
                  ? t('media.playbackVolume')
                  : t('media.levelHelp')}
              </Text>
            </Group>
            {pane === 'volume' ? (
              <Stack gap="sm">
                <RemoteSlider
                  label={t('media.playbackVolume')}
                  value={playVolume}
                  onCommit={onPlayVolume}
                />
                <Text size="xs" c="dimmed">
                  {t('media.playbackVolumeHint')}
                </Text>
              </Stack>
            ) : (
              <Text size="xs" c="dimmed">
                {t('media.levelHint')}
              </Text>
            )}
          </Stack>
        )}
      </Popover.Dropdown>
    </Popover>
  );
}

function RecordingsList({
  controller,
  snapshot,
  online,
  scope,
  localDisabled = false,
  batch = false,
  page,
  onPageChange,
  pageSize,
  onPageSizeChange,
}: {
  controller: MediaController;
  snapshot: MediaSnapshot;
  online: boolean;
  scope: string;
  localDisabled?: boolean;
  batch?: boolean;
  page: number;
  onPageChange: (page: number) => void;
  pageSize: number;
  onPageSizeChange: (size: number) => void;
}) {
  const { t } = useTranslation();
  const {
    connected,
    deviceRecording,
    recordings,
    recordingPlayback,
    localRecordingPlayback,
    recordingDownload,
  } = snapshot;
  const pageCount = Math.max(1, Math.ceil(recordings.length / pageSize));
  const currentPage = Math.min(Math.max(page, 0), pageCount - 1);
  const pageItems = recordings.slice(
    currentPage * pageSize,
    (currentPage + 1) * pageSize,
  );
  return (
    <div className="recordings-inline">
      <Group
        justify="space-between"
        gap="xs"
        className="recording-pager"
      >
        <Text size="xs" c="dimmed" className="mono">
          {recordings.length > 0
            ? t('media.recordingsPage', {
                total: recordings.length,
                page: currentPage + 1,
                pages: pageCount,
              })
            : t('media.recordingsTotal', { total: 0 })}
        </Text>
        <Group gap={6} wrap="nowrap">
          <Group gap={2} wrap="nowrap">
            <ActionIcon
              size="sm"
              variant="subtle"
              color="gray"
              disabled={currentPage === 0 || recordings.length === 0}
              onClick={() => onPageChange(currentPage - 1)}
              aria-label={t('media.recordingsPrevPage')}
              title={t('media.recordingsPrevPage')}
            >
              <ChevronLeftIcon size={15} />
            </ActionIcon>
            <ActionIcon
              size="sm"
              variant="subtle"
              color="gray"
              disabled={
                currentPage >= pageCount - 1 || recordings.length === 0
              }
              onClick={() => onPageChange(currentPage + 1)}
              aria-label={t('media.recordingsNextPage')}
              title={t('media.recordingsNextPage')}
            >
              <ChevronRightIcon size={15} />
            </ActionIcon>
          </Group>
          <Group gap={4} wrap="nowrap">
            <Text size="xs" c="dimmed">
              {t('media.recordingsPerPage')}
            </Text>
            <Select
              size="xs"
              w={64}
              value={String(pageSize)}
              onChange={(next) => next && onPageSizeChange(Number(next))}
              data={RECORDINGS_PAGE_SIZES}
              allowDeselect={false}
              aria-label={t('media.recordingsPerPage')}
            />
          </Group>
        </Group>
      </Group>
      <Stack gap="xs">
        <Text size="xs" c="dimmed">
          {t('media.recordSaveHint')}
        </Text>
        {localDisabled ? (
          <Text size="xs" c="dimmed" className="batch-local-hint">
            {t('deviceList.batchLocalRecording')}
          </Text>
        ) : null}
        {deviceRecording && recordings.length > 0 ? (
          <Text size="xs" c="dimmed">
            {t('media.recordingPlayLockedHint')}
          </Text>
        ) : null}
        {recordings.length === 0 ? (
          <Text size="xs" c="dimmed">
            {t('media.recordingsEmpty')}
          </Text>
        ) : (
          <Stack gap="xs" className="recording-list">
            {pageItems.map((item) => {
              const devicePlaying = recordingPlayback === item.id;
              const localPlaying = localRecordingPlayback === item.id;
              const target = localPlaying
                ? 'local'
                : devicePlaying
                  ? 'device'
                  : undefined;
              return (
                <div
                  key={item.id}
                  className="recording-item"
                  data-recording={item.id}
                  data-playing={target}
                >
                  <div className="audio-player-row">
                    <span className="audio-player-icon" aria-hidden>
                      <RecordIcon size={18} />
                    </span>
                    <div className="audio-player-copy">
                      <Text size="sm" fw={600} truncate>
                        {t('media.recordingItem', { id: item.id })}
                      </Text>
                      <Text size="xs" c="dimmed" className="mono" truncate>
                        {formatClock(item.ms)} · {kib(item.bytes)}
                      </Text>
                    </div>
                    <Group
                      gap={ACTION_GAP}
                      wrap="nowrap"
                      className="audio-player-actions"
                    >
                      <ActionIcon
                        size="md"
                        variant="subtle"
                        color={localPlaying ? 'blue' : 'gray'}
                        disabled={!connected || !online || localDisabled}
                        aria-label={
                          localPlaying
                            ? t('media.recordingStopLocal')
                            : t('media.recordingPlayLocal')
                        }
                        title={
                          localPlaying
                            ? t('media.recordingStopLocal')
                            : t('media.recordingPlayLocal')
                        }
                        onClick={() => {
                          if (localDisabled) {
                            return;
                          }
                          if (localPlaying) {
                            controller.stopRecordingLocalPlayback();
                          } else if (!controller.playRecordingLocal(item.id)) {
                            if (!batch) {
                              flashFeedback(
                                scope,
                                'deviceFeedback.failed',
                                'error',
                              );
                            }
                          }
                        }}
                      >
                        {localPlaying ? (
                          <StopIcon size={18} />
                        ) : (
                          <HeadphonesIcon size={18} />
                        )}
                      </ActionIcon>
                      <ActionIcon
                        size="md"
                        variant="subtle"
                        color={devicePlaying ? 'teal' : 'gray'}
                        disabled={!connected || !online || deviceRecording}
                        aria-label={
                          devicePlaying
                            ? t('media.recordingStopPlay')
                            : t('media.recordingPlay')
                        }
                        title={
                          deviceRecording
                            ? t('media.recordingPlayLockedHint')
                            : devicePlaying
                              ? t('media.recordingStopPlay')
                              : t('media.recordingPlay')
                        }
                        onClick={() => {
                          if (devicePlaying) {
                            controller.stopRecordingPlayback();
                          } else if (!controller.playRecording(item.id)) {
                            if (!batch) {
                              flashFeedback(
                                scope,
                                'deviceFeedback.failed',
                                'error',
                              );
                            }
                          }
                        }}
                      >
                        {devicePlaying ? (
                          <StopIcon size={18} />
                        ) : (
                          <SpeakerIcon size={18} />
                        )}
                      </ActionIcon>
                      <Menu position="bottom-end" withinPortal>
                        <Menu.Target>
                          <ActionIcon
                            size="md"
                            variant="subtle"
                            color="gray"
                            disabled={!connected || !online || localDisabled}
                            aria-label={t('media.recordingDownload')}
                            title={t('media.recordingDownload')}
                          >
                            <DownloadIcon size={18} />
                          </ActionIcon>
                        </Menu.Target>
                        <Menu.Dropdown>
                          <Menu.Item
                            disabled={localDisabled}
                            onClick={() => {
                              if (localDisabled) {
                                return;
                              }
                              if (
                                controller.downloadRecording(item.id, 'vlr')
                              ) {
                                flashFeedback(
                                  scope,
                                  'media.recordingDownloading',
                                  'info',
                                );
                              }
                            }}
                          >
                            {t('media.recordingDownloadSource')}
                          </Menu.Item>
                          <Menu.Item
                            disabled={localDisabled}
                            onClick={() => {
                              if (localDisabled) {
                                return;
                              }
                              if (
                                controller.downloadRecording(item.id, 'wav')
                              ) {
                                flashFeedback(
                                  scope,
                                  'media.recordingDownloading',
                                  'info',
                                );
                              }
                            }}
                          >
                            {t('media.recordingDownloadWav')}
                          </Menu.Item>
                          <Menu.Item
                            disabled={localDisabled}
                            onClick={() => {
                              if (localDisabled) {
                                return;
                              }
                              if (
                                controller.downloadRecording(item.id, 'opus')
                              ) {
                                flashFeedback(
                                  scope,
                                  'media.recordingDownloading',
                                  'info',
                                );
                              }
                            }}
                          >
                            {t('media.recordingDownloadOpus')}
                          </Menu.Item>
                        </Menu.Dropdown>
                      </Menu>
                      <ActionIcon
                        size="md"
                        variant="subtle"
                        color="red"
                        disabled={!connected || !online}
                        aria-label={t('media.recordingDelete')}
                        title={t('media.recordingDelete')}
                        onClick={() => {
                          if (controller.deleteRecording(item.id)) {
                            if (!batch) {
                              flashFeedback(
                                scope,
                                'media.recordingDeleted',
                                'ok',
                              );
                            }
                          }
                        }}
                      >
                        <TrashIcon size={18} />
                      </ActionIcon>
                    </Group>
                  </div>
                  {recordingDownload?.id === item.id ? (
                    <Text
                      size="xs"
                      c="dimmed"
                      className="mono recording-download"
                    >
                      {t('media.recordingDownloading', {
                        received: recordingDownload.received,
                        total: recordingDownload.total,
                      })}
                    </Text>
                  ) : null}
                </div>
              );
            })}
          </Stack>
        )}
      </Stack>
    </div>
  );
}

function RecordOnlyRecordings({
  controller,
  snapshot,
  online,
  localDisabled = false,
  batch = false,
  open,
  onToggle,
  onToggleRecord,
  page,
  onPageChange,
  pageSize,
  onPageSizeChange,
  scope,
}: {
  controller: MediaController;
  snapshot: MediaSnapshot;
  online: boolean;
  localDisabled?: boolean;
  batch?: boolean;
  open: boolean;
  onToggle: () => void;
  onToggleRecord: () => void;
  page: number;
  onPageChange: (page: number) => void;
  pageSize: number;
  onPageSizeChange: (size: number) => void;
  scope: string;
}) {
  const { t } = useTranslation();
  const {
    connected,
    deviceRecording,
    recordingPlayback,
    localRecordingPlayback,
  } = snapshot;
  const recordingsColor =
    localRecordingPlayback !== null
      ? 'blue'
      : recordingPlayback !== null
        ? 'teal'
        : 'gray';
  return (
    <div className="media-recordings-block">
      <Group justify="space-between" gap="xs" wrap="nowrap">
        <Group gap={6} wrap="nowrap">
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('media.deviceRecordings')}
          </Text>
          {deviceRecording ? (
            <Badge size="xs" variant="light" color="red">
              {t('media.recordingActive')}
            </Badge>
          ) : null}
        </Group>
        <Group gap={ACTION_GAP} wrap="nowrap">
          <RecordingsToggle
            open={open}
            color={recordingsColor}
            onToggle={onToggle}
          />
          <ActionIcon
            size="md"
            variant="subtle"
            color={deviceRecording ? 'red' : 'gray'}
            disabled={!connected || !online}
            onClick={onToggleRecord}
            aria-label={
              deviceRecording ? t('media.recordStop') : t('media.recordStart')
            }
            title={
              deviceRecording ? t('media.recordStop') : t('media.recordStart')
            }
          >
            {deviceRecording ? (
              <StopIcon size={18} />
            ) : (
              <RecordIcon size={18} />
            )}
          </ActionIcon>
        </Group>
      </Group>
      {open ? (
        <RecordingsList
          controller={controller}
          snapshot={snapshot}
          online={online}
          scope={scope}
          localDisabled={localDisabled}
          batch={batch}
          page={page}
          onPageChange={onPageChange}
          pageSize={pageSize}
          onPageSizeChange={onPageSizeChange}
        />
      ) : null}
    </div>
  );
}

function TierSelect({
  value,
  label,
  disabled,
  onChange,
}: {
  value: ResourceTier;
  label: string;
  disabled: boolean;
  onChange: (next: ResourceTier) => void;
}) {
  const { t } = useTranslation();
  return (
    <Select
      size="xs"
      w={120}
      label={label}
      value={value}
      disabled={disabled}
      onChange={(next) => next && onChange(next as ResourceTier)}
      data={RESOURCE_TIERS.map((tier) => ({
        value: tier,
        label: t(`media.tiers.${tier}`),
      }))}
      allowDeselect={false}
      aria-label={label}
    />
  );
}

function VideoSettingsFields({
  settings,
  disabled,
  onChange,
  tier,
  tierLabel,
  onTierChange,
}: {
  settings: VideoSettings;
  disabled: boolean;
  onChange: (patch: Partial<VideoSettings>) => void;
  tier: ResourceTier;
  tierLabel: string;
  onTierChange: (next: ResourceTier) => void;
}) {
  const { t } = useTranslation();
  return (
    <Group gap="xs" mt="xs" align="flex-end" wrap="wrap" className="media-video-settings">
      <Select
        size="xs"
        w={122}
        label={t('media.videoResolution')}
        value={settings.resolution}
        disabled={disabled}
        onChange={(next) =>
          next &&
          onChange({ resolution: next as VideoSettings['resolution'] })
        }
        data={VIDEO_RESOLUTION_CHOICES}
        allowDeselect={false}
        aria-label={t('media.videoResolution')}
      />
      <Select
        size="xs"
        w={96}
        label={t('media.videoQuality')}
        value={String(settings.quality)}
        disabled={disabled}
        onChange={(next) => next && onChange({ quality: Number(next) })}
        data={VIDEO_QUALITY_CHOICES}
        allowDeselect={false}
        aria-label={t('media.videoQuality')}
      />
      <Select
        size="xs"
        w={140}
        label={t('media.videoFormat')}
        value={settings.format}
        disabled={disabled}
        onChange={(next) =>
          next && onChange({ format: next as VideoSettings['format'] })
        }
        data={VIDEO_FORMAT_CHOICES.map((choice) => ({
          value: choice.value,
          label: t(choice.key),
        }))}
        allowDeselect={false}
        aria-label={t('media.videoFormat')}
      />
      <TierSelect
        value={tier}
        label={tierLabel}
        disabled={disabled}
        onChange={onTierChange}
      />
    </Group>
  );
}

function DeviceCameraCard({
  controller,
  snapshot,
  online,
}: {
  controller: MediaController;
  snapshot: MediaSnapshot;
  online: boolean;
}) {
  const { t } = useTranslation();
  const { connected, deviceVideo, cameraSettings, videoTier } = snapshot;
  const bindCanvas = useCallback(
    (node: HTMLCanvasElement | null) => controller.bindCanvas(node),
    [controller],
  );

  return (
    <section
      className="panel media-section media-source-card media-video-source"
      data-source="device-camera"
    >
      <Group justify="space-between" gap="xs" wrap="nowrap">
        <Group gap={6} wrap="nowrap" className="media-source-title">
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('media.deviceCamera')}
          </Text>
          <Badge size="xs" variant="light" color="blue">
            {t('media.directionReceive')}
          </Badge>
        </Group>
        <Switch
          checked={deviceVideo}
          disabled={!connected || !online}
          onChange={(event) =>
            controller.setDeviceVideo(event.currentTarget.checked)
          }
          aria-label={t('media.watchDeviceCamera')}
        />
      </Group>
      {deviceVideo ? (
        <>
          <canvas
            ref={bindCanvas}
            width={CAMERA_WIDTH}
            height={CAMERA_HEIGHT}
            className="camera-canvas"
          />
          <VideoSettingsFields
            settings={cameraSettings}
            disabled={!connected || !online}
            onChange={(patch) => controller.setCameraSettings(patch)}
            tier={videoTier}
            tierLabel={t('media.videoTier')}
            onTierChange={(next) => controller.setVideoTier(next)}
          />
        </>
      ) : null}
    </section>
  );
}

function BrowserCameraCard({
  controller,
  snapshot,
  online,
  localDisabled = false,
}: {
  controller: MediaController;
  snapshot: MediaSnapshot;
  online: boolean;
  localDisabled?: boolean;
}) {
  const { t } = useTranslation();
  const {
    connected,
    remote,
    remoteSettings,
    remoteTier,
    cameraRecording,
    cameraClip,
  } = snapshot;
  const bindPreview = useCallback(
    (node: HTMLVideoElement | null) => controller.bindPreview(node),
    [controller],
  );

  if (localDisabled) {
    return (
      <section
        className="panel media-section media-source-card batch-local-card"
        data-source="browser-camera"
        aria-disabled="true"
      >
        <Group justify="space-between" gap="xs" wrap="nowrap">
          <Group gap={6} wrap="nowrap" className="media-source-title">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {t('media.browserCamera')}
            </Text>
          </Group>
          <Badge size="xs" variant="light" color="gray">
            {t('deviceList.batchLocalDisabled')}
          </Badge>
        </Group>
        <Text size="xs" c="dimmed" mt="xs">
          {t('deviceList.batchLocalCamera')}
        </Text>
      </section>
    );
  }

  return (
    <section
      className="panel media-section media-source-card media-video-source"
      data-source="browser-camera"
    >
      <Group justify="space-between" gap="xs" wrap="nowrap">
        <Group gap={6} wrap="nowrap" className="media-source-title">
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('media.browserCamera')}
          </Text>
          <Badge size="xs" variant="light" color="violet">
            {t('media.directionSend')}
          </Badge>
        </Group>
        <Switch
          checked={remote}
          disabled={!connected || !online}
          onChange={(event) =>
            void controller.setRemote(event.currentTarget.checked)
          }
          aria-label={t('media.sendCamera')}
        />
      </Group>
      {remote ? (
        <>
          <video
            ref={bindPreview}
            muted
            playsInline
            className="camera-preview"
          />
          <VideoSettingsFields
            settings={remoteSettings}
            disabled={!connected || !online}
            onChange={(patch) => controller.setRemoteSettings(patch)}
            tier={remoteTier}
            tierLabel={t('media.remoteTier')}
            onTierChange={(next) => controller.setRemoteTier(next)}
          />
          <div className="camera-recording">
            <Text
              size="xs"
              c="dimmed"
              tt="uppercase"
              className="eyebrow"
              mb="xs"
            >
              {t('media.browserRecording')}
            </Text>
            <Group gap="xs" wrap="wrap">
              {cameraRecording ? (
                <Button
                  size="xs"
                  color="red"
                  onClick={() => controller.stopCameraRecording()}
                >
                  {t('media.stopCameraRecording')}
                </Button>
              ) : (
                <Button
                  size="xs"
                  variant="light"
                  disabled={!online}
                  onClick={() => controller.startCameraRecording()}
                >
                  {t('media.startCameraRecording')}
                </Button>
              )}
              {cameraClip ? (
                <Button
                  size="xs"
                  variant="light"
                  onClick={() => controller.downloadCameraClip()}
                >
                  {t('media.downloadCameraRecording')}
                </Button>
              ) : null}
            </Group>
            {cameraClip ? (
              <Text size="xs" c="dimmed" mt="xs" truncate>
                {t('media.cameraRecordingReady')} · {cameraClip.name}
              </Text>
            ) : null}
          </div>
        </>
      ) : null}
    </section>
  );
}

export function MediaVideoSection({
  session,
  online = true,
  controller: override,
  localDisabled = false,
}: MediaSectionProps) {
  const liveController = useMediaController(session);
  const controller = override ?? liveController;
  const snapshot = useMediaSnapshot(controller);

  return (
    <Stack gap="md" className="media-section">
      <DeviceCameraCard
        controller={controller}
        snapshot={snapshot}
        online={online}
      />
      <BrowserCameraCard
        controller={controller}
        snapshot={snapshot}
        online={online}
        localDisabled={localDisabled}
      />
    </Stack>
  );
}

function MediaAlerts({
  session,
  controller: override,
}: {
  session: DeviceSession;
  controller?: MediaController;
}) {
  const { t } = useTranslation();
  const liveController = useMediaController(session);
  const controller = override ?? liveController;
  const snapshot = useMediaSnapshot(controller);
  const insecure = typeof window !== 'undefined' && !window.isSecureContext;
  if (!snapshot.error && !insecure) {
    return null;
  }
  return (
    <>
      {snapshot.error ? (
        <Alert
          color="red"
          onClose={() => controller.setError(null)}
          withCloseButton
        >
          {snapshot.error}
        </Alert>
      ) : null}
      {insecure ? (
        <Alert color="yellow">
          <Text size="sm">{t('media.insecure')}</Text>
          <Text size="xs" c="dimmed">
            {t('media.insecureHint')}
          </Text>
          <Anchor href="/ca.der" download="vanling-ca.der" size="xs">
            {t('media.anchor')}
          </Anchor>
        </Alert>
      ) : null}
    </>
  );
}

/** Lazily loaded dispatcher for one media section inside a device card. */
export function MediaSectionContent({
  section,
  ...props
}: MediaSectionProps & { section: SectionId }) {
  let content = null;
  switch (section) {
    case 'media-playback':
      content = <MediaPlaybackSection {...props} />;
      break;
    case 'media-mic':
      content = <MicSection {...props} />;
      break;
    case 'media-video':
      content = <MediaVideoSection {...props} />;
      break;
  }
  if (!content) {
    return null;
  }
  return (
    <>
      <MediaAlerts session={props.session} controller={props.controller} />
      {content}
    </>
  );
}

/** Media tab: switches between the available playback, microphone and video sections. */
export function MediaPanel({
  sections,
  ...props
}: MediaSectionProps & { sections: readonly SectionId[] }) {
  const { t } = useTranslation();
  const available = sections.filter((id) => groupOfSection(id) === 'media');
  const [preferred, setPreferred] = useState<SectionId | null>(null);
  const active = preferred && available.includes(preferred) ? preferred : available[0];
  if (!active) {
    return null;
  }
  const label = (id: SectionId) => {
    if (id === 'media-playback') {
      return t('device.sectionGroups.mediaPlayback');
    }
    if (id === 'media-mic') {
      return t('device.sectionGroups.mediaMic');
    }
    return t('device.sectionGroups.mediaVideo');
  };
  return (
    <Stack gap="md" className="media-workspace">
      {available.length > 1 ? (
        <SegmentedControl
          fullWidth
          size="xs"
          value={active}
          onChange={(value) => setPreferred(value as SectionId)}
          data={available.map((id) => ({ value: id, label: label(id) }))}
          aria-label={t('device.tabs.media')}
        />
      ) : null}
      <MediaSectionContent section={active} {...props} />
    </Stack>
  );
}
