import { useEffect, useRef, useState } from 'react';
import { Alert, Anchor, Button, Card, FileButton, Group, Select, Slider, Stack, Switch, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { RemoteSlider } from '../components/RemoteSlider';
import type { DeviceStream } from '../api';
import {
  CAMERA_HEIGHT,
  CAMERA_WIDTH,
  DEFAULT_AUDIO_CONFIG,
  FILE_BATCH_OPTIONS,
  FILE_BITRATES,
  FRAME_MS_OPTIONS,
  LIVE_BITRATES,
  formatClock,
  useMedia,
  type AudioConfig,
  type FrameMs,
} from '../media';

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

/**
 * The call bench: the device's microphone and camera, the browser's microphone and camera,
 * and the speaker as a sink for either a live voice or a file.
 */
export function Media({
  stream,
  connected,
  volume,
  speaker,
}: {
  stream: DeviceStream | null;
  connected: boolean;
  volume: number;
  speaker: boolean;
}) {
  const { t } = useTranslation();
  const [listening, setListening] = useState(false);
  const [talking, setTalking] = useState(false);
  const [deviceVideo, setDeviceVideo] = useState(false);
  const [remote, setRemote] = useState(false);
  const [fps, setFps] = useState('1');
  const [audioConfig, setAudioConfig] = useState<AudioConfig>(DEFAULT_AUDIO_CONFIG);
  const [playVolume, setPlayVolume] = useState(80);
  const [file, setFile] = useState<File | null>(null);
  const [filePlaying, setFilePlaying] = useState(false);
  const [position, setPosition] = useState(0);
  const [clock, setClock] = useState({ elapsed: 0, total: 0 });
  const [dragging, setDragging] = useState<number | null>(null);
  const askedAudio = useRef(false);
  const [error, setError] = useState<string | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const preview = useRef<HTMLVideoElement>(null);

  const session = useMedia(
    {
      sendBinary: (frame) => stream?.sendBinary(frame) ?? false,
      sendVideo: (frame) => stream?.sendVideo(frame) ?? false,
      onDeviceFrame: () => undefined,
      connected,
      onFileEnded: () => {
        setFilePlaying(false);
        setPosition(0);
        setClock((previous) => ({ ...previous, elapsed: 0 }));
      },
      // A batch lands every 200 ms, so the clock advances in 0.2 s steps.
      onFileProgress: (status) => {
        setFilePlaying(status.playing);
        const percent = status.total === 0 ? 0 : Math.round((status.sent / status.total) * 100);
        setPosition((previous) => (previous === percent ? previous : percent));
        setClock({
          elapsed: status.sent * status.frameMs,
          total: status.total * status.frameMs,
        });
      },
      flushSpeaker: () => stream?.flushSpeaker() ?? false,
    },
    canvas,
  );

  useEffect(() => {
    if (!stream || !connected) {
      return;
    }
    const stopControl = stream.onBinary((payload) => session.handleBinary(new Uint8Array(payload)));
    const stopVideo = stream.onVideoBinary((payload) =>
      session.handleBinary(new Uint8Array(payload)),
    );
    return () => {
      stopControl();
      stopVideo();
    };
  }, [stream, connected, session]);

  // `/ws` carries mic demand; volume is sent only when the user moves the slider.
  useEffect(() => {
    if (!stream || !connected) {
      return;
    }
    if (!askedAudio.current && !listening) {
      return;
    }
    askedAudio.current = listening;
    stream.sendMedia({ audio: listening });
  }, [stream, connected, listening]);

  // Keep the camera lane open only while one of its two switches is on.
  useEffect(() => {
    if (!connected) {
      return;
    }
    if (!deviceVideo && !remote) {
      stream?.closeVideo();
      return;
    }
    stream?.openVideo({ video: deviceVideo, remote, fps: Number(fps) });
  }, [stream, connected, deviceVideo, remote, fps]);

  useEffect(() => {
    session.setPlaybackVolume(playVolume);
  }, [session, playVolume]);

  useEffect(() => {
    session.setAudioConfig(audioConfig);
  }, [session, audioConfig]);

  useEffect(() => {
    if (remote && connected) {
      session.startCameraFrames(Number(fps));
    }
  }, [session, remote, connected, fps]);

  // A dropped socket would leave the captures running and the panel packing frames nobody
  // reads; the device clears its own lanes when the session ends.
  useEffect(() => {
    if (connected) {
      return;
    }
    session.stopMicrophone();
    session.stopFile();
    session.stopCamera();
    session.stopPlayback();
    stream?.closeVideo();
    setListening(false);
    setTalking(false);
    setRemote(false);
    setDeviceVideo(false);
    setFilePlaying(false);
    setPosition(0);
  }, [connected, session]);

  useEffect(
    () => () => {
      stream?.sendMedia({ audio: false });
      stream?.closeVideo();
    },
    [stream],
  );

  const fail = (problem: unknown) => setError(problem instanceof Error ? problem.message : String(problem));

  const toggleListen = (next: boolean) => {
    setError(null);
    if (!next) {
      session.stopPlayback();
      setListening(false);
      return;
    }
    // One context serves both directions; it must be created from this gesture.
    session.startPlayback();
    setListening(true);
  };

  const toggleTalk = async (next: boolean) => {
    setError(null);
    if (!next) {
      session.stopMicrophone();
      setTalking(false);
      return;
    }
    try {
      await session.startMicrophone();
      setTalking(true);
    } catch (problem) {
      fail(problem);
    }
  };

  const toggleDeviceVideo = (next: boolean) => {
    setDeviceVideo(next);
  };

  const toggleRemote = async (next: boolean) => {
    setError(null);
    if (!next) {
      session.stopCamera();
      setRemote(false);
      return;
    }
    try {
      const media = await session.startCamera();
      if (preview.current) {
        preview.current.srcObject = media;
        await preview.current.play();
      }
      session.startCameraFrames(Number(fps));
      setRemote(true);
    } catch (problem) {
      fail(problem);
    }
  };

  const playFile = async () => {
    if (!file) {
      return;
    }
    setError(null);
    try {
      session.startPlayback();
      await session.playFile(file);
      setFilePlaying(true);
    } catch (problem) {
      fail(problem);
    }
  };

  const toggleFile = async () => {
    setError(null);
    if (filePlaying) {
      session.pauseFile();
      return;
    }
    // A stopped file is back at zero, so this starts it over; a paused one continues.
    if (position > 0 && position < 100) {
      session.resumeFile();
      return;
    }
    await playFile();
  };

  return (
    <Stack gap="md">
      {error ? (
        <Alert color="red" onClose={() => setError(null)} withCloseButton>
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

      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
          {t('media.call')}
        </Text>
        <Stack gap="sm">
          <Switch
            checked={listening}
            disabled={!connected}
            onChange={(event) => toggleListen(event.currentTarget.checked)}
            label={t('media.listen')}
            description={t('media.listenHint')}
          />
          <Switch
            checked={talking}
            disabled={!connected}
            onChange={(event) => void toggleTalk(event.currentTarget.checked)}
            label={t('media.talk')}
            description={t('media.talkHint')}
          />
          <RemoteSlider
            label={t('media.playbackVolume')}
            value={playVolume}
            onCommit={(next) => setPlayVolume(next)}
          />
          <Text size="xs" c="dimmed">
            {t('media.playbackVolumeHint')}
          </Text>
          <Switch
            checked={deviceVideo}
            disabled={!connected}
            onChange={(event) => void toggleDeviceVideo(event.currentTarget.checked)}
            label={t('media.deviceCamera')}
            description={t('media.deviceCameraHint')}
          />
        </Stack>
      </Card>

      <Card withBorder padding="md" radius="md">
        <Group justify="space-between" mb="xs">
          <Text size="xs" c="dimmed" tt="uppercase">
            {t('media.deviceView')}
          </Text>
          <Select
            size="xs"
            w={110}
            value={fps}
            onChange={(next) => setFps(next ?? '1')}
            data={['1', '2', '3'].map((value) => ({ value, label: `${value} fps` }))}
            allowDeselect={false}
            aria-label={t('media.rate')}
          />
        </Group>
        <canvas
          ref={canvas}
          width={CAMERA_WIDTH}
          height={CAMERA_HEIGHT}
          style={{
            width: '100%',
            maxWidth: 480,
            aspectRatio: '4 / 3',
            background: '#111',
            imageRendering: 'auto',
          }}
        />
        <Text size="xs" c="dimmed" mt="sm">
          {t('media.deviceViewHint')}
        </Text>
      </Card>

      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
          {t('media.browserCamera')}
        </Text>
        <video
          ref={preview}
          muted
          playsInline
          style={{ width: '100%', maxWidth: 320, aspectRatio: '4 / 3', background: '#111' }}
        />
        <Group mt="sm">
          <Switch
            checked={remote}
            disabled={!connected}
            onChange={(event) => void toggleRemote(event.currentTarget.checked)}
            label={t('media.sendCamera')}
          />
        </Group>
        <Text size="xs" c="dimmed" mt="xs">
          {t('media.sendCameraHint')}
        </Text>
      </Card>

      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
          {t('media.audioParams')}
        </Text>
        <Stack gap="sm">
          <Select
            label={t('media.frameMs')}
            value={String(audioConfig.frameMs)}
            onChange={(next) =>
              next &&
              setAudioConfig((previous) => ({ ...previous, frameMs: Number(next) as FrameMs }))
            }
            data={FRAME_CHOICES}
            allowDeselect={false}
          />
          <Select
            label={t('media.liveBitrate')}
            value={String(audioConfig.liveBitrate)}
            onChange={(next) =>
              next &&
              setAudioConfig((previous) => ({ ...previous, liveBitrate: Number(next) }))
            }
            data={LIVE_RATE_CHOICES}
            allowDeselect={false}
          />
          <Select
            label={t('media.fileBitrate')}
            value={String(audioConfig.fileBitrate)}
            onChange={(next) =>
              next &&
              setAudioConfig((previous) => ({ ...previous, fileBitrate: Number(next) }))
            }
            data={FILE_RATE_CHOICES}
            allowDeselect={false}
          />
          <Select
            label={t('media.fileBatch')}
            value={String(audioConfig.fileBatch)}
            onChange={(next) =>
              next &&
              setAudioConfig((previous) => ({ ...previous, fileBatch: Number(next) }))
            }
            data={BATCH_CHOICES}
            allowDeselect={false}
          />
        </Stack>
        <Text size="xs" c="dimmed" mt="sm">
          {t('media.audioParamsHint')}
        </Text>
        <Text size="xs" c="dimmed" mt="xs">
          {t('media.fixedFormatHint')}
        </Text>
      </Card>

      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
          {t('media.speaker')}
        </Text>
        <Text size="xs" c="dimmed" mb="sm">
          {t('media.speakerHint')}
        </Text>
        <Stack gap="xs" mb="sm">
          <RemoteSlider
            label={t('media.deviceVolume')}
            value={volume}
            disabled={!connected || !speaker}
            onCommit={(next) => stream?.sendMedia({ volume: next })}
          />
          <Text size="xs" c="dimmed">
            {t('media.deviceVolumeHint')}
          </Text>
        </Stack>
        <Group>
          <FileButton onChange={setFile} accept="audio/*">
            {(props) => (
              <Button {...props} size="xs" variant="light">
                {t('media.chooseFile')}
              </Button>
            )}
          </FileButton>
          <Button size="xs" disabled={!file || !connected} onClick={() => void toggleFile()}>
            {filePlaying ? t('media.pauseFile') : t('media.playFile')}
          </Button>
          <Button
            size="xs"
            variant="light"
            disabled={position === 0 && !filePlaying}
            onClick={() => session.stopFile()}
          >
            {t('media.stopFile')}
          </Button>
        </Group>
        <Slider
          mt="sm"
          value={dragging ?? position}
          disabled={!file || !connected}
          onChange={(next) => setDragging(next)}
          onChangeEnd={(next) => {
            setDragging(null);
            session.seekFile(next / 100);
          }}
          label={(value) => formatClock((value / 100) * clock.total)}
          marks={[{ value: 0 }, { value: 50 }, { value: 100 }]}
        />
        <Group justify="space-between" mt="xs">
          <Text size="xs" className="mono">
            {formatClock(dragging === null ? clock.elapsed : (dragging / 100) * clock.total)}
          </Text>
          <Text size="xs" c="dimmed" className="mono">
            {formatClock(clock.total)}
          </Text>
        </Group>
        <Text size="xs" c="dimmed" truncate mt="xs">
          {file?.name ?? t('common.none')}
        </Text>
      </Card>
    </Stack>
  );
}
