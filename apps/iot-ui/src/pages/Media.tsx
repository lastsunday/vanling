import { useEffect, useRef, useState } from 'react';
import { Alert, Anchor, Button, Card, FileButton, Group, Select, Slider, Stack, Switch, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { RemoteSlider } from '../components/RemoteSlider';
import type { DeviceStream } from '../api';
import { CAMERA_HEIGHT, CAMERA_WIDTH, useMedia } from '../media';

/**
 * The call bench: the device's microphone and camera, the browser's microphone and camera,
 * and the speaker as a sink for either a live voice or a file.
 */
export function Media({
  stream,
  connected,
}: {
  stream: DeviceStream | null;
  connected: boolean;
}) {
  const { t } = useTranslation();
  const [listening, setListening] = useState(false);
  const [talking, setTalking] = useState(false);
  const [deviceVideo, setDeviceVideo] = useState(false);
  const [remote, setRemote] = useState(false);
  const [fps, setFps] = useState('10');
  const [deviceVolume, setDeviceVolume] = useState(60);
  const [playVolume, setPlayVolume] = useState(80);
  const [file, setFile] = useState<File | null>(null);
  const [filePlaying, setFilePlaying] = useState(false);
  const [position, setPosition] = useState(0);
  const [dragging, setDragging] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const preview = useRef<HTMLVideoElement>(null);

  const session = useMedia(
    {
      sendBinary: (frame) => stream?.sendBinary(frame) ?? false,
      onDeviceFrame: () => undefined,
      connected,
      onFileEnded: () => {
        setFilePlaying(false);
        setPosition(0);
      },
      // The bar only has to move when its percentage does: a file frame lands every 50 ms.
      onFileProgress: (status) => {
        setFilePlaying(status.playing);
        const percent = status.total === 0 ? 0 : Math.round((status.sent / status.total) * 100);
        setPosition((previous) => (previous === percent ? previous : percent));
      },
      flushSpeaker: () => stream?.flushSpeaker(),
    },
    canvas,
  );

  useEffect(() => {
    if (!stream || !connected) {
      return;
    }
    return stream.onBinary((payload) => session.handleBinary(new Uint8Array(payload)));
  }, [stream, connected, session]);

  useEffect(() => {
    if (!connected) {
      return;
    }
    stream?.sendMedia({
      audio: listening,
      video: deviceVideo,
      remote,
      fps: Number(fps),
      volume: deviceVolume,
    });
  }, [stream, connected, listening, deviceVideo, remote, fps, deviceVolume]);

  useEffect(() => {
    session.setPlaybackVolume(playVolume);
  }, [session, playVolume]);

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
    setListening(false);
    setTalking(false);
    setRemote(false);
    setDeviceVideo(false);
    setFilePlaying(false);
    setPosition(0);
  }, [connected, session]);

  useEffect(
    () => () => {
      stream?.sendMedia({ audio: false, video: false, remote: false });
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
            onChange={(next) => setFps(next ?? '10')}
            data={['5', '10']}
            allowDeselect={false}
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
            value={deviceVolume}
            onCommit={(next) => setDeviceVolume(next)}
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
          label={(value) => `${value}%`}
          marks={[{ value: 0 }, { value: 50 }, { value: 100 }]}
        />
        <Text size="xs" c="dimmed" truncate mt="xs">
          {file?.name ?? t('common.none')}
        </Text>
      </Card>
    </Stack>
  );
}
