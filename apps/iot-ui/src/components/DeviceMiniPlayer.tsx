import { useState } from 'react';
import { ActionIcon, FileButton, Group, Slider, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { formatClock } from '../media';
import type { MediaController, MediaSnapshot } from '../mediaController';
import { BACKED, type DeviceState } from '../schemas';
import { DeviceVolumePopover } from './DeviceVolumePopover';
import {
  ExpandIcon,
  FolderIcon,
  MusicIcon,
  PauseIcon,
  PlayIcon,
  StopIcon,
} from './Icons';

/** Single-row mini player for one device's browser-side file playback. */
export function DeviceMiniPlayer({
  controller,
  media,
  state,
  online,
  canAudio,
  canCamera,
  scope,
  onOpenMedia,
}: {
  controller: MediaController;
  media: MediaSnapshot;
  state: DeviceState;
  online: boolean;
  canAudio: boolean;
  canCamera: boolean;
  scope: string;
  onOpenMedia: (pane: 'audio' | 'camera') => void;
}) {
  const { t } = useTranslation();
  const [dragging, setDragging] = useState<number | null>(null);
  const playback = (state.backed & BACKED.playback) !== 0;
  if (!canAudio && !canCamera && !playback) {
    return null;
  }
  const hasFile = media.file !== null || media.fileName !== null;
  const prepared = media.file !== null;
  const trackIndex = media.playlist.findIndex(
    (track) => track.id === media.currentTrackId,
  );
  const trackLabel =
    trackIndex >= 0
      ? ` · ${t('media.trackOf', {
          current: trackIndex + 1,
          total: media.playlist.length,
        })}`
      : '';
  const status = media.filePreparing
    ? t('media.filePreparing')
    : media.filePlaying
      ? t('tasks.filePlaying')
      : media.fileTotal > 0
        ? t('tasks.filePaused')
        : t('tasks.fileReady');
  const elapsed = dragging === null ? media.fileElapsed : (dragging / 100) * media.fileTotal;
  const openPane = canAudio || !canCamera ? 'audio' : 'camera';

  return (
    <section
      className={`mini-player${hasFile ? '' : ' is-idle'}`}
      aria-label={t('device.mediaDock')}
      data-empty={hasFile ? 'false' : 'true'}
    >
      <div className="mini-player-row">
        <span className="mini-player-icon" aria-hidden>
          <MusicIcon size={16} />
        </span>
        <div className="mini-player-copy">
          {hasFile ? (
            <>
              <Text size="xs" fw={600} truncate>
                {media.fileName ?? t('common.none')}
              </Text>
              <Text size="xs" c="dimmed" className="mono" truncate>
                {status}
                {trackLabel}
              </Text>
            </>
          ) : (
            <Text size="xs" c="dimmed" truncate>
              {t('device.mediaDock')} · {t('device.mediaIdle')}
            </Text>
          )}
        </div>
        <Group gap={2} wrap="nowrap" className="mini-player-actions">
          {canAudio ? (
            <FileButton
              multiple
              onChange={(next) => {
                if (next.length > 0) {
                  controller.addFiles(next);
                }
              }}
              accept="audio/*"
            >
              {(props) => (
                <ActionIcon
                  {...props}
                  size="sm"
                  variant="subtle"
                  color="gray"
                  aria-label={t('media.addAudio')}
                  title={t('media.addAudio')}
                >
                  <FolderIcon size={16} />
                </ActionIcon>
              )}
            </FileButton>
          ) : null}
          {hasFile ? (
            <>
              <ActionIcon
                size="sm"
                variant="subtle"
                color="gray"
                disabled={!online || !prepared || media.filePreparing}
                onClick={() => void controller.toggleFile()}
                aria-label={media.filePlaying ? t('media.pauseFile') : t('media.playFile')}
                title={media.filePlaying ? t('media.pauseFile') : t('media.playFile')}
              >
                {media.filePlaying ? <PauseIcon size={16} /> : <PlayIcon size={16} />}
              </ActionIcon>
              <ActionIcon
                size="sm"
                variant="subtle"
                color="gray"
                disabled={
                  !prepared ||
                  (!media.filePreparing &&
                    !media.filePlaying &&
                    media.filePosition === 0)
                }
                onClick={() => controller.stopFile()}
                aria-label={t('media.stopFile')}
                title={t('media.stopFile')}
              >
                <StopIcon size={16} />
              </ActionIcon>
            </>
          ) : null}
          {playback ? (
            <DeviceVolumePopover
              controller={controller}
              state={state}
              online={online}
              scope={scope}
              size="sm"
              iconSize={16}
            />
          ) : null}
          <ActionIcon
            size="sm"
            variant="subtle"
            color="gray"
            onClick={() => onOpenMedia(openPane)}
            aria-label={t('device.openMedia')}
            title={t('device.openMedia')}
          >
            <ExpandIcon size={15} />
          </ActionIcon>
        </Group>
      </div>
      {hasFile ? (
        <div className="mini-player-progress">
          <Slider
            size="xs"
            min={0}
            max={100}
            step={1}
            value={Math.round(dragging ?? media.filePosition)}
            disabled={!prepared || !online}
            thumbLabel={t('tasks.fileProgress', { name: media.fileName ?? '' })}
            label={(value) => formatClock((value / 100) * media.fileTotal)}
            onChange={(value) => setDragging(value)}
            onChangeEnd={(value) => {
              setDragging(null);
              controller.seekFile(value / 100);
            }}
          />
          <Group justify="space-between" gap="xs" wrap="nowrap" className="mini-player-time">
            <Text size="xs" c="dimmed" className="mono">
              {formatClock(elapsed)}
            </Text>
            <Text size="xs" c="dimmed" className="mono">
              {formatClock(media.fileTotal)}
            </Text>
          </Group>
        </div>
      ) : null}
    </section>
  );
}
