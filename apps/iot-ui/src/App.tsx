import { useEffect, useState } from 'react';
import {
  Alert,
  Badge,
  Center,
  Group,
  Loader,
  Stack,
  Tabs,
  Text,
  Title,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import {
  fetchState,
  getDeviceKey,
  hello as fetchHello,
  sendAction,
  setDeviceKey,
  Unauthorized,
} from './api';
import { ROLE_LAMP, ROLE_SCREEN, type Action, type DeviceState, type Hello } from './schemas';
import { useHashView } from './hooks';
import { LanguageSwitch } from './components/LanguageSwitch';
import { KeyGate } from './pages/KeyGate';
import { Overview } from './pages/Overview';
import { Display } from './pages/Display';
import { Rgb } from './pages/Rgb';
import { Network } from './pages/Network';
import { System } from './pages/System';
import { Setup } from './pages/Setup';

const views = ['overview', 'display', 'rgb', 'network', 'system'] as const;
type View = (typeof views)[number];

export function App() {
  const { t } = useTranslation();
  const [info, setInfo] = useState<Hello | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    fetchHello()
      .then(setInfo)
      .catch((error: unknown) => setProblem(error instanceof Error ? error.message : String(error)));
  }, []);

  if (problem) {
    return (
      <div className="shell">
        <Alert color="red" title={t('common.unknown')}>
          {problem}
        </Alert>
      </div>
    );
  }
  if (!info) {
    return (
      <Center h="60vh">
        <Loader />
      </Center>
    );
  }
  return info.setup ? <Setup info={info} /> : <Console info={info} />;
}

function Console({ info }: { info: Hello }) {
  const { t } = useTranslation();
  const [key, setKey] = useState<string | null>(getDeviceKey());
  const [refused, setRefused] = useState(false);
  const [state, setState] = useState<DeviceState | null>(null);
  const [view, select] = useHashView<View>('overview', views);

  useEffect(() => {
    if (!key) {
      return;
    }
    let cancelled = false;
    let timer: number | undefined;
    const run = async () => {
      try {
        const next = await fetchState();
        if (!cancelled) {
          setState(next);
        }
      } catch (error) {
        if (!cancelled && error instanceof Unauthorized) {
          setDeviceKey(null);
          setKey(null);
          setState(null);
          setRefused(true);
        }
      }
      if (!cancelled) {
        timer = window.setTimeout(run, 1200);
      }
    };
    void run();
    return () => {
      cancelled = true;
      if (timer !== undefined) {
        window.clearTimeout(timer);
      }
    };
  }, [key]);

  const send = async (action: Action) => {
    try {
      await sendAction(action);
    } catch (error) {
      if (error instanceof Unauthorized) {
        setDeviceKey(null);
        setKey(null);
        setState(null);
        setRefused(true);
        return;
      }
      throw error;
    }
  };

  const hasScreen = state === null || state.roles.includes(ROLE_SCREEN);
  const hasLamp = state === null || state.roles.includes(ROLE_LAMP);
  const hasRgb = hasScreen || hasLamp;

  useEffect(() => {
    if (state && ((view === 'display' && !hasScreen) || (view === 'rgb' && !hasRgb))) {
      select('overview');
    }
  }, [state, view, hasScreen, hasRgb, select]);

  if (!key || refused) {
    return (
      <KeyGate
        info={info}
        refused={refused}
        onAccepted={(accepted) => {
          setRefused(false);
          setKey(accepted);
        }}
      />
    );
  }

  return (
    <div className="shell">
      <Group justify="space-between" align="center" mb="md">
        <Stack gap={0}>
          <Title order={2}>{t('app.name')}</Title>
          <Text size="xs" c="dimmed" className="mono">
            {t('app.subtitle')} · {info.mac}
          </Text>
        </Stack>
        <Group gap="xs">
          <Badge variant="light">{t('app.lan')}</Badge>
          <LanguageSwitch />
        </Group>
      </Group>

      <Tabs value={view} onChange={(next) => next && select(next as View)}>
        <Tabs.List grow mb="md">
          <Tabs.Tab value="overview">{t('nav.overview')}</Tabs.Tab>
          {hasScreen ? <Tabs.Tab value="display">{t('nav.display')}</Tabs.Tab> : null}
          {hasRgb ? <Tabs.Tab value="rgb">{t('nav.rgb')}</Tabs.Tab> : null}
          <Tabs.Tab value="network">{t('nav.network')}</Tabs.Tab>
          <Tabs.Tab value="system">{t('nav.system')}</Tabs.Tab>
        </Tabs.List>
        <Tabs.Panel value="overview">
          {state ? (
            <Overview info={info} state={state} send={send} />
          ) : (
            <Center h="40vh">
              <Loader />
            </Center>
          )}
        </Tabs.Panel>
        <Tabs.Panel value="display">{state ? <Display state={state} send={send} /> : null}</Tabs.Panel>
        <Tabs.Panel value="rgb">{state ? <Rgb state={state} send={send} /> : null}</Tabs.Panel>
        <Tabs.Panel value="network">
          {state ? <Network state={state} send={send} /> : null}
        </Tabs.Panel>
        <Tabs.Panel value="system">
          <System info={info} state={state} />
        </Tabs.Panel>
      </Tabs>
    </div>
  );
}
