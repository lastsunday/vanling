import { Button, Text } from '@mantine/core';
import { useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import { isSameOrigin } from '../endpoint';
import type { DeviceSession } from '../session';
import { useMediaController, useMediaSnapshot, type MediaTask } from '../mediaController';
import type { DeviceState } from '../schemas';
import {
  flashFeedback,
  flashStopFeedback,
  getStopFeedback,
  subscribeStopFeedback,
} from '../feedback';
import type { ToastTone } from '../toastTypes';
import { DeviceTaskStatus } from './DeviceTaskStatus';
import { useServerStopConfirm } from './ServerStopDialog';

const FEEDBACK_TONE: Record<string, ToastTone> = {
  sent: 'ok',
  stopped: 'ok',
  unsupported: 'warn',
  none: 'warn',
  skipped: 'warn',
  offline: 'error',
  failed: 'error',
};

function feedbackTone(feedback: string): ToastTone {
  return FEEDBACK_TONE[feedback] ?? 'info';
}

export function reportFeedback(feedback: string, scope: string): void {
  const tone = feedbackTone(feedback);
  flashFeedback(scope, `deviceFeedback.${feedback}`, tone);
}

/** Reports a stop-tasks result through the button border color rather than a checkmark. */
export function reportStopFeedback(feedback: string, scope: string): void {
  flashStopFeedback(scope, `deviceFeedback.${feedback}`, feedbackTone(feedback));
}

const TONE_RANK: Record<string, number> = {
  info: 0,
  ok: 1,
  warn: 2,
  error: 3,
};

/** Flashes each target's stop button and one aggregate tone for the batch control. */
export function reportStopResults(
  feedback: Record<string, string>,
  aggregateScope: string,
): void {
  let worst: { tone: ToastTone; message: string } | null = null;
  for (const [id, result] of Object.entries(feedback)) {
    const tone = feedbackTone(result);
    const message = `deviceFeedback.${result}`;
    flashStopFeedback(id, message, tone);
    const current = worst as { tone: ToastTone; message: string } | null;
    if (!current || (TONE_RANK[tone] ?? 0) > (TONE_RANK[current.tone] ?? 0)) {
      worst = { tone, message };
    }
  }
  if (worst) {
    flashStopFeedback(aggregateScope, worst.message, worst.tone);
  }
}

export function StopTasksButton({
  scope,
  disabled,
  onClick,
  ariaLabel,
}: {
  scope: string;
  disabled?: boolean;
  onClick: () => void;
  ariaLabel?: string;
}) {
  const { t } = useTranslation();
  const feedback = useSyncExternalStore(
    subscribeStopFeedback,
    () => getStopFeedback(scope),
    () => null,
  );
  return (
    <>
      <Button
        size="compact-xs"
        variant="light"
        color="yellow"
        className="stop-tasks-button"
        data-tone={feedback?.tone}
        disabled={disabled}
        aria-label={ariaLabel}
        onClick={onClick}
      >
        {t('device.stopTasks')}
      </Button>
      {feedback ? (
        <span className="sr-only" role="status" aria-live="polite">
          {t(feedback.message)}
        </span>
      ) : null}
    </>
  );
}

/** Active media tasks shown on the device overview. */
export function DeviceControls({
  session,
  state,
}: {
  session: DeviceSession;
  state: DeviceState;
}) {
  const { t } = useTranslation();
  const deviceId = session.getEntry().id;
  const controller = useMediaController(session);
  const media = useMediaSnapshot(controller);

  const serverConfirm = useServerStopConfirm({
    state,
    selfHosted: session.getEntry().addresses.some((address) => isSameOrigin(address)),
    onConfirm: (mode) => {
      controller.stopTask('server', mode);
      reportFeedback('stopped', deviceId);
    },
  });
  const stopTask = (task: MediaTask) => {
    if (task === 'server' && state.server?.serving) {
      serverConfirm.request();
      return;
    }
    controller.stopTask(task);
    reportFeedback('stopped', deviceId);
  };

  return (
    <>
    <div className="device-controls">
      <section className="control-block">
        <Text className="summary-title">{t('device.tasks')}</Text>
        <DeviceTaskStatus
          media={media}
          state={state}
          onStopTask={stopTask}
          onStopFile={() => {
            controller.stopFile();
            reportFeedback('stopped', deviceId);
          }}
        />
      </section>
    </div>
    {serverConfirm.dialog}
    </>
  );
}
