import { Badge, Button, Group, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { activeMediaTasks, type MediaSnapshot, type MediaTask } from '../mediaController';
import type { DeviceHistory } from '../ring';
import type { DeviceState } from '../schemas';
import { Sparkline } from './Sparkline';

function formatClock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1_000));
  const hours = Math.floor(total / 3_600);
  const minutes = Math.floor((total % 3_600) / 60);
  const seconds = String(total % 60).padStart(2, '0');
  return hours > 0
    ? `${hours}:${String(minutes).padStart(2, '0')}:${seconds}`
    : `${minutes}:${seconds}`;
}

function FileWaveform({ values }: { values: readonly number[] }) {
  const { t } = useTranslation();
  if (values.length === 0) {
    return null;
  }
  const width = 160;
  const height = 28;
  const gap = 1;
  const bar = Math.max(1, width / values.length - gap);
  return (
    <svg
      className="task-waveform"
      viewBox={`0 0 ${width} ${height}`}
      preserveAspectRatio="none"
      role="img"
      aria-label={t('tasks.waveform')}
    >
      {values.map((value, index) => {
        const barHeight = Math.max(1, Math.min(1, value) * (height - 2));
        return (
          <rect
            key={index}
            x={index * (bar + gap)}
            y={height - barHeight}
            width={bar}
            height={barHeight}
            rx="0.5"
            fill="var(--deck-accent)"
          />
        );
      })}
    </svg>
  );
}

/** Progress, filename, real waveform and stop controls for a device's browser-side tasks. */
export function DeviceTaskStatus({
  media,
  state,
  history,
  detailed = false,
  showEmpty = true,
  onStopTask,
  onStopFile,
}: {
  media: MediaSnapshot;
  state: DeviceState;
  history?: DeviceHistory;
  detailed?: boolean;
  showEmpty?: boolean;
  onStopTask?: (task: MediaTask) => void;
  onStopFile?: () => void;
}) {
  const { t } = useTranslation();
  const tasks = activeMediaTasks(media, state).filter((task) => task !== 'file');
  const hasFile =
    media.fileName !== null &&
    (media.filePlaying || media.filePosition > 0 || media.fileTotal > 0 || media.file !== null);
  const levelValues = history?.ring.toArray().map((sample) => sample.level) ?? [];
  const fileStatus = media.filePlaying
    ? t('tasks.filePlaying')
    : media.fileTotal > 0
      ? t('tasks.filePaused')
      : t('tasks.fileReady');

  if (!hasFile && tasks.length === 0) {
    return showEmpty ? (
      <Text size="xs" c="dimmed" className="task-empty">
        {t('tasks.empty')}
      </Text>
    ) : null;
  }

  return (
    <div className="task-list" data-detailed={detailed ? 'true' : 'false'}>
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
                disabled={!media.filePlaying && media.filePosition === 0}
              >
                {t('tasks.stop')}
              </Button>
            ) : null}
          </Group>
          <FileWaveform values={media.fileEnvelope} />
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

      {tasks.length > 0 ? (
        <div className="task-items">
          {tasks.map((task) => {
            const levelTask = task === 'listen' || task === 'recording';
            return (
              <div key={task} className="task-item" data-task={task}>
                <Group justify="space-between" gap="xs" wrap="nowrap" className="task-row">
                  <Text size="xs" fw={detailed ? 600 : 400} truncate>
                    {t(`tasks.names.${task}`)}
                  </Text>
                  <Group gap={6} wrap="nowrap">
                    {task === 'playback' && state.muted ? (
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
                {levelTask && levelValues.length > 0 ? (
                  <div className="task-level">
                    <Sparkline
                      values={levelValues}
                      height={18}
                      label={t('overview.level')}
                      color="var(--deck-warn)"
                    />
                  </div>
                ) : null}
              </div>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}
