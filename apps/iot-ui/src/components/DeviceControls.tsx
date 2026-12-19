import { Button, Group, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { lampAction, lightActions } from '../deviceActions';
import type { DeviceSession } from '../session';
import { useMediaController, useMediaSnapshot, type MediaTask } from '../mediaController';
import { BACKED, LIGHTING_CONTROL, ROLE_LAMP, ROLE_SCREEN, type Action, type DeviceState } from '../schemas';
import { RemoteSlider } from './RemoteSlider';
import { flashFeedback } from '../feedback';
import type { ToastTone } from '../toastTypes';
import { DeviceTaskStatus } from './DeviceTaskStatus';

const FEEDBACK_TONE: Record<string, ToastTone> = {
  sent: 'ok',
  stopped: 'ok',
  unsupported: 'warn',
  none: 'warn',
  skipped: 'warn',
  offline: 'error',
  failed: 'error',
};

export function reportFeedback(feedback: string, scope: string): void {
  const tone = FEEDBACK_TONE[feedback] ?? 'info';
  flashFeedback(scope, `matrix.feedback.${feedback}`, tone);
}

/** Live controls shared by the expanded workspace and the matrix detail pane. */
export function DeviceControls({
  session,
  state,
  online,
  detailed = false,
  showQuickActions = true,
  showTasks = true,
}: {
  session: DeviceSession;
  state: DeviceState;
  online: boolean;
  detailed?: boolean;
  showQuickActions?: boolean;
  showTasks?: boolean;
}) {
  const { t } = useTranslation();
  const address = session.getEntry().address;
  const controller = useMediaController(session);
  const media = useMediaSnapshot(controller);
  const playback = (state.backed & BACKED.playback) !== 0;
  const hasScreen = state.roles.includes(ROLE_SCREEN);
  const hasLights = hasScreen || state.roles.includes(ROLE_LAMP);
  const lampSlots = state.roles
    .map((role, instance) => (role === ROLE_LAMP ? instance : -1))
    .filter((instance) => instance >= 0);

  const send = (actions: Action[]) => {
    if (!online) {
      reportFeedback('offline', address);
      return;
    }
    if (actions.length === 0) {
      reportFeedback('unsupported', address);
      return;
    }
    let ok = true;
    for (const action of actions) {
      ok = session.sendAction(action) && ok;
    }
    reportFeedback(ok ? 'sent' : 'failed', address);
  };

  const stopTask = (task: MediaTask) => {
    controller.stopTask(task);
    reportFeedback('stopped', address);
  };

  const showControlBlock =
    (showQuickActions && (playback || hasLights)) || hasScreen || lampSlots.length > 0;

  if (!showControlBlock && !showTasks) {
    return null;
  }

  return (
    <div className="device-controls" data-detailed={detailed ? 'true' : 'false'}>
      {showControlBlock ? (
        <section className="control-block">
          <Group justify="space-between" gap="xs" wrap="nowrap">
            <Text className="summary-title">{t('device.controls')}</Text>
          </Group>
          {showQuickActions ? (
            <Group gap="xs" wrap="wrap">
              {playback ? (
                <Button
                  size="xs"
                  variant="light"
                  disabled={!online}
                  onClick={() => send([{ op: 'playback', action: 'next' }])}
                >
                  {t('media.chime')}
                </Button>
              ) : null}
              {playback ? (
                <Button
                  size="xs"
                  variant="light"
                  disabled={!online}
                  onClick={() =>
                    send([{ op: 'playback', action: 'mute', muted: !state.muted }])
                  }
                >
                  {state.muted ? t('media.unmute') : t('media.mute')}
                </Button>
              ) : null}
              {hasLights ? (
                <>
                  <Button
                    size="xs"
                    variant="light"
                    disabled={!online}
                    onClick={() => send(lightActions(state, true))}
                  >
                    {t('matrix.lightsOn')}
                  </Button>
                  <Button
                    size="xs"
                    variant="light"
                    disabled={!online}
                    onClick={() => send(lightActions(state, false))}
                  >
                    {t('matrix.lightsOff')}
                  </Button>
                </>
              ) : null}
            </Group>
          ) : null}
          {showQuickActions && !playback && !hasLights ? (
            <Text size="xs" c="dimmed">
              {t('common.none')}
            </Text>
          ) : null}
          {hasScreen ? (
            <RemoteSlider
              label={`${t('display.level')} · ${t('display.backlight')}`}
              value={state.backlight}
              unit="%"
              disabled={!online}
              onCommit={(pct) => send([{ op: 'lighting', control: LIGHTING_CONTROL.backlight, pct }])}
            />
          ) : null}
          {lampSlots.map((instance) => {
            const light = state.lights[instance];
            return light ? (
              <RemoteSlider
                key={instance}
                label={`${t('rgb.lamp')} ${instance + 1} · ${t('rgb.brightness')}`}
                value={light.brightness}
                min={0}
                max={255}
                disabled={!online}
                onCommit={(brightness) => send([lampAction(instance, light, { brightness })])}
              />
            ) : null;
          })}
        </section>
      ) : null}

      {showTasks ? (
        <section className="control-block">
          <Text className="summary-title">{t('device.tasks')}</Text>
          <DeviceTaskStatus
            media={media}
            state={state}
            history={session.history}
            detailed
            onStopTask={stopTask}
            onStopFile={() => {
              controller.stopFile();
              reportFeedback('stopped', address);
            }}
          />
        </section>
      ) : null}
    </div>
  );
}
