import { useState } from 'react';
import { ActionIcon, Badge, Button, Group, Popover, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ServerStopMode } from '../serverInfo';
import { activeMediaTasks, type MediaSnapshot, type MediaTask } from '../mediaController';
import type { DeviceState } from '../schemas';
import { DeviceTaskStatus } from './DeviceTaskStatus';
import { useServerStopConfirm } from './ServerStopDialog';
import { TasksIcon } from './Icons';

/** Header task count and popover with compact task rows and stop controls. */
export function DeviceTaskIndicator({
  media,
  state,
  online,
  onStopTask,
  onStopFile,
  onStopAll,
  selfHosted,
}: {
  media: MediaSnapshot;
  state: DeviceState;
  online: boolean;
  onStopTask: (task: MediaTask, mode?: ServerStopMode) => void;
  onStopFile: () => void;
  onStopAll: (mode?: ServerStopMode) => void;
  selfHosted?: boolean;
}) {
  const { t } = useTranslation();
  const tasks = activeMediaTasks(media, state);
  const count = tasks.length;
  const empty = count === 0;
  const [pending, setPending] = useState<'server' | 'all' | null>(null);
  const confirm = useServerStopConfirm({
    state,
    selfHosted,
    onConfirm: (mode) => {
      const action = pending;
      setPending(null);
      if (action === 'all') {
        onStopAll(mode);
      } else {
        onStopTask('server', mode);
      }
    },
  });
  const requestStop = (kind: 'server' | 'all') => {
    setPending(kind);
    confirm.request(undefined, kind === 'all' ? { alsoStopsTasks: true } : undefined);
  };
  return (
    <>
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
          onStopTask={(task) => {
            if (task === 'server' && state.server?.serving) {
              requestStop('server');
            } else {
              onStopTask(task);
            }
          }}
          onStopFile={onStopFile}
        />
        <Button
          mt="sm"
          size="compact-xs"
          variant="light"
          color="yellow"
          disabled={!online || empty}
          onClick={() => {
            if (state.server?.serving) {
              requestStop('all');
            } else {
              onStopAll();
            }
          }}
        >
          {t('device.stopTasks')}
        </Button>
      </Popover.Dropdown>
    </Popover>
    {confirm.dialog}
    </>
  );
}
