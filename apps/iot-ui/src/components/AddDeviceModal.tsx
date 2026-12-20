import { useEffect, useMemo, useState } from 'react';
import { Alert, Button, Group, Modal, PasswordInput, Stack, Text, TextInput } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { deviceStore, normalizeKey, validKey, type DeviceEntry } from '../devices';
import { normalizeAddress } from '../endpoint';
import { localPermissionFor } from '../localNetwork';

/** Add a device by address + key, or edit the key/label of one already in the list. */
export function AddDeviceModal({
  opened,
  initial,
  defaultAddress,
  onClose,
  onSaved,
}: {
  opened: boolean;
  initial?: DeviceEntry | null;
  defaultAddress?: string;
  onClose: () => void;
  onSaved: (entry: DeviceEntry) => void;
}) {
  const { t } = useTranslation();
  const [address, setAddress] = useState('');
  const [key, setKey] = useState('');
  const [label, setLabel] = useState('');
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!opened) {
      return;
    }
    setAddress(initial?.address ?? defaultAddress ?? '');
    setKey(initial?.key ?? '');
    setLabel(initial?.label ?? '');
    setError(null);
  }, [opened, initial, defaultAddress]);

  const editing = Boolean(initial);
  const requiresLocalPermission = useMemo(() => {
    try {
      return localPermissionFor(window.location.origin, normalizeAddress(address)) !== null;
    } catch {
      return false;
    }
  }, [address]);

  const submit = () => {
    setError(null);
    const upper = normalizeKey(key);
    if (!validKey(upper)) {
      setError(t('device.invalidKey'));
      return;
    }
    let normalized: string;
    try {
      normalized = normalizeAddress(address);
    } catch {
      setError(t('device.invalidAddress'));
      return;
    }
    try {
      const entry = deviceStore.add(normalized, upper, label);
      onSaved(entry);
      onClose();
    } catch {
      setError(t('device.invalidKey'));
    }
  };

  return (
    <Modal
      opened={opened}
      onClose={onClose}
      title={editing ? t('device.edit') : t('device.add')}
      centered
      className="deck-modal"
    >
      <Stack gap="sm">
        <Text size="xs" c="dimmed">
          {t('device.addHint')}
        </Text>
        {error ? <Alert color="red">{error}</Alert> : null}
        <TextInput
          label={t('device.address')}
          placeholder="http://192.168.1.20"
          value={address}
          disabled={editing}
          onChange={(event) => setAddress(event.currentTarget.value)}
          className="mono"
          autoFocus={!editing}
        />
        {requiresLocalPermission ? (
          <Text size="xs" c="dimmed">
            {t('permission.addHint')}
          </Text>
        ) : null}
        <TextInput
          label={t('device.label')}
          placeholder={t('device.labelPlaceholder')}
          value={label}
          onChange={(event) => setLabel(event.currentTarget.value)}
        />
        <PasswordInput
          label={t('device.key')}
          placeholder={t('key.placeholder')}
          value={key}
          maxLength={8}
          onChange={(event) => setKey(event.currentTarget.value.toUpperCase())}
          className="mono"
          autoComplete="off"
          visibilityToggleButtonProps={{ 'aria-label': t('device.toggleKey') }}
          onKeyDown={(event) => {
            if (event.key === 'Enter') {
              submit();
            }
          }}
        />
        <Text size="xs" c="dimmed">
          {t('device.keyHint')}
        </Text>
        <Group justify="flex-end" mt="xs">
          <Button variant="default" onClick={onClose}>
            {t('common.cancel')}
          </Button>
          <Button onClick={submit}>{editing ? t('common.confirm') : t('device.submit')}</Button>
        </Group>
      </Stack>
    </Modal>
  );
}
