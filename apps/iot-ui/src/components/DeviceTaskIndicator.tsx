import { ActionIcon, Badge, Button, Group, Popover, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { activeMediaTasks, type MediaSnapshot, type MediaTask } from '../mediaController';
import type { DeviceState } from '../schemas';
import { DeviceTaskStatus } from './DeviceTaskStatus';
import { TasksIcon } from './Icons';

/** Header task count and popover with compact task rows and stop controls. */
export function DeviceTaskIndicator({
  media,
  state,
  online,
  onStopTask,
  onStopFile,
  onStopAll,
}: {
  media: MediaSnapshot;
  state: DeviceState;
  online: boolean;
  onStopTask: (task: MediaTask) => void;
  onStopFile: () => void;
  onStopAll: () => void;
}) {
  const { t } = useTranslation();
  const tasks = activeMediaTasks(media, state);
  const count = tasks.length;
  const empty = count === 0;
  return (
    <Popover position="bottom-end" offset={6} shadow="md" withinPortal hideDetached={false} width={300}>
      <Popover.Target>
        <ActionIcon
          size="sm"
          variant="subtle"
          color={empty ? 'gray' : 'yellow'}
          className="card-task-trigger"
          aria-label={empty ? t('device.tasks') : t('device.activeTasks', { count })}
          title={t('device.tasks')}
        >
          <TasksIcon size={16} />
          {empty ? null : (
            <span className="card-task-count" aria-hidden>
              {count}
            </span>
          )}
        </ActionIcon>
      </Popover.Target>
      <Popover.Dropdown className="card-popover">
        <Group justify="space-between" gap="xs" mb="xs">
          <Text className="summary-title">{t('device.tasks')}</Text>
          <Badge size="xs" variant="light" color={empty ? 'gray' : 'yellow'}>
            {count}
          </Badge>
        </Group>
        <DeviceTaskStatus
          media={media}
          state={state}
          showEmpty
          onStopTask={onStopTask}
          onStopFile={onStopFile}
        />
        <Button
          mt="sm"
          size="compact-xs"
          variant="light"
          color="yellow"
          disabled={!online || empty}
          onClick={onStopAll}
        >
          {t('matrix.stopTasks')}
        </Button>
      </Popover.Dropdown>
    </Popover>
  );
}
