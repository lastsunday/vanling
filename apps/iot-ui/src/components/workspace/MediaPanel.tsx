import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import {
  ActionIcon,
  Alert,
  Anchor,
  Badge,
  Button,
  FileButton,
  Group,
  Popover,
  Select,
  Slider,
  Stack,
  Switch,
  Text,
  UnstyledButton,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../../action';
import { DeviceVolumeControls, DeviceVolumePopover } from '../DeviceVolumePopover';
import { RemoteSlider } from '../RemoteSlider';
import { TimeSeries, type ChartSeries } from '../TimeSeries';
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
  CheckIcon,
  ChevronLeftIcon,
  FolderIcon,
  MoreIcon,
  MusicIcon,
  PauseIcon,
  PlayIcon,
  SlidersIcon,
  StopIcon,
  VolumeIcon,
  VolumeMuteIcon,
  WaveIcon,
} from '../Icons';
import {
  CAMERA_HEIGHT,
  CAMERA_WIDTH,
  FILE_BATCH_OPTIONS,
  FILE_BITRATES,
  FRAME_MS_OPTIONS,
  LIVE_BITRATES,
  formatClock,
  type AudioConfig,
  type FrameMs,
} from '../../media';
import {
  consumeDownloadedRecording,
  useMediaController,
  useMediaSnapshot,
} from '../../mediaController';
import type { DeviceHistory } from '../../ring';
import { AUDIO_PHASES, BACKED, type DeviceState } from '../../schemas';
import type { DeviceSession } from '../../session';
import { flashFeedback } from '../../feedback';
import type { SectionId } from '../../sections';

export interface MediaSectionProps {
  session: DeviceSession;
  state: DeviceState;
  history?: DeviceHistory;
  send: ActionSender;
  online?: boolean;
}

const FRAME_CHOICES = FRAME_MS_OPTIONS.map((value) => ({ value: String(value), label: `${value} ms` }));
const LIVE_RATE_CHOICES = LIVE_BITRATES.map((value) => ({
  value: String(value),
  label: `${value / 1_000} kbit/s`,
}));
const FILE_RATE_CHOICES = FILE_BITRATES.map((value) => ({
  value: String(value),
  label: `${value / 1_000} kbit/s`,
}));
const BATCH_CHOICES = FILE_BATCH_OPTIONS.map((value) => ({
  value: String(value),
  label: String(value),
}));

function kib(bytes: number): string {
  return `${Math.round(bytes / 1024)} KiB`;
}

