import { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  Badge,
  Button,
  Card,
  Center,
  Group,
  Loader,
  Modal,
  PasswordInput,
  Stack,
  Text,
  Title,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { fetchScan, fetchState, openSession, sendAction, setDeviceKey, Unavailable } from '../api';
import { LanguageSwitch } from '../components/LanguageSwitch';
import { PHASES, type Hello, type Scan, type ScanRow } from '../schemas';

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

const FAILED = PHASES.indexOf('failed');

export function Setup({ info }: { info: Hello }) {
  const { t } = useTranslation();
  const [scan, setScan] = useState<Scan | null>(null);
  const [busy, setBusy] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [target, setTarget] = useState<ScanRow | null>(null);
  const [password, setPassword] = useState('');
  const [joining, setJoining] = useState<string | null>(null);

  const describe = (reason: unknown) => (reason instanceof Error ? reason.message : String(reason));

  const loadScan = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      setScan(await fetchScan());
    } catch (reason) {
      setError(describe(reason));
    } finally {
      setBusy(false);
    }
  }, []);

  const scanNow = useCallback(async () => {
    setBusy(true);
    setError(null);
    try {
      let before = -1;
      try {
        before = (await fetchScan()).generation;
      } catch {
        // The first round this page ever waits for is the one the rescan asks for.
      }
      await sendAction({ op: 'network', action: 'rescan' });
      for (let attempt = 0; attempt < 25; attempt += 1) {
        await sleep(600);
        try {
          const next = await fetchScan();
          if (next.generation > before) {
            setScan(next);
            setBusy(false);
            return;
          }
        } catch (reason) {
          if (!(reason instanceof Unavailable)) {
            throw reason;
          }
        }
      }
      throw new Error('scan timeout');
    } catch (reason) {
      setError(describe(reason));
      setBusy(false);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      try {
        const key = await openSession();
        if (cancelled) {
          return;
        }
        setDeviceKey(key);
        await loadScan();
      } catch (reason) {
        if (!cancelled) {
          setError(describe(reason));
          setBusy(false);
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [loadScan]);

  const join = async (row: ScanRow, passphrase: string) => {
    setTarget(null);
    setPassword('');
    setError(null);
    setJoining(row.ssid);
    try {
      await sendAction({ op: 'network', action: 'join', ssid: row.ssid, password: passphrase });
    } catch (reason) {
      setJoining(null);
      setError(describe(reason));
      return;
    }
    for (let attempt = 0; attempt < 20; attempt += 1) {
      await sleep(1000);
      try {
        const next = await fetchState();
        if (next.link.phase === FAILED) {
          setJoining(null);
          setError(t('setup.rejected', { ssid: row.ssid }));
          return;
        }
        if (!next.link.setup) {
          return;
        }
      } catch {
        // The access point is gone: the device took the join and left.
        return;
      }
    }
    setJoining(null);
    setError(t('setup.rejected', { ssid: row.ssid }));
  };

  return (
    <div className="shell">
      <Group justify="space-between" align="center" mb="md">
        <Stack gap={0}>
          <Title order={2}>{t('setup.title')}</Title>
          <Text size="xs" c="dimmed" className="mono">
            {info.name} · {info.mac}
          </Text>
        </Stack>
        <Group gap="xs">
          <Badge variant="light" color="teal">
            {t('app.setup')}
          </Badge>
          <LanguageSwitch />
        </Group>
      </Group>

      <Text size="sm" c="dimmed" mb="md">
        {t('setup.intro')}
      </Text>

      {joining ? (
        <Alert color="teal" title={t('setup.joining', { ssid: joining })} mb="md">
          {t('setup.joined', { ssid: joining })}
        </Alert>
      ) : null}

      {error ? (
        <Alert color="red" title={t('setup.failed', { message: error })} mb="md">
          <Button size="xs" variant="light" onClick={() => void scanNow()}>
            {t('setup.retry')}
          </Button>
        </Alert>
      ) : null}

      {!scan && busy ? (
        <Center h="30vh">
          <Stack align="center" gap="xs">
            <Loader />
            <Text size="sm" c="dimmed">
              {t('setup.scan')}
            </Text>
          </Stack>
        </Center>
      ) : null}

      <Stack gap="xs">
        {scan?.aps.length === 0 ? (
          <Text size="sm" c="dimmed">
            {t('setup.empty')}
          </Text>
        ) : null}
        {scan?.aps.map((row) => (
          <Card key={`${row.ssid}-${row.bssid}`} withBorder padding="sm" radius="md">
            <Group justify="space-between" wrap="nowrap">
              <Stack gap={2} style={{ minWidth: 0 }}>
                <Group gap="xs" wrap="nowrap">
                  <Text size="sm" fw={500} truncate>
                    {row.ssid}
                  </Text>
                  {row.saved ? (
                    <Badge size="xs" variant="light">
                      {t('setup.saved')}
                    </Badge>
                  ) : null}
                </Group>
                <Text size="xs" c="dimmed">
                  {row.secured ? t('link.secured') : t('setup.open')} · {row.rssi} dBm
                </Text>
              </Stack>
              <Button
                size="xs"
                variant="light"
                disabled={joining !== null}
                onClick={() => {
                  if (row.secured) {
                    setTarget(row);
                  } else {
                    void join(row, '');
                  }
                }}
              >
                {t('setup.choose')}
              </Button>
            </Group>
          </Card>
        ))}
      </Stack>

      <Group mt="md">
        <Button size="xs" variant="default" loading={busy} onClick={() => void scanNow()}>
          {t('network.rescan')}
        </Button>
      </Group>

      <Modal opened={target !== null} onClose={() => setTarget(null)} title={t('setup.join')}>
        <Stack gap="sm">
          <Text size="sm" className="mono">
            {target?.ssid}
          </Text>
          <PasswordInput
            value={password}
            onChange={(event) => setPassword(event.currentTarget.value)}
            placeholder={t('setup.passwordHint')}
            autoFocus
            onKeyDown={(event) => {
              if (event.key === 'Enter' && target) {
                void join(target, password);
              }
            }}
          />
          <Group justify="flex-end">
            <Button size="xs" variant="default" onClick={() => setTarget(null)}>
              {t('common.cancel')}
            </Button>
            <Button size="xs" onClick={() => target && void join(target, password)}>
              {t('common.confirm')}
            </Button>
          </Group>
        </Stack>
      </Modal>
    </div>
  );
}
