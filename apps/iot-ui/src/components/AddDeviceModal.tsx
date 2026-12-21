import { useEffect, useMemo, useState } from 'react';
import { Alert, Button, Group, Modal, PasswordInput, Stack, Text, TextInput } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { probeDevice, type ProbeResult } from '../connection';
import { deviceStore, normalizeKey, validKey, type DeviceEntry } from '../devices';
import { normalizeAddress } from '../endpoint';
import { shortDeviceId } from '../identity';
import { localPermissionFor } from '../localNetwork';

function probeErrorKey(reason: Extract<ProbeResult, { ok: false }>['reason']): string {
  if (reason === 'refused') {
    return 'device.probeRefused';
  }
  return reason === 'identity' ? 'device.probeIdentity' : 'device.probeUnreachable';
}

/** Add or edit a device: both paths verify the MAC over the device socket before saving. */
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
  const [addresses, setAddresses] = useState<string[]>([]);
  const [key, setKey] = useState('');
  const [label, setLabel] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!opened) {
      return;
    }
    setAddress(initial ? '' : (defaultAddress ?? ''));
    setAddresses(initial ? [...initial.addresses] : []);
    setKey(initial?.key ?? '');
    setLabel(initial?.label ?? '');
    setError(null);
    setBusy(false);
  }, [opened, initial, defaultAddress]);

  const editing = Boolean(initial);
  const requiresLocalPermission = useMemo(() => {
    try {
      if (!address.trim()) {
        return false;
      }
      return localPermissionFor(window.location.origin, normalizeAddress(address)) !== null;
    } catch {
      return false;
    }
  }, [address]);

  const addEndpoint = async (target: string, upperKey: string): Promise<string | null> => {
    let normalized: string;
    try {
      normalized = normalizeAddress(target);
    } catch {
      return t('device.invalidAddress');
    }
    if (addresses.includes(normalized)) {
      setAddress('');
      return null;
    }
    const expectedId = initial?.id;
    const result = await probeDevice(normalized, upperKey, expectedId);
    if (!result.ok) {
      return t(probeErrorKey(result.reason));
    }
    if (expectedId !== undefined && result.probe.id !== expectedId) {
      return t('device.probeIdentity');
    }
    setAddresses((current) => (current.includes(normalized) ? current : [normalized, ...current]));
    setAddress('');
    return null;
  };

  const submit = async () => {
    setError(null);
    const upper = normalizeKey(key);
    if (!validKey(upper)) {
      setError(t('device.invalidKey'));
      return;
    }
    const target = address.trim();
    if (editing && initial) {
      setBusy(true);
      try {
        let nextAddresses = addresses;
        if (target) {
          try {
            const normalized = normalizeAddress(target);
            if (!nextAddresses.includes(normalized)) {
              const result = await probeDevice(normalized, upper, initial.id);
              if (!result.ok) {
                setError(t(probeErrorKey(result.reason)));
                return;
              }
              nextAddresses = [normalized, ...nextAddresses];
            }
          } catch {
            setError(t('device.invalidAddress'));
            return;
          }
        }
        if (upper !== initial.key) {
          const result = await probeDevice(
            nextAddresses[0] ?? initial.addresses[0]!,
            upper,
            initial.id,
          );
          if (!result.ok) {
            setError(t(probeErrorKey(result.reason)));
            return;
          }
        }
        for (const endpoint of nextAddresses) {
          if (!initial.addresses.includes(endpoint)) {
            deviceStore.addAddress(initial.id, endpoint);
          }
        }
        for (const endpoint of initial.addresses) {
          if (!nextAddresses.includes(endpoint)) {
            deviceStore.removeAddress(initial.id, endpoint);
          }
        }
        const updated = deviceStore.update(initial.id, { key: upper, label });
        if (updated) {
          onSaved(deviceStore.get(initial.id) ?? updated);
        }
        onClose();
      } finally {
        setBusy(false);
      }
      return;
    }
    let normalized: string;
    try {
      normalized = normalizeAddress(target);
    } catch {
      setError(t('device.invalidAddress'));
      return;
    }
    setBusy(true);
    try {
      const result = await probeDevice(normalized, upper);
      if (!result.ok) {
        setError(t(probeErrorKey(result.reason)));
        return;
      }
      const entry = deviceStore.add(normalized, upper, { mac: result.probe.mac }, label);
      onSaved(entry);
      onClose();
    } catch {
      setError(t('device.probeUnreachable'));
    } finally {
      setBusy(false);
    }
  };

  const addTypedEndpoint = async () => {
    setError(null);
    const upper = normalizeKey(key);
    if (!validKey(upper)) {
      setError(t('device.invalidKey'));
      return;
    }
    setBusy(true);
    try {
      const nextError = await addEndpoint(address, upper);
      if (nextError) {
        setError(nextError);
      }
    } finally {
      setBusy(false);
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
        {editing && initial ? (
          <Stack gap={4} className="modal-identity">
            <Text size="xs" c="dimmed" className="mono" title={initial.id}>
              {t('device.deviceId')}: {shortDeviceId(initial.id)}
            </Text>
            <Text size="xs" c="dimmed" className="mono">
              {t('link.mac')}: {initial.mac}
            </Text>
            <Text size="xs" c="dimmed">
              {t('device.endpoints')}
            </Text>
            <div className="modal-endpoints">
              {addresses.map((endpoint) => (
                <Group key={endpoint} justify="space-between" gap="xs" wrap="nowrap">
                  <Text size="xs" className="mono" truncate>
                    {endpoint}
                  </Text>
                  {addresses.length > 1 ? (
                    <Button
                      size="compact-xs"
                      variant="subtle"
                      color="red"
                      disabled={busy}
                      aria-label={`${t('device.removeEndpoint')} ${endpoint}`}
                      onClick={() => {
                        setAddresses((current) =>
                          current.length > 1
                            ? current.filter((item) => item !== endpoint)
                            : current,
                        );
                      }}
                    >
                      {t('device.removeEndpoint')}
                    </Button>
                  ) : null}
                </Group>
              ))}
            </div>
          </Stack>
        ) : null}
        <TextInput
          label={editing ? t('device.addEndpoint') : t('device.address')}
          placeholder="http://192.168.1.20"
          value={address}
          onChange={(event) => setAddress(event.currentTarget.value)}
          className="mono"
          autoFocus={!editing}
          onKeyDown={(event) => {
            if (event.key === 'Enter') {
              if (editing) {
                void addTypedEndpoint();
              } else {
                void submit();
              }
            }
          }}
        />
        {editing ? (
          <Group justify="flex-end">
            <Button
              size="xs"
              variant="light"
              loading={busy}
              disabled={!address.trim()}
              onClick={() => void addTypedEndpoint()}
            >
              {t('device.addEndpoint')}
            </Button>
          </Group>
        ) : null}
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
            if (event.key === 'Enter' && !editing) {
              void submit();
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
          <Button loading={busy} onClick={() => void submit()}>
            {editing ? t('common.confirm') : t('device.submit')}
          </Button>
        </Group>
      </Stack>
    </Modal>
  );
}
