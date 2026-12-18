import { useState } from 'react';
import { Badge, Button, Checkbox, Group, Modal, Stack, Table, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { lightActions, type ActionFeedback } from '../deviceActions';
import type { DeviceEntry } from '../devices';
import { sessionFor } from '../hub';
import {
  activeMediaTasks,
  mediaControllerFor,
  useMediaController,
  useMediaSnapshot,
} from '../mediaController';
import { BACKED } from '../schemas';
import { useDeviceSnapshot } from '../session';

export type MatrixFeedback = ActionFeedback;

type BatchAction = 'mute' | 'unmute' | 'lightsOn' | 'lightsOff' | 'stop';

function hostOf(address: string): string {
  try {
    return new URL(address).host;
  } catch {
    return address;
  }
}

function applyBatch(
  entries: readonly DeviceEntry[],
  action: BatchAction,
): Record<string, MatrixFeedback> {
  const feedback: Record<string, MatrixFeedback> = {};
  for (const entry of entries) {
    const session = sessionFor(entry);
    const snapshot = session.getSnapshot();
    const state = snapshot.state;
    if (snapshot.status !== 'open' || !state) {
      feedback[entry.address] = 'offline';
      continue;
    }
    if (action === 'mute' || action === 'unmute') {
      if ((state.backed & BACKED.playback) === 0) {
        feedback[entry.address] = 'unsupported';
        continue;
      }
      feedback[entry.address] = session.sendAction({
        op: 'playback',
        action: 'mute',
        muted: action === 'mute',
      })
        ? 'sent'
        : 'failed';
      continue;
    }
    if (action === 'lightsOn' || action === 'lightsOff') {
      const actions = lightActions(state, action === 'lightsOn');
      if (actions.length === 0) {
        feedback[entry.address] = 'unsupported';
        continue;
      }
      let ok = true;
      for (const next of actions) {
        ok = session.sendAction(next) && ok;
      }
      feedback[entry.address] = ok ? 'sent' : 'failed';
      continue;
    }
    const controller = mediaControllerFor(session);
    const tasks = activeMediaTasks(controller.getSnapshot(), state);
    if (tasks.length === 0) {
      feedback[entry.address] = 'none';
      continue;
    }
    for (const task of tasks) {
      controller.stopTask(task);
    }
    feedback[entry.address] = 'stopped';
  }
  return feedback;
}

function feedbackColor(feedback: MatrixFeedback): string {
  if (feedback === 'failed' || feedback === 'offline') {
    return 'red';
  }
  if (feedback === 'unsupported' || feedback === 'none') {
    return 'yellow';
  }
  return 'teal';
}

function MatrixRow({
  entry,
  selected,
  feedback,
  onToggle,
}: {
  entry: DeviceEntry;
  selected: boolean;
  feedback: MatrixFeedback | undefined;
  onToggle: () => void;
}) {
  const { t } = useTranslation();
  const session = sessionFor(entry);
  const snapshot = useDeviceSnapshot(session);
  const controller = useMediaController(session);
  const media = useMediaSnapshot(controller);
  const state = snapshot.state;
  const status = snapshot.status;
  const title = entry.label || snapshot.device?.name || hostOf(entry.address);
  const tasks = activeMediaTasks(media, state);
  const rssi = state?.link.rssi;

  return (
    <Table.Tr
      className="matrix-row"
      data-address={entry.address}
      data-selected={selected ? 'true' : undefined}
    >
      <Table.Td className="matrix-select-cell">
        <Checkbox
          size="xs"
          checked={selected}
          onChange={onToggle}
          aria-label={t('matrix.selectDevice', { name: title })}
        />
      </Table.Td>
      <Table.Td>
        <div className="matrix-device">
          <span className="matrix-name">{title}</span>
          <span className="matrix-address mono">{entry.address}</span>
        </div>
      </Table.Td>
      <Table.Td>
        <span className={`status-pill status-${status}`}>
          <span className="status-dot" />
          {t(`connection.${status}`)}
        </span>
      </Table.Td>
      <Table.Td className="matrix-metric mono">
        {state ? `${Math.round(state.health.heapFree / 1024)} KiB` : '—'}
      </Table.Td>
      <Table.Td className="matrix-metric mono">
        {rssi === null || rssi === undefined ? '—' : `${rssi} dBm`}
      </Table.Td>
      <Table.Td className="matrix-tasks">
        {tasks.length === 0
          ? t('matrix.none')
          : tasks.map((task) => t(`tasks.names.${task}`)).join(' · ')}
      </Table.Td>
      <Table.Td className="matrix-feedback">
        {feedback ? (
          <Badge size="xs" variant="light" color={feedbackColor(feedback)}>
            {t(`matrix.feedback.${feedback}`)}
          </Badge>
        ) : (
          '—'
        )}
      </Table.Td>
    </Table.Tr>
  );
}

/** Cross-device table with row selection, capability-filtered batch actions and per-device feedback. */
export function DeviceMatrix({
  entries,
  onClose,
}: {
  entries: readonly DeviceEntry[];
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const [feedback, setFeedback] = useState<Record<string, MatrixFeedback>>({});
  const allSelected = entries.length > 0 && entries.every((entry) => selected.has(entry.address));
  const someSelected = !allSelected && entries.some((entry) => selected.has(entry.address));
  const chosen = entries.filter((entry) => selected.has(entry.address));

  const toggle = (address: string) => {
    setSelected((current) => {
      const next = new Set(current);
      if (next.has(address)) {
        next.delete(address);
      } else {
        next.add(address);
      }
      return next;
    });
    setFeedback({});
  };

  const toggleAll = () => {
    setSelected(allSelected ? new Set() : new Set(entries.map((entry) => entry.address)));
    setFeedback({});
  };

  const clearSelection = () => {
    setSelected(new Set());
    setFeedback({});
  };

  const run = (action: BatchAction) => {
    if (chosen.length === 0) {
      return;
    }
    setFeedback(applyBatch(chosen, action));
  };

  return (
    <Modal
      opened
      onClose={onClose}
      title={t('matrix.title')}
      centered
      className="deck-modal"
      classNames={{ content: 'matrix-modal', body: 'matrix-modal-body' }}
    >
      <Stack gap="sm" className="matrix-layout">
        <div className="matrix-toolbar">
          <Group justify="space-between" gap="xs" wrap="wrap">
            <Group gap="xs" wrap="nowrap">
              <Text size="xs" c="dimmed" role="status">
                {t('matrix.selected', { count: selected.size })}
              </Text>
              <Button
                size="compact-xs"
                variant="subtle"
                disabled={selected.size === 0}
                onClick={clearSelection}
              >
                {t('matrix.clearSelection')}
              </Button>
            </Group>
            <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
              {t('matrix.actions')}
            </Text>
          </Group>
          <Group gap="xs" wrap="wrap">
            <Button size="compact-xs" variant="light" disabled={chosen.length === 0} onClick={() => run('mute')}>
              {t('matrix.mute')}
            </Button>
            <Button size="compact-xs" variant="light" disabled={chosen.length === 0} onClick={() => run('unmute')}>
              {t('matrix.unmute')}
            </Button>
            <Button size="compact-xs" variant="light" disabled={chosen.length === 0} onClick={() => run('lightsOn')}>
              {t('matrix.lightsOn')}
            </Button>
            <Button size="compact-xs" variant="light" disabled={chosen.length === 0} onClick={() => run('lightsOff')}>
              {t('matrix.lightsOff')}
            </Button>
            <Button
              size="compact-xs"
              variant="light"
              color="yellow"
              disabled={chosen.length === 0}
              onClick={() => run('stop')}
            >
              {t('matrix.stopTasks')}
            </Button>
          </Group>
        </div>

        <div className="matrix-table-wrap">
          <Table verticalSpacing="xs" horizontalSpacing="sm" className="matrix-table">
            <Table.Thead>
              <Table.Tr className="matrix-head">
                <Table.Th className="matrix-select-cell">
                  <Checkbox
                    size="xs"
                    checked={allSelected}
                    indeterminate={someSelected}
                    disabled={entries.length === 0}
                    onChange={toggleAll}
                    aria-label={t('matrix.selectAll')}
                  />
                </Table.Th>
                <Table.Th>{t('matrix.device')}</Table.Th>
                <Table.Th>{t('matrix.status')}</Table.Th>
                <Table.Th>{t('matrix.heap')}</Table.Th>
                <Table.Th>{t('matrix.rssi')}</Table.Th>
                <Table.Th>{t('matrix.tasks')}</Table.Th>
                <Table.Th>{t('matrix.result')}</Table.Th>
              </Table.Tr>
            </Table.Thead>
            <Table.Tbody>
              {entries.map((entry) => (
                <MatrixRow
                  key={entry.address}
                  entry={entry}
                  selected={selected.has(entry.address)}
                  feedback={feedback[entry.address]}
                  onToggle={() => toggle(entry.address)}
                />
              ))}
              {entries.length === 0 ? (
                <Table.Tr>
                  <Table.Td colSpan={7}>
                    <Text size="xs" c="dimmed">
                      {t('device.none')}
                    </Text>
                  </Table.Td>
                </Table.Tr>
              ) : null}
            </Table.Tbody>
          </Table>
        </div>
      </Stack>
    </Modal>
  );
}
