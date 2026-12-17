import { useEffect, useRef, useState } from 'react';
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
  DeviceStream,
  getDeviceKey,
  hello as fetchHello,
  sendAction,
  setDeviceKey,
  Unauthorized,
} from './api';
import { BACKED, ROLE_LAMP, ROLE_SCREEN, type Action, type DeviceState, type Hello } from './schemas';
import { useHashView } from './hooks';
import { LanguageSwitch } from './components/LanguageSwitch';
import { KeyGate } from './pages/KeyGate';
import { Overview } from './pages/Overview';
import { Display } from './pages/Display';
import { Rgb } from './pages/Rgb';
import { Network } from './pages/Network';
import { System } from './pages/System';
import { Setup } from './pages/Setup';
import { Media } from './pages/Media';
import { State } from './pages/State';

const views = ['overview', 'media', 'state', 'display', 'rgb', 'network', 'system'] as const;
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
  const [live, setLive] = useState<DeviceStream | null>(null);
  const [connected, setConnected] = useState(false);

  const stream = useRef<DeviceStream | null>(null);

  useEffect(() => {
    if (!key) {
      return;
    }
    const socket = new DeviceStream(
      key,
      setState,
      () => {
        setRefused(false);
        setConnected(true);
      },
      () => {
        setDeviceKey(null);
        setKey(null);
        setState(null);
        setRefused(true);
        setConnected(false);
      },
      () => setConnected(false),
    );
    stream.current = socket;
    setLive(socket);
    socket.connect();
    return () => {
      socket.close();
      stream.current = null;
      setLive(null);
      setConnected(false);
    };
  }, [key]);

  const send = async (action: Action) => {
    if (stream.current?.send(action)) {
      return;
    }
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
  const hasMedia =
    state === null || (state.backed & (BACKED.audio | BACKED.camera)) !== 0;

  useEffect(() => {
    if (
      state &&
      ((view === 'display' && !hasScreen) ||
        (view === 'rgb' && !hasRgb) ||
        (view === 'media' && !hasMedia))
    ) {
      select('overview');
    }
  }, [state, view, hasScreen, hasRgb, hasMedia, select]);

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

      <Tabs value={view} onChange={(next) => next && select(next as View)} keepMountedMode="display-none">
        <Tabs.List grow mb="md">
          <Tabs.Tab value="overview">{t('nav.overview')}</Tabs.Tab>
          {hasMedia ? <Tabs.Tab value="media">{t('nav.media')}</Tabs.Tab> : null}
          <Tabs.Tab value="state">{t('nav.state')}</Tabs.Tab>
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
        <Tabs.Panel value="media">
          {state ? (
            <Media
              stream={live}
              connected={connected}
              volume={state.volume}
              speaker={(state.backed & BACKED.playback) !== 0}
            />
          ) : null}
        </Tabs.Panel>
        <Tabs.Panel value="state">{state ? <State state={state} /> : null}</Tabs.Panel>
        <Tabs.Panel value="display">{state ? <Display state={state} send={send} /> : null}</Tabs.Panel>
        <Tabs.Panel value="rgb">{state ? <Rgb state={state} send={send} /> : null}</Tabs.Panel>
        <Tabs.Panel value="network">
          {state ? <Network state={state} send={send} /> : null}
        </Tabs.Panel>
        <Tabs.Panel value="system">
          <System info={info} state={state} send={send} />
        </Tabs.Panel>
      </Tabs>
    </div>
  );
}
