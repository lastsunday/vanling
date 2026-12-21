import { useState } from 'react';
import { Alert, Button, Card, Center, Group, Stack, Text, TextInput, Title } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { probeDevice } from '../connection';
import { LanguageSwitch } from '../components/LanguageSwitch';
import { validKey, normalizeKey } from '../devices';
import type { DeviceInfo } from '../schemas';

export function KeyGate({
  info,
  address,
  refused,
  onAccepted,
  onBrowse,
}: {
  info: DeviceInfo;
  address: string;
  refused: boolean;
  onAccepted: (key: string, mac: string) => void;
  onBrowse: () => void;
}) {
  const { t } = useTranslation();
  const [value, setValue] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(refused ? t('key.refused') : null);

  const submit = async () => {
    const key = normalizeKey(value);
    if (!validKey(key)) {
      setError(t('device.invalidKey'));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const result = await probeDevice(address, key);
      if (result.ok) {
        onAccepted(key, result.probe.mac);
      } else if (result.reason === 'identity') {
        setError(t('device.probeIdentity'));
      } else {
        setError(t(result.reason === 'refused' ? 'key.refused' : 'device.probeUnreachable'));
      }
    } finally {
      setBusy(false);
    }
  };

  return (
    <Center mih="100vh" px="md" className="landing-bg">
      <Card withBorder padding="lg" radius="md" w="100%" maw={420} className="panel landing-card">
        <Stack gap="sm">
          <Group justify="space-between" align="center">
            <Title order={3}>{t('key.title')}</Title>
            <LanguageSwitch />
          </Group>
          <Text size="sm" c="dimmed">
            {t('key.hint')}
          </Text>
          <Text size="xs" c="dimmed" className="mono">
            {info.name} · {info.mac} · {address}
          </Text>
          {error ? <Alert color="red">{error}</Alert> : null}
          <TextInput
            value={value}
            onChange={(event) => setValue(event.currentTarget.value.toUpperCase())}
            placeholder={t('key.placeholder')}
            maxLength={8}
            autoFocus
            className="mono"
            onKeyDown={(event) => {
              if (event.key === 'Enter') {
                void submit();
              }
            }}
          />
          <Group justify="space-between">
            <Button size="xs" variant="subtle" color="gray" onClick={onBrowse}>
              {t('device.browse')}
            </Button>
            <Button loading={busy} onClick={() => void submit()}>
              {t('key.submit')}
            </Button>
          </Group>
        </Stack>
      </Card>
    </Center>
  );
}
