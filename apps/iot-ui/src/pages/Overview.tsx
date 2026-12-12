import { Badge, Button, Card, Group, SimpleGrid, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import {
  AUDIO_PHASES,
  BACKED,
  LIGHT_MODES,
  PHASES,
  PLAYBACK_PHASES,
  ROLE_LAMP,
  ROLE_SCREEN,
  type Action,
  type DeviceState,
  type Hello,
} from '../schemas';

const caps = [
  ['motion', BACKED.motion],
  ['audio', BACKED.audio],
  ['playback', BACKED.playback],
  ['camera', BACKED.camera],
  ['network', BACKED.network],
] as const;

export function Overview({
  info,
  state,
  send,
}: {
  info: Hello;
  state: DeviceState;
  send: (action: Action) => Promise<void>;
}) {
  const { t } = useTranslation();
  const link = state.link;
  const phase = PHASES[link.phase] ?? 'off';
  const health = state.health;
  const used = Math.max(info.heapTotal - health.heapFree, 0);
  const usedPct = info.heapTotal > 0 ? Math.min((used * 100) / info.heapTotal, 100) : 0;
  const audio = (state.backed & BACKED.audio) !== 0;
  const playback = (state.backed & BACKED.playback) !== 0;

  return (
    <SimpleGrid cols={{ base: 1, sm: 2 }} spacing="md">
      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase">
          {t('link.title')}
        </Text>
        <Stack gap={6} mt="xs">
          <Group justify="space-between">
            <Text size="sm">{t('link.phase')}</Text>
            <Badge color={phase === 'connected' ? 'teal' : phase === 'failed' ? 'red' : 'gray'}>
              {t(`link.phases.${phase}`)}
            </Badge>
          </Group>
          <Row label={t('link.ssid')} value={link.ssid || t('common.none')} />
          <Row label={t('link.ip')} value={link.address ?? t('common.none')} />
          <Row label={t('link.mac')} value={link.mac ?? t('common.unknown')} />
          <Row label={t('link.channel')} value={link.channel === null ? t('common.none') : String(link.channel)} />
          <Row
            label={t('link.signal')}
            value={link.rssi === null ? t('common.none') : `${link.rssi} dBm`}
          />
          <Row
            label={t('link.security')}
            value={link.secured === null ? t('common.none') : link.secured ? t('link.secured') : t('link.open')}
          />
          <Row label={t('link.saved')} value={link.saved ? t('link.saved') : t('link.unsaved')} />
        </Stack>
      </Card>

      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase">
          {t('overview.device')}
        </Text>
        <Stack gap={6} mt="xs">
          <Row label={t('system.chip')} value={info.chip} />
          <Row label={t('system.firmware')} value={info.fw} />
          <Row label={t('system.uptime')} value={duration(health.uptime)} />
          <Row
            label={t('system.cpu')}
            value={health.clock ? `${health.clock} MHz` : t('common.unknown')}
          />
          <Row label={t('overview.page')} value={state.page.name || t('common.none')} />
          <Group justify="space-between">
            <Text size="sm" c="dimmed">
              {t('system.heap')}
            </Text>
            <Text size="xs" className="mono">
              {`${kib(used)} / ${kib(info.heapTotal)}`}
            </Text>
          </Group>
          <div className="meter">
            <div className="meter-fill" style={{ width: `${usedPct}%` }} />
          </div>
          <Text size="xs" c="dimmed">
            {t('overview.heapLow', { value: kib(health.heapMin) })}
          </Text>
        </Stack>
      </Card>

      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
          {t('overview.capabilities')}
        </Text>
        <Group gap="xs">
          {state.roles.includes(ROLE_SCREEN) ? (
            <Badge variant="light">{t('overview.roles.screen')}</Badge>
          ) : null}
          {state.roles.includes(ROLE_LAMP) ? (
            <Badge variant="light">{t('overview.roles.lamp')}</Badge>
          ) : null}
          {caps
            .filter(([, bit]) => (state.backed & bit) !== 0)
            .map(([name]) => (
              <Badge key={name} variant="light">
                {t(`overview.caps.${name}`)}
              </Badge>
            ))}
        </Group>
        <Text size="xs" c="dimmed" mt="sm">
          {t('overview.roleHint')}
        </Text>
      </Card>

      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
          {t('overview.surfaces')}
        </Text>
        <Stack gap="xs">
          {state.roles.map((role, instance) => {
            if (role === 0) {
              return null;
            }
            const light = state.lights[instance];
            return (
              <Group key={instance} justify="space-between">
                <Text size="sm">
                  {role === ROLE_SCREEN ? t('overview.roles.screen') : t('overview.roles.lamp')}{' '}
                  {instance + 1}
                </Text>
                <Group gap="xs">
                  <Badge variant="light">
                    {t(`lights.mode.${LIGHT_MODES[light.mode] ?? 'off'}`)}
                  </Badge>
                  <Text size="xs" c="dimmed">
                    {light.brightness}
                  </Text>
                  <span
                    className="swatch"
                    style={{
                      width: 24,
                      height: 24,
                      borderRadius: 6,
                      background: `hsl(${(light.hue / 255) * 360} 70% 55%)`,
                    }}
                  />
                </Group>
              </Group>
            );
          })}
          {state.roles.every((role) => role === 0) ? (
            <Text size="sm" c="dimmed">
              {t('common.none')}
            </Text>
          ) : null}
        </Stack>
      </Card>

      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
          {t('overview.audio')}
        </Text>
        {audio ? (
          <Group gap="xs" mb="sm">
            <Button
              size="xs"
              variant="light"
              onClick={() => void send({ op: 'audio', action: 'start' })}
              disabled={state.audio === 1}
            >
              {t('overview.record')}
            </Button>
            <Button
              size="xs"
              variant="light"
              onClick={() => void send({ op: 'audio', action: 'stop' })}
              disabled={state.audio !== 1}
            >
              {t('overview.stop')}
            </Button>
            <Badge variant="light">
              {t(`phases.audio.${AUDIO_PHASES[state.audio] ?? 'idle'}`)}
            </Badge>
          </Group>
        ) : (
          <Text size="xs" c="dimmed" mb="sm">
            {t('overview.absent')}
          </Text>
        )}
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
          {t('overview.playback')}
        </Text>
        {playback ? (
          <Group gap="xs">
            <Button size="xs" variant="light" onClick={() => void send({ op: 'playback', action: 'next' })}>
              {t('overview.play')}
            </Button>
            <Button
              size="xs"
              variant="light"
              onClick={() => void send({ op: 'playback', action: 'mute', muted: !state.muted })}
            >
              {state.muted ? t('overview.unmute') : t('overview.mute')}
            </Button>
            <Badge variant="light">
              {t(`phases.playback.${PLAYBACK_PHASES[state.playback] ?? 'idle'}`)}
            </Badge>
          </Group>
        ) : (
          <Text size="xs" c="dimmed">
            {t('overview.absent')}
          </Text>
        )}
      </Card>
    </SimpleGrid>
  );
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <Group justify="space-between">
      <Text size="sm" c="dimmed">
        {label}
      </Text>
      <Text size="sm" className="mono">
        {value}
      </Text>
    </Group>
  );
}

function kib(bytes: number): string {
  return `${Math.round(bytes / 1024)} KiB`;
}

function duration(seconds: number): string {
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const rest = seconds % 60;
  return hours > 0 ? `${hours}h ${minutes}m` : minutes > 0 ? `${minutes}m ${rest}s` : `${rest}s`;
}
