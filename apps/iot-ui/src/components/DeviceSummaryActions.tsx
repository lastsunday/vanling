import { ActionIcon, Button, Group, Popover, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { lampAction } from '../deviceActions';
import {
  BACKED,
  LIGHTING_CONTROL,
  ROLE_LAMP,
  type Action,
  type DeviceState,
} from '../schemas';
import { SlidersIcon, VolumeIcon, VolumeMuteIcon } from './Icons';
import { RemoteSlider } from './RemoteSlider';

/** Capability-gated quick controls tucked behind a header popover. */
export function DeviceSummaryActions({
  state,
  online,
  canAudio,
  canCamera,
  canBacklight,
  canBrightness,
  canRecord = false,
  recording = false,
  onSend,
  onOpen,
  onCamera,
  onRecord,
  onVolume,
}: {
  state: DeviceState;
  online: boolean;
  canAudio: boolean;
  canCamera: boolean;
  canBacklight: boolean;
  canBrightness: boolean;
  canRecord?: boolean;
  recording?: boolean;
  onSend: (actions: Action[]) => void;
  onOpen: (selection: 'audio' | 'camera' | 'display') => void;
  onCamera: () => void;
  onRecord?: () => void;
  onVolume: (volume: number) => void;
}) {
  const { t } = useTranslation();
  const playback = (state.backed & BACKED.playback) !== 0;
  const lampSlots = state.roles
    .map((role, instance) => (role === ROLE_LAMP ? instance : -1))
    .filter((instance) => instance >= 0 && state.lights[instance]);
  const hasLampSlider = canBrightness && lampSlots.length > 0;
  const visible =
    playback ||
    canAudio ||
    canCamera ||
    canBacklight ||
    hasLampSlider ||
    canRecord;
  if (!visible) {
    return null;
  }
  const hasSlider = canBacklight || hasLampSlider || playback;
  return (
    <Popover position="bottom-end" offset={6} shadow="md" withinPortal hideDetached={false} width={280}>
      <Popover.Target>
        <ActionIcon
          size="sm"
          variant="subtle"
          color="gray"
          aria-label={t('device.controls')}
          title={t('device.controls')}
        >
          <SlidersIcon size={16} />
        </ActionIcon>
      </Popover.Target>
      <Popover.Dropdown className="card-popover quick-controls-popover">
        <Stack gap="xs">
          <Text className="summary-title">{t('device.controls')}</Text>
          {playback || canAudio || canCamera || canRecord ? (
            <div className="card-quick-actions">
              {playback ? (
                <Button
                  size="compact-xs"
                  variant="light"
                  disabled={!online}
                  onClick={() => onSend([{ op: 'playback', action: 'next' }])}
                >
                  {t('media.chime')}
                </Button>
              ) : null}
              {canAudio ? (
                <Button size="compact-xs" variant="light" onClick={() => onOpen('audio')}>
                  {t('device.openAudio')}
                </Button>
              ) : null}
              {canCamera ? (
                <Button size="compact-xs" variant="light" onClick={onCamera}>
                  {t('device.openCamera')}
                </Button>
              ) : null}
              {canRecord ? (
                <Button
                  size="compact-xs"
                  variant={recording ? 'filled' : 'light'}
                  color={recording ? 'red' : 'gray'}
                  disabled={!online}
                  onClick={() => onRecord?.()}
                >
                  {recording ? t('media.recordStop') : t('media.recordStart')}
                </Button>
              ) : null}
            </div>
          ) : null}
          {hasSlider ? (
            <div className="card-quick-sliders">
              {canBacklight ? (
                <RemoteSlider
                  label={t('display.backlight')}
                  value={state.backlight}
                  unit="%"
                  disabled={!online}
                  onCommit={(pct) =>
                    onSend([{ op: 'lighting', control: LIGHTING_CONTROL.backlight, pct }])
                  }
                />
              ) : null}
              {canBrightness
                ? lampSlots.map((instance) => {
                    const light = state.lights[instance];
                    if (!light) {
                      return null;
                    }
                    return (
                      <RemoteSlider
                        key={instance}
                        label={`${t('rgb.lamp')} ${instance + 1} · ${t('rgb.brightness')}`}
                        value={light.brightness}
                        min={0}
                        max={255}
                        disabled={!online}
                        onCommit={(brightness) => onSend([lampAction(instance, light, { brightness })])}
                      />
                    );
                  })
                : null}
              {playback ? (
                <div className="card-quick-speaker">
                  <Group justify="space-between" gap="xs" wrap="nowrap">
                    <Text size="xs" c="dimmed">
                      {t('media.speaker')}
                    </Text>
                    <ActionIcon
                      size="xs"
                      variant={state.muted ? 'filled' : 'subtle'}
                      color={state.muted ? 'yellow' : 'gray'}
                      disabled={!online}
                      aria-label={state.muted ? t('media.unmute') : t('media.mute')}
                      title={state.muted ? t('media.unmute') : t('media.mute')}
                      onClick={() =>
                        onSend([{ op: 'playback', action: 'mute', muted: !state.muted }])
                      }
                    >
                      {state.muted ? <VolumeMuteIcon size={13} /> : <VolumeIcon size={13} />}
                    </ActionIcon>
                  </Group>
                  <RemoteSlider
                    label={t('media.deviceVolume')}
                    value={state.volume}
                    unit="%"
                    disabled={!online}
                    onCommit={onVolume}
                  />
                </div>
              ) : null}
            </div>
          ) : null}
        </Stack>
      </Popover.Dropdown>
    </Popover>
  );
}
