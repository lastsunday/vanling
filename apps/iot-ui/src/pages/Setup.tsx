import { useCallback, useEffect, useState } from 'react';
import {
  Alert,
  Badge,
  Button,
  Card,
  Center,
  Checkbox,
  Group,
  Loader,
  Modal,
  PasswordInput,
  Stack,
  Text,
  Title,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import {
  fetchScan,
  fetchState,
  fetchWeb,
  openSession,
  saveWeb,
  sendAction,
  setDeviceKey,
  Unavailable,
} from '../api';
import { LanguageSwitch } from '../components/LanguageSwitch';
import { PHASES, type Hello, type Scan, type ScanRow, type WebConfig } from '../schemas';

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
  const [web, setWeb] = useState<WebConfig | null>(null);
  const [webError, setWebError] = useState<string | null>(null);
  const [webBusy, setWebBusy] = useState(false);
  const [webSaved, setWebSaved] = useState(false);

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
        try {
          const nextWeb = await fetchWeb();
          if (!cancelled) {
            setWeb(nextWeb);
          }
        } catch (reason) {
          if (!cancelled) {
            setWebError(describe(reason));
          }
        }
        if (!cancelled) {
          await loadScan();
        }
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


  const updateWeb = (patch: Partial<WebConfig>) => {
    setWeb((current) => {
      if (!current) {
        return current;
      }
      const next = { ...current, ...patch };
      if (!next.http || !next.https) {
        next.redirect = false;
      }
      return next;
    });
    setWebSaved(false);
  };

  const webValid = Boolean(web) && (web!.http || web!.https);

  const submitWeb = async () => {
    if (!web || !webValid) {
      setWebError(t('setup.webNeedOne'));
      return;
    }
    setWebBusy(true);
    setWebError(null);
    try {
      await saveWeb({ http: web.http, https: web.https, redirect: web.redirect });
      setWebSaved(true);
    } catch (reason) {
      setWebError(describe(reason));
    } finally {
      setWebBusy(false);
    }
  };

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


      {web ? (
        <Card withBorder padding="sm" radius="md" mb="md">
          <Stack gap="xs">
            <Text size="sm" fw={500}>
              {t('setup.webTitle')}
            </Text>
            <Text size="xs" c="dimmed">
              {t('setup.webHint')}
            </Text>
            {!web.tls ? (
              <Alert color="yellow" py="xs">
                <Text size="xs">{t('setup.webTlsMissing')}</Text>
              </Alert>
            ) : null}
            <Checkbox
              label={t('setup.http')}
              checked={web.http}
              disabled={!web.tls || webBusy}
              onChange={(event) => updateWeb({ http: event.currentTarget.checked })}
            />
            <Checkbox
              label={t('setup.https')}
              checked={web.https}
              disabled={!web.tls || webBusy}
              onChange={(event) => updateWeb({ https: event.currentTarget.checked })}
            />
            <Checkbox
              label={t('setup.redirect')}
              description={t('setup.redirectHint')}
              checked={web.redirect}
              disabled={!web.tls || !web.http || !web.https || webBusy}
              onChange={(event) => updateWeb({ redirect: event.currentTarget.checked })}
            />
            {webError ? (
              <Alert color="red" py="xs">
                <Text size="xs">{webError}</Text>
              </Alert>
            ) : null}
            {webSaved ? (
              <Text size="xs" c="teal">
                {t('setup.webSaved')}
              </Text>
            ) : null}
            <Group justify="flex-end">
              <Button
                size="xs"
                loading={webBusy}
                disabled={!web.tls || !webValid}
                onClick={() => void submitWeb()}
              >
                {t('setup.webSave')}
              </Button>
            </Group>
          </Stack>
        </Card>
      ) : null}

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
