import { useCallback, useEffect, useState, type ReactNode } from 'react';
import {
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
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../../action';
import { RemoteSlider } from '../RemoteSlider';
import { TimeSeries, type ChartSeries } from '../TimeSeries';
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
import { AUDIO_PHASES, BACKED, PLAYBACK_PHASES, type DeviceState } from '../../schemas';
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

function AdvancedPopover({ children }: { children: ReactNode }) {
  const { t } = useTranslation();
  return (
    <Popover position="bottom-end" offset={6} shadow="md" withinPortal width={320}>
      <Popover.Target>
        <Button size="compact-xs" variant="light">
          {t('media.advancedParams')}
        </Button>
      </Popover.Target>
      <Popover.Dropdown className="card-popover media-advanced-popover">
        <Stack gap="sm">{children}</Stack>
      </Popover.Dropdown>
    </Popover>
  );
}

export function LocalAudioSection({ session }: MediaSectionProps) {
  const { t } = useTranslation();
  const controller = useMediaController(session);
  const snapshot = useMediaSnapshot(controller);
  const scope = session.getEntry().address;
  const { localFile, localPlaying, previewVolume, connected } = snapshot;

  const pushLocal = () => {
    if (!localFile) {
      return;
    }
    if (!connected) {
      flashFeedback(scope, 'matrix.feedback.offline', 'error');
      return;
    }
    controller.chooseFile(localFile);
    void controller.toggleFile();
    flashFeedback(scope, 'media.sentToDevice', 'ok');
  };

  return (
    <section className="panel media-section">
      <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
        {t('media.localAudio')}
      </Text>
      <Text size="xs" c="dimmed" mb="sm">
        {t('media.localAudioHint')}
      </Text>
      <Group gap="xs" wrap="wrap">
        <FileButton onChange={(next) => controller.chooseLocal(next)} accept="audio/*">
          {(props) => (
            <Button {...props} size="xs" variant="light">
              {t('media.selectAudio')}
            </Button>
          )}
        </FileButton>
        <Button size="xs" disabled={!localFile} onClick={() => controller.toggleLocal()}>
          {localPlaying ? t('media.pauseFile') : t('media.localPreview')}
        </Button>
        <Button
          size="xs"
          variant="light"
          disabled={!localFile}
          onClick={() => controller.stopLocal()}
        >
          {t('media.stopPreview')}
        </Button>
        <Button
          size="xs"
          variant="light"
          disabled={!localFile || !connected}
          onClick={pushLocal}
        >
          {t('media.pushToDevice')}
        </Button>
      </Group>
      <Text size="xs" c="dimmed" mt="xs" truncate>
        {localFile?.name ?? t('media.noLocalAudio')}
      </Text>
      <Slider
        mt="sm"
        label={t('media.previewVolume')}
        value={previewVolume}
        disabled={!localFile}
        onChange={(next) => controller.setPreviewVolume(next)}
      />
    </section>
  );
}

export function MediaFileSection({ session }: MediaSectionProps) {
  const { t } = useTranslation();
  const controller = useMediaController(session);
  const snapshot = useMediaSnapshot(controller);
  const [dragging, setDragging] = useState<number | null>(null);
  const {
    file,
    fileName,
    filePlaying,
    filePosition,
    fileElapsed,
    fileTotal,
    connected,
    audioConfig,
  } = snapshot;
  const setAudioConfig = (patch: Partial<AudioConfig>) =>
    controller.setAudioConfig({ ...audioConfig, ...patch });

  return (
    <section className="panel media-section">
      <Group justify="space-between" mb="xs" gap="xs" wrap="nowrap">
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
          {t('media.filePlayback')}
        </Text>
        <AdvancedPopover>
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('media.fileTransport')}
          </Text>
          <Group grow align="flex-start">
            <Select
              label={t('media.fileBitrate')}
              value={String(audioConfig.fileBitrate)}
              onChange={(next) => next && setAudioConfig({ fileBitrate: Number(next) })}
              data={FILE_RATE_CHOICES}
              allowDeselect={false}
            />
            <Select
              label={t('media.fileBatch')}
              value={String(audioConfig.fileBatch)}
              onChange={(next) => next && setAudioConfig({ fileBatch: Number(next) })}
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
        </AdvancedPopover>
      </Group>
      <Text size="xs" c="dimmed" className="mono media-param-summary" mb="sm">
        {t('media.fileSummary', {
          bitrate: audioConfig.fileBitrate / 1_000,
          batch: audioConfig.fileBatch,
        })}
      </Text>
      <Group>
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
            <Button {...props} size="xs" variant="light">
              {t('media.chooseFile')}
            </Button>
          )}
        </FileButton>
        <Button
          size="xs"
          disabled={!file || !connected}
          onClick={() => void controller.toggleFile()}
        >
          {filePlaying ? t('media.pauseFile') : t('media.playFile')}
        </Button>
        <Button
          size="xs"
          variant="light"
          disabled={filePosition === 0 && !filePlaying}
          onClick={() => controller.stopFile()}
        >
          {t('media.stopFile')}
        </Button>
      </Group>
      <Slider
        mt="sm"
        value={dragging ?? filePosition}
        disabled={!file || !connected}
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
          {formatClock(dragging === null ? fileElapsed : (dragging / 100) * fileTotal)}
        </Text>
        <Text size="xs" c="dimmed" className="mono">
          {formatClock(fileTotal)}
        </Text>
      </Group>
      <Text size="xs" c="dimmed" truncate mt="xs">
        {file?.name ?? fileName ?? t('common.none')}
      </Text>
    </section>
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

