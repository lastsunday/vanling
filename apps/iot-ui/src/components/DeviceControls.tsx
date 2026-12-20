import { Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceSession } from '../session';
import { useMediaController, useMediaSnapshot, type MediaTask } from '../mediaController';
import type { DeviceState } from '../schemas';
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

/** Active media tasks shared by the device overview and the matrix detail pane. */
export function DeviceControls({
  session,
  state,
}: {
  session: DeviceSession;
  state: DeviceState;
}) {
  const { t } = useTranslation();
  const address = session.getEntry().address;
  const controller = useMediaController(session);
  const media = useMediaSnapshot(controller);

  const stopTask = (task: MediaTask) => {
    controller.stopTask(task);
    reportFeedback('stopped', address);
  };

  return (
    <div className="device-controls">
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
    </div>
  );
}
