import { useEffect, useRef, useState } from 'react';
import { Alert, Anchor, Button, Card, FileButton, Group, Select, Stack, Switch, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { RemoteSlider } from '../components/RemoteSlider';
import type { DeviceStream } from '../api';
import { VIDEO_HEIGHT, VIDEO_WIDTH, useMedia } from '../media';
import type { Action } from '../schemas';

/**
 * The call bench: the device's microphone and camera, the browser's microphone and camera,
 * and the speaker as a sink for either a live voice or a file.
 */
export function Media({
  stream,
  connected,
  send,
}: {
  stream: DeviceStream | null;
  connected: boolean;
  send: (action: Action) => Promise<void>;
}) {
  const { t } = useTranslation();
  const [audio, setAudio] = useState(false);
  const [deviceVideo, setDeviceVideo] = useState(false);
  const [remote, setRemote] = useState(false);
  const [fps, setFps] = useState('10');
  const [volume, setVolume] = useState(60);
  const [file, setFile] = useState<File | null>(null);
  const [filePlaying, setFilePlaying] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const preview = useRef<HTMLVideoElement>(null);

  const session = useMedia(
    {
      sendBinary: (frame) => stream?.sendBinary(frame) ?? false,
      onDeviceFrame: () => undefined,
      connected,
      onFileEnded: () => setFilePlaying(false),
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
      audio,
      video: deviceVideo,
      remote,
      fps: Number(fps),
      volume,
    });
  }, [stream, connected, audio, deviceVideo, remote, fps, volume]);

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
    setAudio(false);
    setRemote(false);
    setDeviceVideo(false);
    setFilePlaying(false);
  }, [connected, session]);

  useEffect(
    () => () => {
      stream?.sendMedia({ audio: false, video: false, remote: false });
    },
    [stream],
  );

  const fail = (problem: unknown) => setError(problem instanceof Error ? problem.message : String(problem));

  const toggleAudio = async (next: boolean) => {
    setError(null);
    if (!next) {
      session.stopMicrophone();
      setAudio(false);
      return;
    }
    try {
      // One context for both directions; it must be created from this gesture.
      session.startPlayback();
      await session.startMicrophone();
      setAudio(true);
    } catch (problem) {
      fail(problem);
    }
  };

  const toggleDeviceVideo = async (next: boolean) => {
    setDeviceVideo(next);
    if (next) {
      // The camera's frames only exist while its page is the one being drawn.
      await send({ op: 'page', path: 'camera' });
    }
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
      await send({ op: 'page', path: 'camera' });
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
            checked={audio}
            disabled={!connected}
            onChange={(event) => void toggleAudio(event.currentTarget.checked)}
            label={t('media.microphone')}
            description={t('media.microphoneHint')}
          />
          <RemoteSlider
            label={t('media.volume')}
            value={volume}
            onCommit={(next) => setVolume(next)}
          />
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
          width={VIDEO_WIDTH}
          height={VIDEO_HEIGHT}
          style={{
            width: '100%',
            maxWidth: 480,
            aspectRatio: '4 / 3',
            background: '#111',
            imageRendering: 'pixelated',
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
        <Group>
          <FileButton onChange={setFile} accept="audio/*">
            {(props) => (
              <Button {...props} size="xs" variant="light">
                {t('media.chooseFile')}
              </Button>
            )}
          </FileButton>
          <Button
            size="xs"
            disabled={!file || !connected || filePlaying}
            onClick={() => void playFile()}
          >
            {t('media.playFile')}
          </Button>
          <Button
            size="xs"
            variant="light"
            disabled={!filePlaying}
            onClick={() => {
              session.stopFile();
              setFilePlaying(false);
            }}
          >
            {t('media.stopFile')}
          </Button>
          <Text size="xs" c="dimmed" truncate>
            {file?.name ?? t('common.none')}
          </Text>
        </Group>
      </Card>
    </Stack>
  );
}