function AdvancedPopover({ children, icon = false }: { children: ReactNode; icon?: boolean }) {
  const { t } = useTranslation();
  return (
    <Popover position="bottom-end" offset={6} shadow="md" withinPortal width={320}>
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
          label={t('media.fileBitrate')}
          value={String(audioConfig.fileBitrate)}
          onChange={(next) => next && onChange({ fileBitrate: Number(next) })}
          data={FILE_RATE_CHOICES}
          allowDeselect={false}
        />
        <Select
          label={t('media.fileBatch')}
          value={String(audioConfig.fileBatch)}
          onChange={(next) => next && onChange({ fileBatch: Number(next) })}
          data={BATCH_CHOICES}
          allowDeselect={false}
        />
      </Group>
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
    <Popover position="bottom-end" offset={6} shadow="md" withinPortal width={190}>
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

function actionRowWidth(count: number): number {
  return count === 0 ? 0 : count * ACTION_SIZE + (count - 1) * ACTION_GAP;
}

/** Extrapolates the true 200 ms progress report with the wall clock while playing. */
function useSmoothProgress(playing: boolean, position: number, total: number): number {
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

export function MediaPlaybackSection({ session, state, online = true }: MediaSectionProps) {
  const { t } = useTranslation();
  const controller = useMediaController(session);
  const snapshot = useMediaSnapshot(controller);
  const [dragging, setDragging] = useState<number | null>(null);
  const [waveformStyle, setWaveformStyle] = useState<WaveformStyle>(readWaveformStyle);
  const [moreOpen, setMoreOpen] = useState(false);
  const [morePane, setMorePane] = useState<'menu' | 'advanced' | 'volume' | 'waveform'>('menu');
  const [rowWidth, setRowWidth] = useState(0);
  const rowRef = useRef<HTMLDivElement>(null);
  const {
    file,
    fileName,
    fileEnvelope,
    filePlaying,
    filePosition,
    fileElapsed,
    fileTotal,
    fileLevel,
    connected,
    audioConfig,
  } = snapshot;
  const canAudio = (state.backed & BACKED.audio) !== 0;
  const canPlayback = (state.backed & BACKED.playback) !== 0;
  const active = connected && online;
  const hasFile = file !== null || fileName !== null;
  const scope = session.getEntry().address;
  const smooth = useSmoothProgress(filePlaying, filePosition, fileTotal);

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

  const fullCount = (canAudio ? 5 : 0) + (canPlayback ? 1 : 0);
  const noStyleCount = (canAudio ? 4 : 0) + (canPlayback ? 1 : 0);
  const layout: 'full' | 'noStyle' | 'compact' =
    rowWidth === 0 || rowWidth >= ROW_BASE + actionRowWidth(fullCount)
      ? 'full'
      : rowWidth >= ROW_BASE + actionRowWidth(noStyleCount)
        ? 'noStyle'
        : 'compact';
  const hideAdvanced = canAudio && layout !== 'full';
  const hideStyle = canAudio && layout !== 'full';
  const hideVolume = canPlayback && layout === 'compact';
  const hasMore = hideAdvanced || hideStyle || hideVolume;

  useEffect(() => {
    if (!hasMore) {
      setMoreOpen(false);
      setMorePane('menu');
      return;
    }
    if (
      (morePane === 'advanced' && !hideAdvanced) ||
      (morePane === 'volume' && !hideVolume) ||
      (morePane === 'waveform' && !hideStyle)
    ) {
      setMorePane('menu');
    }
  }, [hasMore, hideAdvanced, hideVolume, hideStyle, morePane]);

  const elapsed =
    dragging === null
      ? fileTotal > 0
        ? (smooth / 100) * fileTotal
        : fileElapsed
      : (dragging / 100) * fileTotal;
  const status = filePlaying
    ? t('tasks.filePlaying')
    : fileTotal > 0
      ? t('tasks.filePaused')
      : t('tasks.fileReady');
  const summary = t('media.fileSummary', {
    bitrate: audioConfig.fileBitrate / 1_000,
    batch: audioConfig.fileBatch,
  });
  const setAudioConfig = (patch: Partial<AudioConfig>) =>
    controller.setAudioConfig({ ...audioConfig, ...patch });
  const changeWaveformStyle = (style: WaveformStyle) => {
    setWaveformStyle(style);
    saveWaveformStyle(style);
  };

  return (
    <Stack gap="md" className="media-section">
      <section className="panel audio-player">
        <div ref={rowRef} className="audio-player-row">
          <span className="audio-player-icon" aria-hidden>
            <MusicIcon size={18} />
          </span>
          <div className="audio-player-copy">
            <Text size="sm" fw={600} truncate>
              {canAudio
                ? hasFile
                  ? (fileName ?? file?.name ?? t('common.none'))
                  : t('media.noFile')
                : t('media.speaker')}
            </Text>
            {canAudio ? (
              <Text size="xs" c="dimmed" className="mono" truncate>
                {hasFile ? `${status} · ${summary}` : summary}
              </Text>
            ) : null}
          </div>
          <Group gap={ACTION_GAP} wrap="nowrap" className="audio-player-actions">
            {canAudio ? (
              <>
                <FileButton
                  onChange={(next) => {
                    setDragging(null);
                    if (next) {
                      controller.chooseFile(next);
                    }
                  }}
                  accept="audio/*"
                >
                  {(props) => (
                    <ActionIcon
                      {...props}
                      size="md"
                      variant="subtle"
                      color="gray"
                      aria-label={t('media.chooseFile')}
                      title={t('media.chooseFile')}
                    >
                      <FolderIcon size={18} />
                    </ActionIcon>
                  )}
                </FileButton>
                <ActionIcon
                  size="md"
                  variant="subtle"
                  color="gray"
                  disabled={!file || !active}
                  onClick={() => void controller.toggleFile()}
                  aria-label={filePlaying ? t('media.pauseFile') : t('media.playFile')}
                  title={filePlaying ? t('media.pauseFile') : t('media.playFile')}
                >
                  {filePlaying ? <PauseIcon size={18} /> : <PlayIcon size={18} />}
                </ActionIcon>
                <ActionIcon
                  size="md"
                  variant="subtle"
                  color="gray"
                  disabled={!file || !active || (!filePlaying && filePosition === 0)}
                  onClick={() => controller.stopFile()}
                  aria-label={t('media.stopFile')}
                  title={t('media.stopFile')}
                >
                  <StopIcon size={18} />
                </ActionIcon>
                {!hideAdvanced ? (
                  <AdvancedPopover icon>
                    <FileAdvancedControls audioConfig={audioConfig} onChange={setAudioConfig} />
                  </AdvancedPopover>
                ) : null}
              </>
            ) : null}
            {canPlayback && !hideVolume ? (
              <DeviceVolumePopover
                controller={controller}
                state={state}
                online={online}
                scope={scope}
                disabled={!active}
                size="md"
                iconSize={18}
              />
            ) : null}
            {canAudio && !hideStyle ? (
              <WaveformStylePopover value={waveformStyle} onChange={changeWaveformStyle} />
            ) : null}
            {hasMore ? (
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
                    ? 132
                    : morePane === 'volume'
                      ? 240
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
                    <Group gap={4} wrap="nowrap" className="media-more-menu">
                      {hideAdvanced ? (
                        <ActionIcon
                          size="md"
                          variant="subtle"
                          color="gray"
                          onClick={() => setMorePane('advanced')}
                          aria-label={t('media.advancedParams')}
                          title={t('media.advancedParams')}
                        >
                          <SlidersIcon size={18} />
                        </ActionIcon>
                      ) : null}
                      {hideVolume ? (
                        <ActionIcon
                          size="md"
                          variant="subtle"
                          color="gray"
                          disabled={!active}
                          onClick={() => setMorePane('volume')}
                          aria-label={t('media.deviceVolume')}
                          title={t('media.deviceVolume')}
                        >
                          {state.muted ? (
                            <VolumeMuteIcon size={18} />
                          ) : (
                            <VolumeIcon size={18} />
                          )}
                        </ActionIcon>
                      ) : null}
                      {hideStyle ? (
                        <ActionIcon
                          size="md"
                          variant="subtle"
                          color="gray"
                          onClick={() => setMorePane('waveform')}
                          aria-label={t('media.waveform.label')}
                          title={t('media.waveform.label')}
                        >
                          <WaveIcon size={18} />
                        </ActionIcon>
                      ) : null}
                    </Group>
                  ) : (
                    <Stack gap="xs">
                      <Group gap={4} wrap="nowrap" className="media-more-header">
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
                        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
                          {morePane === 'advanced'
                            ? t('media.advancedParams')
                            : morePane === 'volume'
                              ? t('media.deviceVolume')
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
                      {morePane === 'volume' ? (
                        <DeviceVolumeControls
                          controller={controller}
                          state={state}
                          online={online}
                          scope={scope}
                        />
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
            ) : null}
          </Group>
        </div>
        {canAudio ? (
          <>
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
          </>
        ) : null}
      </section>
    </Stack>
  );
}

export function CaptureSection({ session, state, history }: MediaSectionProps) {
  const { t } = useTranslation();
  const controller = useMediaController(session);
  const snapshot = useMediaSnapshot(controller);
  const { connected, listening, talking, playVolume, audioConfig } = snapshot;
  const samples = history?.ring.toArray() ?? [];
  const now = Date.now();
  const levelSeries: ChartSeries[] = [
    {
      id: 'level',
      label: t('media.level'),
      color: 'var(--deck-warn)',
      points: samples.map((sample) => ({ t: sample.t, v: sample.level })),
    },
  ];
  const recording = state.audio === 1;
  const setAudioConfig = (patch: Partial<AudioConfig>) =>
    controller.setAudioConfig({ ...audioConfig, ...patch });

  return (
    <Stack gap="md" className="media-section">
      <section className="panel">
        <Group justify="space-between" mb="sm" wrap="wrap" gap="xs">
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('media.deviceMic')}
          </Text>
          <Group gap={6} wrap="nowrap">
            <Badge variant="light" color={recording ? 'teal' : 'gray'}>
              {t(`phases.audio.${AUDIO_PHASES[state.audio] ?? 'idle'}`)}
            </Badge>
            <AdvancedPopover>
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
                />
                <Select
                  label={t('media.liveBitrate')}
                  value={String(audioConfig.liveBitrate)}
                  onChange={(next) => next && setAudioConfig({ liveBitrate: Number(next) })}
                  data={LIVE_RATE_CHOICES}
                  allowDeselect={false}
                />
              </Group>
              <Text size="xs" c="dimmed">
                {t('media.liveParamsHint')}
              </Text>
              <Text size="xs" c="dimmed">
                {t('media.fixedFormatHint')}
              </Text>
            </AdvancedPopover>
          </Group>
        </Group>
        <Text size="xs" c="dimmed" className="mono media-param-summary" mb="sm">
          {t('media.liveSummary', {
            frameMs: audioConfig.frameMs,
            bitrate: audioConfig.liveBitrate / 1_000,
          })}
        </Text>
        <Stack gap="sm">
          <Switch
            checked={listening}
            disabled={!connected}
            onChange={(event) => controller.setListening(event.currentTarget.checked)}
            label={t('media.listen')}
            description={t('media.listenHint')}
          />
          <Switch
            checked={talking}
            disabled={!connected}
            onChange={(event) => void controller.setTalking(event.currentTarget.checked)}
            label={t('media.talk')}
            description={t('media.talkHint')}
          />
          <Switch
            checked={recording}
            disabled={!connected || listening}
            onChange={(event) => controller.setCapture(event.currentTarget.checked)}
            label={
              listening
                ? t('media.captureCoupled')
                : recording
                  ? t('media.stopRecord')
                  : t('media.record')
            }
            description={t('media.recordHint')}
          />
          <RemoteSlider
            label={t('media.playbackVolume')}
            value={playVolume}
            onCommit={(next) => controller.setPlayVolume(next)}
          />
          <Text size="xs" c="dimmed">
            {t('media.playbackVolumeHint')}
          </Text>
        </Stack>
      </section>

      <section className="panel">
        <Group justify="space-between" mb="xs">
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('media.level')}
          </Text>
          <Badge variant="light" color="yellow" className="mono">
            {state.level} LSB
          </Badge>
        </Group>
        <TimeSeries
          series={levelSeries}
          now={now}
          yMin={0}
          formatValue={(value) => value.toFixed(0)}
        />
        <Text size="xs" c="dimmed" mt="xs">
          {t('media.levelHint')}
        </Text>
      </section>
    </Stack>
  );
}

export function PromptSection({ session, state, send, online = true }: MediaSectionProps) {
  const { t } = useTranslation();
  const controller = useMediaController(session);
  const { connected } = useMediaSnapshot(controller);
  const playbackAbsent = (state.backed & BACKED.playback) === 0;
  const disabled = !connected || playbackAbsent || !online;

  return (
    <section className="panel media-section">
      <Text size="xs" c="dimmed" mb="sm">
        {t('media.chimeHint')}
      </Text>
      <Group gap="xs" wrap="wrap">
        <Button
          size="xs"
          variant="light"
          disabled={disabled}
          onClick={() => void send({ op: 'playback', action: 'next' })}
        >
          {t('media.chime')}
        </Button>
        <Button
          size="xs"
          variant={state.muted ? 'filled' : 'light'}
          color={state.muted ? 'yellow' : 'gray'}
          disabled={disabled}
          onClick={() =>
            void send({ op: 'playback', action: 'mute', muted: !state.muted })
          }
        >
          {state.muted ? t('media.unmute') : t('media.mute')}
        </Button>
        {state.muted ? (
          <Badge size="xs" variant="light" color="yellow">
            {t('media.mutedBadge')}
          </Badge>
        ) : null}
      </Group>
    </section>
  );
}

export function RecordingsSection({ session, online = true }: MediaSectionProps) {
  const { t } = useTranslation();
  const controller = useMediaController(session);
  const snapshot = useMediaSnapshot(controller);
  const scope = session.getEntry().address;
  const {
    connected,
    deviceRecording,
    recordings,
    recordingPlayback,
    recordingDownload,
  } = snapshot;

  useEffect(() => {
    consumeDownloadedRecording(controller, scope);
  });

  const toggleDeviceRecording = () => {
    if (!connected || !online) {
      flashFeedback(scope, 'matrix.feedback.offline', 'error');
      return;
    }
    const stopping = deviceRecording;
    const ok = stopping ? controller.stopRecording() : controller.startRecording();
    if (!ok) {
      flashFeedback(scope, 'matrix.feedback.failed', 'error');
      return;
    }
    flashFeedback(scope, stopping ? 'media.recordingStopped' : 'media.recordingStarted', 'ok');
  };

  return (
    <section className="panel media-section">
      <Text size="xs" c="dimmed" mb="sm">
        {t('media.recordSaveHint')}
      </Text>
      <Group gap="xs" wrap="wrap">
        <Button
          size="xs"
          variant={deviceRecording ? 'filled' : 'light'}
          color={deviceRecording ? 'red' : 'gray'}
          disabled={!connected || !online}
          onClick={toggleDeviceRecording}
        >
          {deviceRecording ? t('media.recordStop') : t('media.recordStart')}
        </Button>
        {deviceRecording ? (
          <Badge variant="light" color="red">
            {t('media.recordingActive')}
          </Badge>
        ) : null}
      </Group>
      {recordings.length === 0 ? (
        <Text size="xs" c="dimmed" mt="sm">
          {t('media.recordingsEmpty')}
        </Text>
      ) : (
        <Stack gap="xs" mt="sm" className="recording-list">
          {recordings.map((item) => (
            <div key={item.id} className="recording-item" data-recording={item.id}>
              <div className="recording-meta">
                <Text size="xs" fw={600}>
                  {t('media.recordingItem', { id: item.id })}
                </Text>
                <Text size="xs" c="dimmed" className="mono">
                  {formatClock(item.ms)} · {kib(item.bytes)}
                </Text>
              </div>
              <Group gap={4} wrap="nowrap">
                <Button
                  size="compact-xs"
                  variant="light"
                  disabled={!connected || !online}
                  onClick={() => {
                    if (recordingPlayback === item.id) {
                      controller.stopRecordingPlayback();
                    } else {
                      controller.playRecording(item.id);
                    }
                  }}
                >
                  {recordingPlayback === item.id
                    ? t('media.recordingStopPlay')
                    : t('media.recordingPlay')}
                </Button>
                <Button
                  size="compact-xs"
                  variant="light"
                  disabled={!connected || !online}
                  onClick={() => {
                    if (controller.downloadRecording(item.id)) {
                      flashFeedback(scope, 'media.recordingDownloading', 'info');
                    }
                  }}
                >
                  {t('media.recordingDownload')}
                </Button>
                <Button
                  size="compact-xs"
                  variant="light"
                  color="red"
                  disabled={!connected || !online}
                  onClick={() => {
                    if (controller.deleteRecording(item.id)) {
                      flashFeedback(scope, 'media.recordingDeleted', 'ok');
                    }
                  }}
                >
                  {t('media.recordingDelete')}
                </Button>
              </Group>
              {recordingDownload?.id === item.id ? (
                <Text size="xs" c="dimmed" className="mono">
                  {t('media.recordingDownloading', {
                    received: recordingDownload.received,
                    total: recordingDownload.total,
                  })}
                </Text>
              ) : null}
            </div>
          ))}
        </Stack>
      )}
    </section>
  );
}

export function DeviceCameraSection({ session, online = true }: MediaSectionProps) {
  const { t } = useTranslation();
  const controller = useMediaController(session);
  const snapshot = useMediaSnapshot(controller);
  const { connected, deviceVideo, fps } = snapshot;
  const bindCanvas = useCallback(
    (node: HTMLCanvasElement | null) => controller.bindCanvas(node),
    [controller],
  );

  return (
    <section className="panel media-section">
      <Group justify="space-between" mb="xs">
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
          {t('media.deviceCamera')}
        </Text>
        <Switch
          checked={deviceVideo}
          disabled={!connected || !online}
          onChange={(event) => controller.setDeviceVideo(event.currentTarget.checked)}
          label={t('media.watchDeviceCamera')}
        />
      </Group>
      <Text size="xs" c="dimmed" mb="sm">
        {t('media.deviceCameraHint')}
      </Text>
      <Group justify="space-between" mb="xs">
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
          {t('media.deviceView')}
        </Text>
        <Select
          size="xs"
          w={110}
          value={fps}
          onChange={(next) => controller.setFps(next ?? '1')}
          data={['1', '2', '3'].map((value) => ({ value, label: `${value} fps` }))}
          allowDeselect={false}
          aria-label={t('media.rate')}
        />
      </Group>
      <canvas
        ref={bindCanvas}
        width={CAMERA_WIDTH}
        height={CAMERA_HEIGHT}
        className="camera-canvas"
      />
      <Text size="xs" c="dimmed" mt="sm">
        {t('media.deviceViewHint')}
      </Text>
    </section>
  );
}

export function BrowserCameraSection({ session, online = true }: MediaSectionProps) {
  const { t } = useTranslation();
  const controller = useMediaController(session);
  const snapshot = useMediaSnapshot(controller);
  const { connected, remote, cameraRecording, cameraClip } = snapshot;
  const bindPreview = useCallback(
    (node: HTMLVideoElement | null) => controller.bindPreview(node),
    [controller],
  );

  return (
    <section className="panel media-section">
      <Group justify="space-between" mb="xs">
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
          {t('media.browserCamera')}
        </Text>
        <Switch
          checked={remote}
          disabled={!connected || !online}
          onChange={(event) => void controller.setRemote(event.currentTarget.checked)}
          label={t('media.sendCamera')}
        />
      </Group>
      <video ref={bindPreview} muted playsInline className="camera-preview" />
      <Text size="xs" c="dimmed" mt="xs">
        {t('media.sendCameraHint')}
      </Text>
      <div className="camera-recording">
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
          {t('media.browserRecording')}
        </Text>
        <Text size="xs" c="dimmed" mb="sm">
          {t('media.cameraRecordingHint')}
        </Text>
        <Group gap="xs" wrap="wrap">
          {cameraRecording ? (
            <Button size="xs" color="red" onClick={() => controller.stopCameraRecording()}>
              {t('media.stopCameraRecording')}
            </Button>
          ) : (
            <Button
              size="xs"
              variant="light"
              disabled={!remote || !online}
              onClick={() => controller.startCameraRecording()}
            >
              {t('media.startCameraRecording')}
            </Button>
          )}
          {cameraClip ? (
            <Button size="xs" variant="light" onClick={() => controller.downloadCameraClip()}>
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
    </section>
  );
}

function MediaAlerts({ session }: { session: DeviceSession }) {
  const { t } = useTranslation();
  const controller = useMediaController(session);
  const snapshot = useMediaSnapshot(controller);
  const insecure = typeof window !== 'undefined' && !window.isSecureContext;
  if (!snapshot.error && !insecure) {
    return null;
  }
  return (
    <>
      {snapshot.error ? (
        <Alert color="red" onClose={() => controller.setError(null)} withCloseButton>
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
    case 'media-prompt':
      content = <PromptSection {...props} />;
      break;
    case 'media-capture':
      content = <CaptureSection {...props} />;
      break;
    case 'media-recordings':
      content = <RecordingsSection {...props} />;
      break;
    case 'media-device-camera':
      content = <DeviceCameraSection {...props} />;
      break;
    case 'media-browser-camera':
      content = <BrowserCameraSection {...props} />;
      break;
  }
  if (!content) {
    return null;
  }
  return (
    <>
      <MediaAlerts session={props.session} />
      {content}
    </>
  );
}
