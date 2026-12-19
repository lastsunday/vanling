import { Button, Group, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { lampAction, lightActions } from '../deviceActions';
import {
  BACKED,
  LIGHTING_CONTROL,
  ROLE_LAMP,
  ROLE_SCREEN,
  type Action,
  type DeviceState,
} from '../schemas';
import { RemoteSlider } from './RemoteSlider';

/** Capability-gated quick bar at the bottom of every device summary card. */
export function DeviceSummaryActions({
  state,
  online,
  canAudio,
  canCamera,
  canBacklight,
  canBrightness,
  canRecord = false,
  recording = false,
  hasTasks,
  onSend,
  onOpen,
  onCamera,
  onRecord,
  onStopTasks,
}: {
  state: DeviceState;
  online: boolean;
  canAudio: boolean;
  canCamera: boolean;
  canBacklight: boolean;
  canBrightness: boolean;
  canRecord?: boolean;
  recording?: boolean;
  hasTasks: boolean;
  onSend: (actions: Action[]) => void;
  onOpen: (selection: 'audio' | 'camera' | 'display') => void;
  onCamera: () => void;
  onRecord?: () => void;
  onStopTasks: () => void;
}) {
  const { t } = useTranslation();
  const playback = (state.backed & BACKED.playback) !== 0;
  const hasScreen = state.roles.includes(ROLE_SCREEN);
  const hasLights = hasScreen || state.roles.includes(ROLE_LAMP);
  const lampSlots = state.roles
    .map((role, instance) => (role === ROLE_LAMP ? instance : -1))
    .filter((instance) => instance >= 0 && state.lights[instance]);
  const visible =
    playback ||
    hasLights ||
    canAudio ||
    canCamera ||
    canBacklight ||
    canBrightness ||
    canRecord ||
    hasTasks;
  if (!visible) {
    return null;
  }
  return (
    <section className="summary-quick" aria-label={t('device.controls')}>
      <Group justify="space-between" gap="xs" wrap="wrap">
        <Text className="summary-title">{t('device.controls')}</Text>
      </Group>

      <div className="summary-quick-actions">
        {playback ? (
          <>
            <Button
              size="compact-xs"
              variant="light"
              disabled={!online}
              onClick={() => onSend([{ op: 'playback', action: 'next' }])}
            >
              {t('media.chime')}
            </Button>
            <Button
              size="compact-xs"
              variant="light"
              disabled={!online}
              onClick={() =>
                onSend([{ op: 'playback', action: 'mute', muted: !state.muted }])
              }
            >
              {state.muted ? t('media.unmute') : t('media.mute')}
            </Button>
          </>
        ) : null}
        {hasLights ? (
          <>
            <Button
              size="compact-xs"
              variant="light"
              disabled={!online}
              onClick={() => onSend(lightActions(state, true))}
            >
              {t('matrix.lightsOn')}
            </Button>
            <Button
              size="compact-xs"
              variant="light"
              disabled={!online}
              onClick={() => onSend(lightActions(state, false))}
            >
              {t('matrix.lightsOff')}
            </Button>
          </>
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
        {hasTasks ? (
          <Button
            size="compact-xs"
            variant="light"
            color="yellow"
            disabled={!online}
            onClick={onStopTasks}
          >
            {t('matrix.stopTasks')}
          </Button>
        ) : null}
      </div>

      {canBacklight || (canBrightness && lampSlots.length > 0) ? (
        <div className="summary-quick-sliders">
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
        </div>
      ) : null}
    </section>
  );
}