export function SpeakerSection({ session, state, send, online = true }: MediaSectionProps) {
  const { t } = useTranslation();
  const controller = useMediaController(session);
  const snapshot = useMediaSnapshot(controller);
  const { connected } = snapshot;
  const playbackAbsent = (state.backed & BACKED.playback) === 0;

  return (
    <Stack gap="md" className="media-section">
      <section className="panel">
        <Group justify="space-between" mb="xs">
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
            {t('media.speaker')}
          </Text>
          {playbackAbsent ? (
            <Badge variant="light" color="gray">
              {t('overview.absent')}
            </Badge>
          ) : (
            <Badge variant="light" color={state.playback === 1 ? 'teal' : 'gray'}>
              {t(`phases.playback.${PLAYBACK_PHASES[state.playback] ?? 'idle'}`)}
            </Badge>
          )}
        </Group>
        <Text size="xs" c="dimmed" mb="sm">
          {t('media.speakerHint')}
        </Text>
        <RemoteSlider
          label={t('media.deviceVolume')}
          value={state.volume}
          disabled={!connected || playbackAbsent || !online}
          onCommit={(next) => controller.setDeviceVolume(next)}
        />
        <Text size="xs" c="dimmed" mt="xs">
          {t('media.deviceVolumeHint')}
        </Text>
      </section>

      <section className="panel">
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
          {t('media.playbackControl')}
        </Text>
        <Group gap="xs">
          <Button
            size="xs"
            variant="light"
            disabled={!connected || playbackAbsent || !online}
            onClick={() => void send({ op: 'playback', action: 'next' })}
          >
            {t('media.chime')}
          </Button>
          <Button
            size="xs"
            variant={state.muted ? 'filled' : 'light'}
            color={state.muted ? 'yellow' : 'gray'}
            disabled={!connected || playbackAbsent || !online}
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
        <Text size="xs" c="dimmed" mt="xs">
          {t('media.chimeHint')}
        </Text>
      </section>
    </Stack>
  );
}

export function MediaPlaybackSection(props: MediaSectionProps) {
  const canAudio = (props.state.backed & BACKED.audio) !== 0;
  const canPlayback = (props.state.backed & BACKED.playback) !== 0;

  return (
    <Stack gap="md" className="media-section">
      {canAudio ? (
        <>
          <MediaFileSection {...props} />
          <LocalAudioSection {...props} />
        </>
      ) : null}
      {canPlayback ? <SpeakerSection {...props} /> : null}
    </Stack>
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
