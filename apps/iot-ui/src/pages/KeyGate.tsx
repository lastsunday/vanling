import { useState } from 'react';
import { Alert, Button, Card, Center, Group, Stack, Text, TextInput, Title } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { fetchState, setDeviceKey } from '../api';
import { LanguageSwitch } from '../components/LanguageSwitch';
import type { Hello } from '../schemas';

export function KeyGate({
  info,
  refused,
  onAccepted,
}: {
  info: Hello;
  refused: boolean;
  onAccepted: (key: string) => void;
}) {
  const { t } = useTranslation();
  const [value, setValue] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(refused);

  const submit = async () => {
    const key = value.trim().toUpperCase();
    if (!key) {
      return;
    }
    setBusy(true);
    setDeviceKey(key);
    try {
      await fetchState();
      onAccepted(key);
    } catch {
      setDeviceKey(null);
      setError(true);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Center h="80vh" px="md">
      <Card withBorder padding="lg" radius="md" w="100%" maw={380}>
        <Stack gap="sm">
          <Group justify="space-between" align="center">
            <Title order={4}>{t('key.title')}</Title>
            <LanguageSwitch />
          </Group>
          <Text size="sm" c="dimmed">
            {t('key.hint')}
          </Text>
          {error ? <Alert color="red">{t('key.refused')}</Alert> : null}
          <TextInput
            value={value}
            onChange={(event) => setValue(event.currentTarget.value)}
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
            <Text size="xs" c="dimmed" className="mono">
              {info.mac}
            </Text>
            <Button loading={busy} onClick={() => void submit()}>
              {t('key.submit')}
            </Button>
          </Group>
        </Stack>
      </Card>
    </Center>
  );
}
