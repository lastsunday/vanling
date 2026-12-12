import {
  Badge,
  Button,
  Card,
  Group,
  SegmentedControl,
  SimpleGrid,
  Stack,
  Text,
} from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { RemoteHue, RemoteSlider } from '../components/RemoteSlider';
import {
  EFFECT_NAMES,
  EFFECT_STEADY,
  LIGHT_MODES,
  ROLE_LAMP,
  ROLE_SCREEN,
  type Action,
  type DeviceState,
  type Glow,
  type Light,
} from '../schemas';

const scopes = [
  ['off', 0],
  ['page', 1],
  ['all', 2],
] as const;

const modes = ['off', 'breath', 'solid'] as const;
type Mode = (typeof modes)[number];

type LampPatch = Partial<Omit<Light, 'mode'>> & { mode?: Mode };

/** Both colour surfaces: the screen's glow and the lamp's own light. */
export function Rgb({
  state,
  send,
}: {
  state: DeviceState;
  send: (action: Action) => Promise<void>;
}) {
  const { t } = useTranslation();
  const lampSlots = state.roles
    .map((role, instance) => (role === ROLE_LAMP ? instance : -1))
    .filter((instance) => instance >= 0);

  return (
    <Stack gap="md">
      {state.roles.includes(ROLE_SCREEN) ? <GlowCard glow={state.glow} send={send} /> : null}
      {lampSlots.length > 0 ? (
        <SimpleGrid cols={{ base: 1, sm: 2 }} spacing="md">
          {lampSlots.map((instance) => (
            <LampCard
              key={instance}
              instance={instance}
              light={state.lights[instance]}
              send={send}
            />
          ))}
        </SimpleGrid>
      ) : null}
      {!state.roles.includes(ROLE_SCREEN) && lampSlots.length === 0 ? (
        <Card withBorder padding="md" radius="md">
          <Text size="sm" c="dimmed">
            {t('rgb.absent')}
          </Text>
        </Card>
      ) : null}
    </Stack>
  );
}

function GlowCard({ glow, send }: { glow: Glow; send: (action: Action) => Promise<void> }) {
  const { t } = useTranslation();
  const set = (patch: Partial<Glow>) => {
    const next = { ...glow, ...patch };
    void send({
      op: 'glow',
      scope: next.scope,
      pattern: next.pattern,
      period: next.period,
      hue: next.hue,
      peak: next.peak,
    });
  };

  return (
    <Card withBorder padding="md" radius="md">
      <Group justify="space-between" mb="xs">
        <Text size="xs" c="dimmed" tt="uppercase">
          {t('rgb.screen')}
        </Text>
        <Badge variant="light">{t(`lights.patterns.${EFFECT_NAMES[glow.pattern] ?? 'breath'}`)}</Badge>
      </Group>

      <Text size="xs" c="dimmed" mb={4}>
        {t('rgb.scope')}
      </Text>
      <SegmentedControl
        fullWidth
        size="xs"
        data={scopes.map(([name, value]) => ({
          label: t(`lights.scopes.${name}`),
          value: String(value),
        }))}
        value={String(glow.scope)}
        onChange={(value) => set({ scope: Number(value) })}
      />

      <Text size="xs" c="dimmed" mt="sm" mb={4}>
        {t('rgb.effect')}
      </Text>
      <Group gap={4}>
        {EFFECT_NAMES.map((name, code) => (
          <Button
            key={name}
            size="compact-xs"
            variant={glow.pattern === code ? 'filled' : 'light'}
            onClick={() => set({ pattern: code })}
          >
            {t(`lights.patterns.${name}`)}
          </Button>
        ))}
      </Group>

      <Stack gap="sm" mt="md">
        <RemoteSlider
          label={t('rgb.period')}
          value={glow.period}
          min={500}
          max={5000}
          step={50}
          unit=" ms"
          onCommit={(period) => set({ period })}
        />
        <RemoteHue label={t('rgb.hue')} value={glow.hue} onCommit={(hue) => set({ hue })} />
        <RemoteSlider
          label={t('rgb.peak')}
          value={glow.peak}
          min={32}
          max={255}
          onCommit={(peak) => set({ peak })}
        />
      </Stack>
    </Card>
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
  const mode: Mode = LIGHT_MODES[light.mode] ?? 'off';
  const set = (patch: LampPatch) => {
    const next = { ...light, ...patch };
    const target = patch.mode ?? mode;
    void send({
      op: 'lamp',
      instance,
      mode: target,
      brightness: next.brightness,
      hue: next.hue,
      period: next.period || 3000,
      // A breath needs an effect that actually moves; `Steady` is its own mode.
      effect: target === 'breath' && next.effect === EFFECT_STEADY ? 1 : next.effect,
    });
  };

  return (
    <Card withBorder padding="md" radius="md">
      <Group justify="space-between" mb="xs">
        <Text size="sm" fw={500}>
          {t('rgb.lamp')} {instance + 1}
        </Text>
        <span
          className="swatch"
          style={{
            width: 28,
            height: 28,
            borderRadius: 8,
            background: `hsl(${(light.hue / 255) * 360} 70% 55%)`,
          }}
        />
      </Group>

      <SegmentedControl
        fullWidth
        size="xs"
        data={modes.map((name) => ({ label: t(`lights.mode.${name}`), value: name }))}
        value={mode}
        onChange={(value) => set({ mode: value as Mode })}
      />

      {mode === 'breath' ? (
        <>
          <Text size="xs" c="dimmed" mt="sm" mb={4}>
            {t('rgb.effect')}
          </Text>
          <Group gap={4}>
            {EFFECT_NAMES.map((name, code) => (
              <Button
                key={name}
                size="compact-xs"
                variant={light.effect === code ? 'filled' : 'light'}
                onClick={() =>
                  set(code === EFFECT_STEADY ? { mode: 'solid', effect: code } : { mode: 'breath', effect: code })
                }
              >
                {t(`lights.patterns.${name}`)}
              </Button>
            ))}
          </Group>
        </>
      ) : null}

      <Stack gap="sm" mt="md">
        <RemoteSlider
          label={t('rgb.brightness')}
          value={light.brightness}
          min={0}
          max={255}
          onCommit={(brightness) => set({ brightness })}
        />
        <RemoteHue label={t('rgb.hue')} value={light.hue} onCommit={(hue) => set({ hue })} />
        {mode === 'breath' ? (
          <RemoteSlider
            label={t('rgb.period')}
            value={light.period || 3000}
            min={500}
            max={5000}
            step={50}
            unit=" ms"
            onCommit={(period) => set({ period })}
          />
        ) : null}
      </Stack>
    </Card>
  );
}
