import { Badge, Button, Card, Group, SimpleGrid, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import {
  AUDIO_PHASES,
  LIGHT_MODES,
  PHASES,
  PLAYBACK_PHASES,
  type Action,
  type DeviceState,
} from '../schemas';

export function Overview({
  state,
  send,
}: {
  state: DeviceState;
  send: (action: Action) => Promise<void>;
}) {
  const { t } = useTranslation();
  const link = state.link;
  const phase = PHASES[link.phase] ?? 'off';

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
          <Row label={t('link.saved')} value={link.saved ? t('link.saved') : t('link.unsaved')} />
        </Stack>
      </Card>

      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase">
          {t('overview.device')}
        </Text>
        <Stack gap={6} mt="xs">
          <Row label={t('overview.page')} value={state.page.name || t('common.none')} />
          <Row label={t('overview.dropped')} value={String(state.dropped)} />
          <Row label={t('lights.title')} value={String(state.lights.length)} />
          <Row label={t('overview.backlight')} value={`${state.backlight}%`} />
          <Row label={t('overview.audio')} value={t(`phases.audio.${AUDIO_PHASES[state.audio] ?? 'idle'}`)} />
          <Row
            label={t('overview.playback')}
            value={t(`phases.playback.${PLAYBACK_PHASES[state.playback] ?? 'idle'}`)}
          />
        </Stack>
      </Card>

      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
          {t('overview.lights')}
        </Text>
        <Stack gap="xs">
          {state.lights.length === 0 ? (
            <Text size="sm" c="dimmed">
              {t('common.none')}
            </Text>
          ) : (
            state.lights.map((light, instance) => (
              <Group key={instance} justify="space-between">
                <Text size="sm">{t('lights.lamp')} {instance + 1}</Text>
                <Group gap="xs">
                  <Badge variant="light">
                    {t(`lights.mode.${LIGHT_MODES[light.mode] ?? 'off'}`)}
                  </Badge>
                  <Text size="xs" c="dimmed">
                    {light.brightness}
                  </Text>
                  <span
                    className="swatch"
                    style={{ width: 24, background: `hsl(${(light.hue / 255) * 360} 70% 55%)` }}
                  />
                </Group>
              </Group>
            ))
          )}
        </Stack>
      </Card>

      <Card withBorder padding="md" radius="md">
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
          {t('overview.audio')}
        </Text>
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
        </Group>
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
          {t('overview.playback')}
        </Text>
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
        </Group>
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
