import { Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import {
  activeMediaTasks,
  useMediaControllers,
  useMediaSnapshot,
  type MediaController,
} from '../mediaController';
import { useDeviceSnapshot } from '../session';

function hostOf(address: string): string {
  try {
    return new URL(address).host;
  } catch {
    return address;
  }
}

function TaskRow({ controller }: { controller: MediaController }) {
  const { t } = useTranslation();
  const media = useMediaSnapshot(controller);
  const device = useDeviceSnapshot(controller.getSession());
  const tasks = activeMediaTasks(media, device.state);
  if (tasks.length === 0) {
    return null;
  }
  const entry = controller.getSession().getEntry();
  const title = entry.label || device.device?.name || hostOf(controller.address);
  return (
    <div className="task-row" data-address={controller.address}>
      <Text size="xs" fw={600} className="task-device" title={controller.address}>
        {title}
      </Text>
      <div className="task-chips">
        {tasks.map((task) => (
          <span key={task} className="task-chip">
            <span>{t(`tasks.names.${task}`)}</span>
            <button
              type="button"
              className="task-chip-stop"
              onClick={() => controller.stopTask(task)}
              aria-label={`${t('tasks.stop')} ${t(`tasks.names.${task}`)}`}
            >
              {t('tasks.stop')}
            </button>
          </span>
        ))}
      </div>
    </div>
  );
}

/** Cross-device strip of resident media tasks; each task stops without leaving the page. */
export function TaskBar() {
  const { t } = useTranslation();
  const controllers = useMediaControllers();
  if (controllers.length === 0) {
    return null;
  }
  return (
    <section className="task-bar" aria-label={t('tasks.title')}>
      {controllers.map((controller) => (
        <TaskRow key={controller.address} controller={controller} />
      ))}
    </section>
  );
}
