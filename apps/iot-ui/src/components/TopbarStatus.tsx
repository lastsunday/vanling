import { useEffect, useState } from 'react';
import {
  ActionIcon,
  Badge,
  Button,
  Group,
  Popover,
  ScrollArea,
  Stack,
  Tabs,
  Text,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { isSameOrigin } from '../endpoint';
import { sessionFor } from '../hub';
import { displayDeviceTitle } from '../identity';
import {
  activeMediaTasks,
  mediaControllerFor,
  type MediaSnapshot,
} from '../mediaController';
import { preferredServerStopMode } from '../serverInfo';
import type { DeviceState } from '../schemas';
import type { SessionStatus } from '../session';
import { DeviceTaskStatus } from './DeviceTaskStatus';
import { ServerStopDialog } from './ServerStopDialog';
import { CloseIcon, TasksIcon } from './Icons';

type FleetTab = 'online' | 'tasks';

interface FleetTaskGroup {
  entry: DeviceEntry;
  title: string;
  status: SessionStatus;
  online: boolean;
  media: MediaSnapshot;
  state: DeviceState | null;
}

interface OnlineDevice {
  entry: DeviceEntry;
  title: string;
  tasks: number;
}

function useFleetSummary(entries: readonly DeviceEntry[]) {
  const [, setTick] = useState(0);
  const ids = entries.map((entry) => entry.id).join('\n');
  useEffect(() => {
    const notify = () => setTick((tick) => tick + 1);
    const unsubs: Array<() => void> = [];
    for (const entry of entries) {
      const session = sessionFor(entry);
      unsubs.push(session.subscribe(notify));
      unsubs.push(mediaControllerFor(session).subscribe(notify));
    }
    notify();
    return () => {
      for (const off of unsubs) {
        off();
      }
    };
    // Session and controller per device id stay alive across list reorders.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ids]);

  let online = 0;
  let attention = 0;
  let paused = 0;
  let tasks = 0;
  const onlineDevices: OnlineDevice[] = [];
  const groups: FleetTaskGroup[] = [];
  for (const entry of entries) {
    const session = sessionFor(entry);
    const snapshot = session.getSnapshot();
    const media = mediaControllerFor(session).getSnapshot();
    const active = activeMediaTasks(media, snapshot.state);
    const title = displayDeviceTitle(
      entry.id,
      entry.label,
      snapshot.device?.name,
    );
    if (snapshot.status === 'open') {
      online += 1;
      onlineDevices.push({ entry, title, tasks: active.length });
    }
    if (snapshot.status === 'lost' || snapshot.status === 'refused') {
      attention += 1;
    }
    if (snapshot.status === 'disconnected') {
      paused += 1;
    }
    tasks += active.length;
    if (active.length > 0) {
      groups.push({
        entry,
        title,
        status: snapshot.status,
        online: snapshot.status === 'open',
        media,
        state: snapshot.state,
      });
    }
  }
  return {
    total: entries.length,
    online,
    attention,
    paused,
    tasks,
    onlineDevices,
    groups,
  };
}

function OnlineDevices({
  devices,
  onOpenDevice,
}: {
  devices: readonly OnlineDevice[];
  onOpenDevice: (entry: DeviceEntry) => void;
}) {
  const { t } = useTranslation();
  if (devices.length === 0) {
    return (
      <Text size="xs" c="dimmed" className="fleet-task-empty">
        {t('device.noOnlineDevices')}
      </Text>
    );
  }
  return (
    <ScrollArea.Autosize mah={300} type="auto" offsetScrollbars>
      <Stack gap={4}>
        {devices.map((device) => (
          <button
            key={device.entry.id}
            type="button"
            className="fleet-online-device"
            onClick={() => onOpenDevice(device.entry)}
            title={device.title}
          >
            <span className="status-dot status-open" aria-hidden />
            <span className="fleet-online-name">{device.title}</span>
            {device.tasks > 0 ? (
              <span
                className="fleet-online-tasks mono"
                title={t('device.activeTasks', { count: device.tasks })}
              >
                <TasksIcon size={11} />
                {device.tasks}
              </span>
            ) : null}
          </button>
        ))}
      </Stack>
    </ScrollArea.Autosize>
  );
}

function FleetTasks({
  groups,
  onOpenDevice,
  onRequestServerStop,
}: {
  groups: readonly FleetTaskGroup[];
  onOpenDevice: (entry: DeviceEntry) => void;
  onRequestServerStop: (entry: DeviceEntry, state: DeviceState) => void;
}) {
  const { t } = useTranslation();
  if (groups.length === 0) {
    return (
      <Text size="xs" c="dimmed" className="fleet-task-empty">
        {t('tasks.empty')}
      </Text>
    );
  }
  return (
    <ScrollArea.Autosize mah={300} type="auto" offsetScrollbars>
      <Stack gap="sm">
        {groups.map((group) => {
          const controller = mediaControllerFor(sessionFor(group.entry));
          return (
            <div
              key={group.entry.id}
              className="fleet-task-group"
              data-device={group.entry.id}
            >
              <Group justify="space-between" gap="xs" wrap="nowrap">
                <button
                  type="button"
                  className="fleet-task-device"
                  onClick={() => onOpenDevice(group.entry)}
                  title={group.title}
                >
                  {group.title}
                </button>
                {group.online ? null : (
                  <Badge size="xs" variant="light" color="gray">
                    {t(`connection.${group.status}`)}
                  </Badge>
                )}
              </Group>
              <DeviceTaskStatus
                media={group.media}
                state={group.state}
                showEmpty={false}
                onStopTask={(task) => {
                  if (task === 'server' && group.state?.server?.serving) {
                    onRequestServerStop(group.entry, group.state);
                  } else {
                    controller.stopTask(task);
                  }
                }}
                onStopFile={() => controller.stopTask('file')}
              />
            </div>
          );
        })}
      </Stack>
    </ScrollArea.Autosize>
  );
}

/** Fleet status trigger with one popover for online devices and active tasks. */
export function TopbarStatus({
  entries,
  onOpenList,
  onOpenDevice,
}: {
  entries: readonly DeviceEntry[];
  onOpenList: () => void;
  onOpenDevice: (entry: DeviceEntry) => void;
}) {
  const { t } = useTranslation();
  const {
    total,
    online,
    attention,
    paused,
    tasks,
    onlineDevices,
    groups,
  } = useFleetSummary(entries);
  const [open, setOpen] = useState(false);
  const [tab, setTab] = useState<FleetTab | null>(null);
  const [serverStop, setServerStop] = useState<{
    entry: DeviceEntry;
    state: DeviceState;
  } | null>(null);
  const currentTab: FleetTab = tab ?? (tasks > 0 ? 'tasks' : 'online');
  if (total === 0) {
    return null;
  }
  const tone =
    attention > 0 || (online === 0 && paused < total)
      ? 'status-lost'
      : online > 0
        ? 'status-open'
        : 'status-disconnected';
  const openDevice = (entry: DeviceEntry) => {
    setOpen(false);
    onOpenDevice(entry);
  };
  const stopMode = serverStop ? preferredServerStopMode(serverStop.state) : 'pause';
  const confirmServerStop = () => {
    const pending = serverStop;
    setServerStop(null);
    if (pending) {
      mediaControllerFor(sessionFor(pending.entry)).stopTask('server', stopMode);
    }
  };
  return (
    <>
    <Popover
      opened={open}
      onChange={setOpen}
      position="bottom-end"
      offset={6}
      shadow="md"
      withinPortal
      width={340}
    >
      <Popover.Target>
        <button
          type="button"
          className="topbar-status topbar-fleet-trigger"
          aria-label={`${t('device.statusTitle')}: ${t('device.onlineRatio', {
            online,
            total,
          })}, ${t('device.activeTasks', { count: tasks })}`}
          title={t('device.statusTitle')}
          aria-expanded={open}
          onClick={() => setOpen((current) => !current)}
        >
          <span className={`status-dot ${tone}`} aria-hidden />
          <span className="topbar-status-text mono">
            {t('device.onlineRatio', { online, total })}
          </span>
          {attention > 0 ? (
            <span className="topbar-status-attention mono">
              {t('device.attentionCount', { count: attention })}
            </span>
          ) : null}
          <span
            className={`topbar-task-count mono${tasks === 0 ? ' is-empty' : ''}`}
            aria-hidden
          >
            <TasksIcon size={12} />
            {tasks}
          </span>
        </button>
      </Popover.Target>
      <Popover.Dropdown className="card-popover fleet-status-popover">
        <Group justify="space-between" gap="xs" mb="xs">
          <Text className="summary-title">{t('device.statusTitle')}</Text>
          <ActionIcon
            size="xs"
            variant="subtle"
            color="gray"
            aria-label={t('common.close')}
            title={t('common.close')}
            onClick={() => setOpen(false)}
          >
            <CloseIcon size={14} />
          </ActionIcon>
        </Group>
        <Tabs
          value={currentTab}
          onChange={(value) => setTab(value === 'tasks' ? 'tasks' : 'online')}
          className="fleet-status-tabs"
        >
          <Tabs.List className="fleet-status-tab-list">
            <Tabs.Tab value="online" className="fleet-status-tab">
              {t('device.onlineDevices')}
              <span className="fleet-tab-count mono">{online}</span>
            </Tabs.Tab>
            <Tabs.Tab value="tasks" className="fleet-status-tab">
              {t('device.tasks')}
              <span className="fleet-tab-count mono">{tasks}</span>
            </Tabs.Tab>
          </Tabs.List>
          <Tabs.Panel value="online">
            <OnlineDevices devices={onlineDevices} onOpenDevice={openDevice} />
          </Tabs.Panel>
          <Tabs.Panel value="tasks">
            <FleetTasks
              groups={groups}
              onOpenDevice={openDevice}
              onRequestServerStop={(entry, nextState) => {
                setServerStop({ entry, state: nextState });
              }}
            />
          </Tabs.Panel>
        </Tabs>
        <div className="fleet-status-footer">
          <Button
            size="compact-xs"
            variant="subtle"
            color="gray"
            fullWidth
            onClick={() => {
              setOpen(false);
              onOpenList();
            }}
          >
            {t('device.openList')}
          </Button>
        </div>
      </Popover.Dropdown>
    </Popover>
    {serverStop ? (
      <ServerStopDialog
        opened
        mode={stopMode}
        selfHosted={serverStop.entry.addresses.some((address) => isSameOrigin(address))}
        onCancel={() => setServerStop(null)}
        onConfirm={confirmServerStop}
      />
    ) : null}
    </>
  );
}
