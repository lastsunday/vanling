import { useCallback, useEffect, useRef, useState } from 'react';
import {
  Alert,
  Anchor,
  Badge,
  Button,
  FileButton,
  Group,
  SegmentedControl,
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
import { useMediaController, useMediaSnapshot } from '../../mediaController';
import type { DeviceHistory } from '../../ring';
import { AUDIO_PHASES, BACKED, PLAYBACK_PHASES, type DeviceState } from '../../schemas';
import type { DeviceSession } from '../../session';
import { notify } from '../../toast';

export type MediaPane = 'audio' | 'camera';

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

/** Audio, local preview, camera and saved recordings share the device's media controller. */
export default function MediaPanel({
  session,
  volume,
  speaker,
  state,
  history,
  view,
  onSelect,
  send,
}: {
  session: DeviceSession;
  volume: number;
  speaker: boolean;
  state: DeviceState;
  history?: DeviceHistory;
  view: MediaPane;
  onSelect: (view: MediaPane) => void;
  send: ActionSender;
}) {
  const { t } = useTranslation();
  const controller = useMediaController(session);
  const snapshot = useMediaSnapshot(controller);
  const [dragging, setDragging] = useState<number | null>(null);
  const [localFile, setLocalFile] = useState<File | null>(null);
  const [localUrl, setLocalUrl] = useState<string | null>(null);
  const [localPlaying, setLocalPlaying] = useState(false);
  const [previewVolume, setPreviewVolume] = useState(80);
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const previewRef = useRef<HTMLVideoElement | null>(null);
  const recorderRef = useRef<MediaRecorder | null>(null);
  const chunksRef = useRef<Blob[]>([]);
  const [cameraRecording, setCameraRecording] = useState(false);
  const [cameraClip, setCameraClip] = useState<{ url: string; name: string } | null>(null);

  const bindCanvas = useCallback(
    (node: HTMLCanvasElement | null) => controller.bindCanvas(node),
    [controller],
  );
  const bindPreview = useCallback(
    (node: HTMLVideoElement | null) => {
      previewRef.current = node;
      controller.bindPreview(node);
    },
    [controller],
  );

  useEffect(
    () => () => {
      if (localUrl) {
        URL.revokeObjectURL(localUrl);
      }
    },
    [localUrl],
  );

  useEffect(
    () => () => {
      if (recorderRef.current && recorderRef.current.state !== 'inactive') {
        recorderRef.current.onstop = null;
        recorderRef.current.stop();
      }
      if (cameraClip) {
        URL.revokeObjectURL(cameraClip.url);
      }
    },
    [cameraClip],
  );

  useEffect(() => {
    const done = snapshot.downloadedRecording;
    if (!done) {
      return;
    }
    try {
      const blob = new Blob([done.bytes.slice().buffer], { type: 'application/octet-stream' });
      const url = URL.createObjectURL(blob);
      const anchor = document.createElement('a');
      anchor.href = url;
      anchor.download = `vanling-recording-${done.id}.vlr`;
      document.body.appendChild(anchor);
      anchor.click();
      anchor.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 0);
    } catch {
      // Automatic downloads may be blocked; the state still clears and the toast reports it.
    }
    notify('media.recordingDownloaded', 'ok');
    controller.clearDownloadedRecording();
  }, [snapshot.downloadedRecording, controller]);

  const {
    connected,
    listening,
    talking,
    deviceVideo,
    remote,
    fps,
    audioConfig,
    playVolume,
    file,
    fileName,
    filePlaying,
    filePosition,
    fileElapsed,
    fileTotal,
    recordings,
    deviceRecording,
    recordingPlayback,
    recordingDownload,
    error,
  } = snapshot;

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

  const setAudioConfig = (patch: Partial<AudioConfig>) =>
    controller.setAudioConfig({ ...audioConfig, ...patch });
  const recording = state.audio === 1;
  const playbackAbsent = (state.backed & BACKED.playback) === 0;
  const canRecord = (state.backed & BACKED.recording) !== 0;

  const chooseLocal = (next: File | null) => {
    if (!next) {
      return;
    }
    setLocalFile(next);
    setLocalUrl(URL.createObjectURL(next));
    setLocalPlaying(false);
  };

  const toggleLocal = () => {
    const audio = audioRef.current;
    if (!audio) {
      return;
    }
    if (audio.paused) {
      audio.volume = previewVolume / 100;
      void audio
        .play()
        .then(() => setLocalPlaying(true))
        .catch(() => notify('media.previewUnavailable', 'error'));
    } else {
      audio.pause();
      setLocalPlaying(false);
    }
  };

  const stopLocal = () => {
    const audio = audioRef.current;
    if (!audio) {
      return;
    }
    audio.pause();
    audio.currentTime = 0;
    setLocalPlaying(false);
  };

  const pushLocal = () => {
    if (!localFile) {
      return;
    }
    if (!connected) {
      notify('matrix.feedback.offline', 'error');
      return;
    }
    controller.chooseFile(localFile);
    void controller.toggleFile();
    notify('media.sentToDevice', 'ok');
  };

  const startCameraRecording = () => {
    const video = previewRef.current;
    const stream = video?.srcObject as MediaStream | null;
    if (!stream || typeof MediaRecorder === 'undefined') {
      notify('media.previewUnavailable', 'error');
      return;
    }
    try {
      const recorder = new MediaRecorder(stream);
      chunksRef.current = [];
      recorder.ondataavailable = (event) => {
        if (event.data.size > 0) {
          chunksRef.current.push(event.data);
        }
      };
      recorder.onstop = () => {
        const blob = new Blob(chunksRef.current, {
          type: recorder.mimeType || 'video/webm',
        });
        const url = URL.createObjectURL(blob);
        setCameraClip((current) => {
          if (current) {
            URL.revokeObjectURL(current.url);
          }
          return { url, name: `vanling-camera-${Date.now()}.webm` };
        });
        setCameraRecording(false);
        notify('media.cameraRecordingSaved', 'ok');
      };
      recorder.start();
      recorderRef.current = recorder;
      setCameraRecording(true);
      notify('media.cameraRecordingStarted', 'info');
    } catch {
      notify('media.previewUnavailable', 'error');
    }
  };

  const stopCameraRecording = () => {
    const recorder = recorderRef.current;
    if (recorder && recorder.state !== 'inactive') {
      recorder.stop();
    }
    recorderRef.current = null;
  };

  const downloadClip = () => {
    if (!cameraClip) {
      return;
    }
    const anchor = document.createElement('a');
    anchor.href = cameraClip.url;
    anchor.download = cameraClip.name;
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
  };

  const toggleDeviceRecording = () => {
    if (!connected) {
      notify('matrix.feedback.offline', 'error');
      return;
    }
    const stopping = deviceRecording;
    const ok = stopping ? controller.stopRecording() : controller.startRecording();
    if (!ok) {
      notify('matrix.feedback.failed', 'error');
      return;
    }
    notify(stopping ? 'media.recordingStopped' : 'media.recordingStarted', 'ok');
  };

  return (
    <Stack gap="md">
      <SegmentedControl
        className="media-tabs"
        size="sm"
        value={view}
        onChange={(next) => onSelect(next as MediaPane)}
        data={[
          { value: 'audio', label: t('media.tabs.audio') },
          { value: 'camera', label: t('media.tabs.camera') },
        ]}
      />
      {error ? (
        <Alert color="red" onClose={() => controller.setError(null)} withCloseButton>
          {error}
        </Alert>
      ) : null}

      {window.isSecureContext ? null : (
        <Alert color="yellow">
          <Text size="sm">{t('media.insecure')}</Text>
          <Text size="xs" c="dimmed">
            {t('media.insecureHint')}
          </Text>
          <Anchor href="/ca.der" download="vanling-ca.der" size="xs">
            {t('media.anchor')}
          </Anchor>
        </Alert>
      )}

      {view === 'audio' ? (
        <>
          <section className="media-group">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {t('media.localAudio')}
            </Text>
            <section className="panel">
              <Text size="xs" c="dimmed" mb="sm">
                {t('media.localAudioHint')}
              </Text>
              <Group gap="xs" wrap="wrap">
                <FileButton onChange={chooseLocal} accept="audio/*">
                  {(props) => (
                    <Button {...props} size="xs" variant="light">
                      {t('media.selectAudio')}
                    </Button>
                  )}
                </FileButton>
                <Button
                  size="xs"
                  disabled={!localFile}
                  onClick={toggleLocal}
                >
                  {localPlaying ? t('media.pauseFile') : t('media.localPreview')}
                </Button>
                <Button size="xs" variant="light" disabled={!localFile} onClick={stopLocal}>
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
              <audio
                ref={audioRef}
                src={localUrl ?? undefined}
                className="local-audio-element"
                onEnded={() => setLocalPlaying(false)}
                onPause={() => setLocalPlaying(false)}
              />
              <Slider
                mt="sm"
                label={t('media.previewVolume')}
                value={previewVolume}
                onChange={(next) => {
                  setPreviewVolume(next);
                  if (audioRef.current) {
                    audioRef.current.volume = next / 100;
                  }
                }}
                disabled={!localFile}
              />
            </section>
          </section>

          <section className="media-group">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {t('media.groups.capture')}
            </Text>
            <Stack gap="md">
              <section className="panel">
                <Group justify="space-between" mb="sm" wrap="wrap">
                  <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
                    {t('media.deviceMic')}
                  </Text>
                  <Group gap="xs">
                    <Badge variant="light" color={recording ? 'teal' : 'gray'}>
                      {t(`phases.audio.${AUDIO_PHASES[state.audio] ?? 'idle'}`)}
                    </Badge>
                  </Group>
                </Group>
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
          </section>

          <section className="media-group">
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {t('media.groups.speaker')}
            </Text>
            <Stack gap="md">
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
                  value={volume}
                  disabled={!connected || !speaker}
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
                    disabled={!connected || playbackAbsent}
                    onClick={() => void send({ op: 'playback', action: 'next' })}
                  >
                    {t('media.chime')}
                  </Button>
                  <Button
                    size="xs"
                    variant={state.muted ? 'filled' : 'light'}
                    color={state.muted ? 'yellow' : 'gray'}
                    disabled={!connected || playbackAbsent}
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

              <section className="panel">
                <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
                  {t('media.filePlayback')}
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
            </Stack>
          </section>

          {canRecord ? (
            <section className="media-group media-recordings">
              <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
                {t('media.deviceRecordings')}
              </Text>
              <section className="panel">
                <Text size="xs" c="dimmed" mb="sm">
                  {t('media.recordSaveHint')}
                </Text>
                <Group gap="xs" wrap="wrap">
                  <Button
                    size="xs"
                    variant={deviceRecording ? 'filled' : 'light'}
                    color={deviceRecording ? 'red' : 'gray'}
                    disabled={!connected}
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
                            disabled={!connected}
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
                            disabled={!connected}
                            onClick={() => {
                              if (controller.downloadRecording(item.id)) {
                                notify('media.recordingDownloading', 'info');
                              }
                            }}
                          >
                            {t('media.recordingDownload')}
                          </Button>
                          <Button
                            size="compact-xs"
                            variant="light"
                            color="red"
                            disabled={!connected}
                            onClick={() => {
                              if (controller.deleteRecording(item.id)) {
                                notify('media.recordingDeleted', 'ok');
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
            </section>
          ) : (
            <Text size="xs" c="dimmed">
              {t('media.recordingAbsent')}
            </Text>
          )}

          <details className="panel media-advanced">
            <summary>{t('media.groups.advanced')}</summary>
            <Stack gap="sm" mt="md">
              <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
                {t('media.liveLink')}
              </Text>
              <Group grow align="flex-start">
                <Select
                  label={t('media.frameMs')}
                  value={String(audioConfig.frameMs)}
                  onChange={(next) => next && setAudioConfig({ frameMs: Number(next) as FrameMs })}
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

              <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mt="xs">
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
            </Stack>
          </details>
        </>
      ) : null}

      {view === 'camera' ? (
        <>
          <section className="panel">
            <Group justify="space-between" mb="xs">
              <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
                {t('media.deviceCamera')}
              </Text>
              <Switch
                checked={deviceVideo}
                disabled={!connected}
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

          <section className="panel">
            <Group justify="space-between" mb="xs">
              <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
                {t('media.browserCamera')}
              </Text>
              <Switch
                checked={remote}
                disabled={!connected}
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
                  <Button size="xs" color="red" onClick={stopCameraRecording}>
                    {t('media.stopCameraRecording')}
                  </Button>
                ) : (
                  <Button
                    size="xs"
                    variant="light"
                    disabled={!remote}
                    onClick={startCameraRecording}
                  >
                    {t('media.startCameraRecording')}
                  </Button>
                )}
                {cameraClip ? (
                  <Button size="xs" variant="light" onClick={downloadClip}>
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
        </>
      ) : null}
    </Stack>
  );
}
