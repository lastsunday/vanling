import { ActionIcon, Group, Popover, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { MediaController } from '../mediaController';
import type { DeviceState } from '../schemas';
import { reportFeedback } from './DeviceControls';
import { VolumeIcon, VolumeMuteIcon } from './Icons';
import { RemoteSlider } from './RemoteSlider';

/** Mute toggle, volume slider and hint; used inside the volume popover and the overflow pane. */
export function DeviceVolumeControls({
  controller,
  state,
  online,
  scope,
  localFeedback = true,
}: {
  controller: MediaController;
  state: DeviceState;
  online: boolean;
  scope: string;
  localFeedback?: boolean;
}) {
  const { t } = useTranslation();
  const toggleMute = () => {
    if (!online) {
      if (localFeedback) {
        reportFeedback('offline', scope);
      }
      return;
    }
    const ok = controller.getSession().sendAction({
      op: 'playback',
      action: 'mute',
      muted: !state.muted,
    });
    if (localFeedback) {
      reportFeedback(ok ? 'sent' : 'failed', scope);
    }
  };

  return (
    <>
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
      <Text size="xs" c="dimmed" mt="xs">
        {t('media.deviceVolumeHint')}
      </Text>
    </>
  );
}

/** Speaker volume popover shared by the card mini-player and the audio player section. */
export function DeviceVolumePopover({
  controller,
  state,
  online,
  scope,
  disabled = false,
  localFeedback = true,
  size = 'sm',
  iconSize = 16,
}: {
  controller: MediaController;
  state: DeviceState;
  online: boolean;
  scope: string;
  disabled?: boolean;
  localFeedback?: boolean;
  size?: 'sm' | 'md';
  iconSize?: number;
}) {
  const { t } = useTranslation();
  return (
    <Popover
      position="bottom-end"
      offset={6}
      shadow="md"
      withinPortal
      hideDetached={false}
      width={240}
    >
      <Popover.Target>
        <ActionIcon
          size={size}
          variant="subtle"
          color="gray"
          disabled={disabled}
          aria-label={t('media.deviceVolume')}
          title={t('media.deviceVolume')}
        >
          {state.muted ? <VolumeMuteIcon size={iconSize} /> : <VolumeIcon size={iconSize} />}
        </ActionIcon>
      </Popover.Target>
      <Popover.Dropdown className="card-popover">
        <DeviceVolumeControls
          controller={controller}
          state={state}
          online={online}
          scope={scope}
          localFeedback={localFeedback}
        />
      </Popover.Dropdown>
    </Popover>
  );
}
