import { Badge, Button, Group, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { formatClock } from '../deviceMetrics';
import { activeMediaTasks, type MediaSnapshot, type MediaTask } from '../mediaController';
import type { DeviceState } from '../schemas';

/** Compact live task rows with file progress and stop controls. */
export function DeviceTaskStatus({
  media,
  state,
  showEmpty = true,
  onStopTask,
  onStopFile,
}: {
  media: MediaSnapshot;
  state: DeviceState | null;
  showEmpty?: boolean;
  onStopTask?: (task: MediaTask) => void;
  onStopFile?: () => void;
}) {
  const { t } = useTranslation();
  const active = activeMediaTasks(media, state);
  const hasFile = active.includes('file');
  const tasks = active.filter((task) => task !== 'file');
  const fileStatus = media.filePreparing
    ? t('media.filePreparing')
    : t('tasks.filePlaying');

  if (!hasFile && tasks.length === 0) {
    return showEmpty ? (
      <Text size="xs" c="dimmed" className="task-empty">
        {t('tasks.empty')}
      </Text>
    ) : null;
  }

  return (
    <div className="task-list">
      {hasFile ? (
        <div className="task-item task-file" data-task="file">
          <Group justify="space-between" gap="xs" wrap="nowrap" className="task-row">
            <Group gap={6} wrap="nowrap" className="task-heading">
              <Text size="xs" fw={600} truncate>
                {media.fileName}
              </Text>
              <Badge size="xs" variant="light" color={media.filePlaying ? 'teal' : 'gray'}>
                {fileStatus}
              </Badge>
            </Group>
            {onStopFile ? (
              <Button
                size="compact-xs"
                variant="light"
                color="red"
                onClick={onStopFile}
                disabled={
                  !media.filePreparing &&
                  !media.filePlaying &&
                  media.filePosition === 0
                }
              >
                {t('tasks.stop')}
              </Button>
            ) : null}
          </Group>
          <div
            className="task-progress"
            role="progressbar"
            aria-label={t('tasks.fileProgress', { name: media.fileName ?? '' })}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(media.filePosition)}
          >
            <div
              className="task-progress-fill"
              style={{ width: `${Math.max(0, Math.min(100, media.filePosition))}%` }}
            />
          </div>
          <Group justify="space-between" gap="xs" className="task-meta">
            <Text size="xs" c="dimmed" className="mono">
              {formatClock(media.fileElapsed)}
            </Text>
            <Text size="xs" c="dimmed" className="mono">
              {Math.round(media.filePosition)}% · {formatClock(media.fileTotal)}
            </Text>
          </Group>
        </div>
      ) : null}

      {tasks.map((task) => (
        <div key={task} className="task-item" data-task={task}>
          <Group justify="space-between" gap="xs" wrap="nowrap" className="task-row">
            <Text size="xs" fw={600} truncate>
              {t(`tasks.names.${task}`)}
            </Text>
            <Group gap={6} wrap="nowrap">
              {task === 'playback' && state?.muted ? (
                <Badge size="xs" variant="light" color="yellow">
                  {t('media.mutedBadge')}
                </Badge>
              ) : null}
              {task === 'deviceVideo' ? (
                <Text size="xs" c="dimmed" className="mono">
                  {media.fps} fps
                </Text>
              ) : null}
              {onStopTask ? (
                <Button
                  size="compact-xs"
                  variant="light"
                  color="red"
                  onClick={() => onStopTask(task)}
                >
                  {t('tasks.stop')}
                </Button>
              ) : null}
            </Group>
          </Group>
        </div>
      ))}
    </div>
  );
}
