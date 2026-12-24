import { useCallback, useState, type ReactNode } from 'react';
import { Button, Group, Modal, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceState } from '../schemas';
import {
  preferredServerStopMode,
  SERVER_PAUSE_SECONDS,
  type ServerStopMode,
} from '../serverInfo';

export type ServerStopDialogMode = ServerStopMode | 'mixed';

export function ServerStopDialog({
  opened,
  mode,
  selfHosted,
  alsoStopsTasks,
  onCancel,
  onConfirm,
}: {
  opened: boolean;
  mode: ServerStopDialogMode;
  selfHosted?: boolean;
  alsoStopsTasks?: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const { t } = useTranslation();
  const titleKey =
    mode === 'mixed'
      ? 'device.serverStopTitleMixed'
      : mode === 'hold'
        ? 'device.serverStopTitleHold'
        : 'device.serverStopTitlePause';
  const bodyKey =
    mode === 'mixed'
      ? 'device.serverStopBodyMixed'
      : mode === 'hold'
        ? 'device.serverStopBodyHold'
        : 'device.serverStopBodyPause';
  const confirmKey =
    mode === 'mixed'
      ? 'device.serverStopConfirmMixed'
      : mode === 'hold'
        ? 'device.serverStopConfirmHold'
        : 'device.serverStopConfirmPause';
  return (
    <Modal
      opened={opened}
      onClose={onCancel}
      title={t(titleKey)}
      centered
      size="sm"
      className="deck-modal"
    >
      <Stack gap="md">
        <Text size="sm">{t(bodyKey, { count: SERVER_PAUSE_SECONDS })}</Text>
        {alsoStopsTasks ? (
          <Text size="sm" c="dimmed">
            {t('device.serverStopAlsoTasks')}
          </Text>
        ) : null}
        {selfHosted ? (
          <Text size="sm" c="orange" className="server-stop-self-hosted">
            {t('device.serverStopSelfHosted')}
          </Text>
        ) : null}
        <Group justify="flex-end">
          <Button variant="default" onClick={onCancel}>
            {t('common.cancel')}
          </Button>
          <Button color="red" onClick={onConfirm}>
            {t(confirmKey)}
          </Button>
        </Group>
      </Stack>
    </Modal>
  );
}

export function useServerStopConfirm({
  state,
  selfHosted,
  onConfirm,
}: {
  state: DeviceState | null;
  selfHosted?: boolean;
  onConfirm: (mode: ServerStopMode) => void;
}): {
  request: (mode?: ServerStopMode, options?: { alsoStopsTasks?: boolean; selfHosted?: boolean }) => void;
  asking: boolean;
  dialog: ReactNode;
} {
  const [pending, setPending] = useState<{
    mode: ServerStopMode;
    alsoStopsTasks?: boolean;
    selfHosted?: boolean;
  } | null>(null);
  const request = useCallback(
    (
      mode?: ServerStopMode,
      options?: { alsoStopsTasks?: boolean; selfHosted?: boolean },
    ) => {
      if (!state) {
        return;
      }
      setPending({
        mode: mode ?? preferredServerStopMode(state),
        alsoStopsTasks: options?.alsoStopsTasks,
        selfHosted: options?.selfHosted ?? selfHosted,
      });
    },
    [state, selfHosted],
  );
  const dialog = pending ? (
    <ServerStopDialog
      opened
      mode={pending.mode}
      selfHosted={pending.selfHosted}
      alsoStopsTasks={pending.alsoStopsTasks}
      onCancel={() => setPending(null)}
      onConfirm={() => {
        const mode = pending.mode;
        setPending(null);
        onConfirm(mode);
      }}
    />
  ) : null;
  return { request, asking: pending !== null, dialog };
}
