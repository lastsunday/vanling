import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { sessionFor } from '../hub';
import { activeMediaTasks, mediaControllerFor } from '../mediaController';
import { TasksIcon } from './Icons';

function useFleetSummary(entries: readonly DeviceEntry[]) {
  const [, setTick] = useState(0);
  const ids = entries.map((entry) => entry.address).join('\n');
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
    // Session and controller per address stay alive across list reorders.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ids]);

  let online = 0;
  let attention = 0;
  let paused = 0;
  let tasks = 0;
  for (const entry of entries) {
    const session = sessionFor(entry);
    const snapshot = session.getSnapshot();
    if (snapshot.status === 'open') {
      online += 1;
    }
    if (snapshot.status === 'lost' || snapshot.status === 'refused') {
      attention += 1;
    }
    if (snapshot.status === 'disconnected') {
      paused += 1;
    }
    tasks += activeMediaTasks(
      mediaControllerFor(session).getSnapshot(),
      snapshot.state,
    ).length;
  }
  return { total: entries.length, online, attention, paused, tasks };
}

/** Fleet online/attention summary that opens the device matrix. */
export function TopbarStatus({
  entries,
  onOpen,
}: {
  entries: readonly DeviceEntry[];
  onOpen: () => void;
}) {
  const { t } = useTranslation();
  const { total, online, attention, paused, tasks } = useFleetSummary(entries);
  if (total === 0) {
    return null;
  }
  const tone =
    attention > 0 || (online === 0 && paused < total)
      ? 'status-lost'
      : online > 0
        ? 'status-open'
        : 'status-disconnected';
  return (
    <button
      type="button"
      className="topbar-status"
      onClick={onOpen}
      title={t('device.openMatrix')}
      aria-label={`${t('device.openMatrix')}: ${t('device.onlineRatio', { online, total })}`}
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
        aria-label={t('device.activeTasks', { count: tasks })}
        title={t('device.activeTasks', { count: tasks })}
      >
        <TasksIcon size={12} />
        {tasks}
      </span>
    </button>
  );
}
