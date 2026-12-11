import { useState } from 'react';
import {
  Badge,
  Button,
  Card,
  Group,
  SegmentedControl,
  SimpleGrid,
  Slider,
  Stack,
  Text,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import {
  LIGHTING_CONTROL,
  LIGHT_MODES,
  type Action,
  type DeviceState,
  type Light,
  type LightAction,
} from '../schemas';

const patterns = [
  ['breath', LIGHTING_CONTROL.breath],
  ['steady', LIGHTING_CONTROL.steady],
  ['cycle', LIGHTING_CONTROL.cycle],
  ['aurora', LIGHTING_CONTROL.aurora],
  ['candle', LIGHTING_CONTROL.candle],
  ['pulse', LIGHTING_CONTROL.pulse],
  ['heartbeat', LIGHTING_CONTROL.heartbeat],
  ['lightning', LIGHTING_CONTROL.lightning],
  ['sparkle', LIGHTING_CONTROL.sparkle],
  ['strobe', LIGHTING_CONTROL.strobe],
  ['police', LIGHTING_CONTROL.police],
  ['sos', LIGHTING_CONTROL.sos],
] as const;

const scopes = [
  ['off', LIGHTING_CONTROL.glowOff, 0],
  ['page', LIGHTING_CONTROL.glowPage, 1],
  ['all', LIGHTING_CONTROL.glowAll, 2],
] as const;

export function Lights({
  state,
  send,
}: {
  state: DeviceState;
  send: (action: Action) => Promise<void>;
}) {
  const { t } = useTranslation();
  const tap = (control: number, pct = 0) => void send({ op: 'lighting', control, pct });

  return (
    <Stack gap="md">
      <SimpleGrid cols={{ base: 1, sm: 2 }} spacing="md">
        <Card withBorder padding="md" radius="md">
          <Text size="xs" c="dimmed" tt="uppercase" mb="sm">
            {t('lights.backlight')}
          </Text>
          <RemoteSlider
            label={t('lights.backlight')}
            value={state.backlight}
            onChangeEnd={(pct) => tap(LIGHTING_CONTROL.backlight, pct)}
          />
        </Card>

        <Card withBorder padding="md" radius="md">
          <Text size="xs" c="dimmed" tt="uppercase" mb="sm">
            {t('lights.glow')}
          </Text>
          <Text size="xs" c="dimmed" mb={4}>
            {t('lights.glowScope')}
          </Text>
          <SegmentedControl
            fullWidth
            size="xs"
            data={scopes.map(([name, , value]) => ({
              label: t(`lights.scopes.${name}`),
              value: String(value),
            }))}
            value={String(state.glow)}
            onChange={(value) => {
              const scope = scopes.find(([, , index]) => index === Number(value));
              if (scope) {
                tap(scope[1]);
              }
            }}
          />
          <Text size="xs" c="dimmed" mt="sm" mb={4}>
            {t('lights.pattern')}
          </Text>
          <Group gap={4}>
            {patterns.map(([name, control]) => (
              <Button key={name} size="compact-xs" variant="light" onClick={() => tap(control)}>
                {t(`lights.patterns.${name}`)}
              </Button>
            ))}
          </Group>
        </Card>
      </SimpleGrid>

      <SimpleGrid cols={{ base: 1, sm: 2 }} spacing="md">
        {state.lights.map((light, instance) => (
          <LampCard key={instance} instance={instance} light={light} send={send} />
        ))}
      </SimpleGrid>
    </Stack>
  );
}

function LampCard({
  instance,
  light,
  send,
}: {
  instance: number;
  light: Light;
  send: (action: Action) => Promise<void>;
}) {
  const { t } = useTranslation();
  const act = (action: LightAction) => void send({ op: 'light', instance, action });

  return (
    <Card withBorder padding="md" radius="md">
      <Group justify="space-between" mb="xs">
        <Text size="sm" fw={500}>
          {t('lights.lamp')} {instance + 1}
        </Text>
        <Group gap="xs">
          <Badge variant="light">{t(`lights.mode.${LIGHT_MODES[light.mode] ?? 'off'}`)}</Badge>
          <span
            className="swatch"
            style={{ width: 28, background: `hsl(${(light.hue / 255) * 360} 70% 55%)` }}
          />
        </Group>
      </Group>
      <Text size="xs" c="dimmed" mb="sm">
        {light.brightness}
      </Text>
      <Group gap={4}>
        <Button size="compact-xs" variant="light" onClick={() => act('toggle')}>
          {t('lights.toggle')}
        </Button>
        <Button size="compact-xs" variant="light" onClick={() => act('cycle')}>
          {t('lights.cycle')}
        </Button>
        <Button size="compact-xs" variant="light" onClick={() => act('brightness_down')}>
          {t('lights.brightDown')}
        </Button>
        <Button size="compact-xs" variant="light" onClick={() => act('brightness_up')}>
          {t('lights.brightUp')}
        </Button>
        <Button size="compact-xs" variant="light" onClick={() => act('prev_color')}>
          {t('lights.colorPrev')}
        </Button>
        <Button size="compact-xs" variant="light" onClick={() => act('next_color')}>
          {t('lights.colorNext')}
        </Button>
        <Button size="compact-xs" variant="light" onClick={() => act('step')}>
          {t('lights.step')}
        </Button>
        <Button size="compact-xs" variant="light" onClick={() => act('next_effect')}>
          {t('lights.effectNext')}
        </Button>
      </Group>
    </Card>
  );
}

function RemoteSlider({
  label,
  value,
  onChangeEnd,
}: {
  label: string;
  value: number;
  onChangeEnd: (value: number) => void;
}) {
  const [local, setLocal] = useState(value);

  return (
    <Stack gap={2}>
      <Group justify="space-between">
        <Text size="xs" c="dimmed">
          {label}
        </Text>
        <Text size="xs" className="mono">
          {local}
        </Text>
      </Group>
      <Slider size="sm" value={local} onChange={setLocal} onChangeEnd={onChangeEnd} min={0} max={100} />
    </Stack>
  );
}
