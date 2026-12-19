import { useState } from 'react';
import { ActionIcon, FileButton, Group, Popover, Slider, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { formatClock } from '../media';
import type { MediaController, MediaSnapshot } from '../mediaController';
import { reportFeedback } from './DeviceControls';
import { BACKED, type DeviceState } from '../schemas';
import {
  ExpandIcon,
  FolderIcon,
  MusicIcon,
  PauseIcon,
  PlayIcon,
  StopIcon,
  VolumeIcon,
  VolumeMuteIcon,
} from './Icons';
import { RemoteSlider } from './RemoteSlider';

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
  const status = media.filePlaying
    ? t('tasks.filePlaying')
    : media.fileTotal > 0
      ? t('tasks.filePaused')
      : t('tasks.fileReady');
  const elapsed = dragging === null ? media.fileElapsed : (dragging / 100) * media.fileTotal;
  const openPane = canAudio || !canCamera ? 'audio' : 'camera';
  const toggleMute = () => {
    if (!online) {
      reportFeedback('offline', scope);
      return;
    }
    const ok = controller.getSession().sendAction({
      op: 'playback',
      action: 'mute',
      muted: !state.muted,
    });
    reportFeedback(ok ? 'sent' : 'failed', scope);
  };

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
              onChange={(next) => {
                if (next) {
                  controller.chooseFile(next);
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
                  aria-label={t('media.chooseFile')}
                  title={t('media.chooseFile')}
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
                disabled={!online || !prepared}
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
                disabled={!prepared || (!media.filePlaying && media.filePosition === 0)}
                onClick={() => controller.stopFile()}
                aria-label={t('media.stopFile')}
                title={t('media.stopFile')}
              >
                <StopIcon size={16} />
              </ActionIcon>
            </>
          ) : null}
          {playback ? (
            <Popover position="bottom-end" offset={6} shadow="md" withinPortal hideDetached={false} width={210}>
              <Popover.Target>
                <ActionIcon
                  size="sm"
                  variant="subtle"
                  color="gray"
                  aria-label={t('media.deviceVolume')}
                  title={t('media.deviceVolume')}
                >
                  {state.muted ? <VolumeMuteIcon size={16} /> : <VolumeIcon size={16} />}
                </ActionIcon>
              </Popover.Target>
              <Popover.Dropdown className="card-popover">
                <Group justify="space-between" gap="xs" mb="xs" wrap="nowrap">
                  <Text size="xs" c="dimmed">
                    {t('media.deviceVolume')}
                  </Text>
                  <ActionIcon
                    size="sm"
                    variant={state.muted ? 'filled' : 'subtle'}
                    color={state.muted ? 'yellow' : 'gray'}
                    disabled={!online}
                    onClick={toggleMute}
                    aria-label={state.muted ? t('media.unmute') : t('media.mute')}
                    title={state.muted ? t('media.unmute') : t('media.mute')}
                  >
                    {state.muted ? <VolumeMuteIcon size={15} /> : <VolumeIcon size={15} />}
                  </ActionIcon>
                </Group>
                <RemoteSlider
                  label={t('media.deviceVolume')}
                  value={state.volume}
                  disabled={!online}
                  onCommit={(next) => controller.setDeviceVolume(next)}
                />
              </Popover.Dropdown>
            </Popover>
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
