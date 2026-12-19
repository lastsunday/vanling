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
import type { ActionSender } from '../../action';
import { RemoteHue, RemoteSlider } from '../RemoteSlider';
import type { SectionId } from '../../sections';
import type { View } from '../../manifest';
import {
  EFFECT_NAMES,
  EFFECT_STEADY,
  LIGHTING_CONTROL,
  LIGHT_MODES,
  ROLE_LAMP,
  ROLE_SCREEN,
  type DeviceState,
  type Glow,
  type Light,
} from '../../schemas';

const scopes = [
  ['off', 0],
  ['page', 1],
  ['all', 2],
] as const;

const modes = ['off', 'breath', 'solid'] as const;
type Mode = (typeof modes)[number];

type LampPatch = Partial<Omit<Light, 'mode'>> & { mode?: Mode };

export interface DisplaySectionProps {
  state: DeviceState;
  send: ActionSender;
  online?: boolean;
  views?: readonly View[];
}

function lampSlotsOf(state: DeviceState): number[] {
  return state.roles
    .map((role, instance) => (role === ROLE_LAMP ? instance : -1))
    .filter((instance) => instance >= 0);
}

export function BacklightSection({ state, send, online = true }: DisplaySectionProps) {
  const { t } = useTranslation();
  return (
    <Card withBorder padding="md" radius="md" className="panel media-section">
      <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
        {t('display.backlight')}
      </Text>
      <RemoteSlider
        label={t('display.level')}
        value={state.backlight}
        unit="%"
        disabled={!online}
        onCommit={(pct) => void send({ op: 'lighting', control: LIGHTING_CONTROL.backlight, pct })}
      />
      <Text size="xs" c="dimmed" mt="sm">
        {t('display.hint')}
      </Text>
      <Group justify="space-between" mt="md">
        <Stack gap={0}>
          <Text size="xs" c="dimmed" tt="uppercase">
            {t('display.page')}
          </Text>
          <Text size="sm" className="mono">
            {state.page.name || t('common.none')}
          </Text>
        </Stack>
      </Group>
    </Card>
  );
}

export function GlowSection({
  state,
  send,
  online = true,
}: DisplaySectionProps) {
  return <GlowCard glow={state.glow} send={send} disabled={!online} />;
}

function GlowCard({
  glow,
  send,
  disabled,
}: {
  glow: Glow;
  send: ActionSender;
  disabled: boolean;
}) {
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
    <Card withBorder padding="md" radius="md" className="panel media-section">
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
        disabled={disabled}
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
            disabled={disabled}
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
          disabled={disabled}
          onCommit={(period) => set({ period })}
        />
        <RemoteHue
          label={t('rgb.hue')}
          value={glow.hue}
          disabled={disabled}
          onCommit={(hue) => set({ hue })}
        />
        <RemoteSlider
          label={t('rgb.peak')}
          value={glow.peak}
          min={32}
          max={255}
          disabled={disabled}
          onCommit={(peak) => set({ peak })}
        />
      </Stack>
    </Card>
  );
}

export function LampsSection({ state, send, online = true }: DisplaySectionProps) {
  const { t } = useTranslation();
  const lampSlots = lampSlotsOf(state);
  if (lampSlots.length === 0) {
    return (
      <Card withBorder padding="md" radius="md" className="panel">
        <Text size="sm" c="dimmed">
          {t('rgb.absent')}
        </Text>
      </Card>
    );
  }
  return (
    <SimpleGrid cols={{ base: 1, sm: 2 }} spacing="md">
      {lampSlots.map((instance) => (
        <LampCard
          key={instance}
          instance={instance}
          light={state.lights[instance]}
          send={send}
          disabled={!online}
        />
      ))}
    </SimpleGrid>
  );
}

function LampCard({
  instance,
  light,
  send,
  disabled,
}: {
  instance: number;
  light: Light;
  send: ActionSender;
  disabled: boolean;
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
    <Card withBorder padding="md" radius="md" className="panel media-section">
      <Group justify="space-between" mb="xs">
        <Text size="sm" fw={500}>
          {t('rgb.lamp')} {instance + 1}
        </Text>
        <span
          className="color-chip"
          style={{ background: `hsl(${(light.hue / 255) * 360} 70% 55%)` }}
          aria-hidden
        />
      </Group>

      <SegmentedControl
        fullWidth
        size="xs"
        disabled={disabled}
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
                disabled={disabled}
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
          disabled={disabled}
          onCommit={(brightness) => set({ brightness })}
        />
        <RemoteHue
          label={t('rgb.hue')}
          value={light.hue}
          disabled={disabled}
          onCommit={(hue) => set({ hue })}
        />
        {mode === 'breath' ? (
          <RemoteSlider
            label={t('rgb.period')}
            value={light.period || 3000}
            min={500}
            max={5000}
            step={50}
            unit=" ms"
            disabled={disabled}
            onCommit={(period) => set({ period })}
          />
        ) : null}
      </Stack>
    </Card>
  );
}

export function ScreenSection({ state, send, online = true, views }: DisplaySectionProps) {
  const hasScreen = state.roles.includes(ROLE_SCREEN);
  const showBacklight = hasScreen && (!views || views.includes('display'));
  const showGlow = hasScreen && (!views || views.includes('rgb'));
  if (!showBacklight && !showGlow) {
    return null;
  }
  return (
    <Stack gap="md" className="media-section">
      {showBacklight ? (
        <BacklightSection state={state} send={send} online={online} />
      ) : null}
      {showGlow ? <GlowSection state={state} send={send} online={online} /> : null}
    </Stack>
  );
}

export function DisplaySectionContent({
  section,
  ...props
}: DisplaySectionProps & { section: SectionId }) {
  switch (section) {
    case 'display-screen':
      return <ScreenSection {...props} />;
    case 'display-lamps':
      return <LampsSection {...props} />;
    default:
      return null;
  }
}

/** Screen backlight, screen glow and lamp surfaces in one lazily loaded panel. */
export default function DisplayPanel({
  state,
  send,
  online = true,
}: DisplaySectionProps) {
  const { t } = useTranslation();
  const lampSlots = lampSlotsOf(state);
  const hasScreen = state.roles.includes(ROLE_SCREEN);

  return (
    <Stack gap="md">
      {hasScreen ? <BacklightSection state={state} send={send} online={online} /> : null}
      {hasScreen ? <GlowSection state={state} send={send} online={online} /> : null}
      {lampSlots.length > 0 ? <LampsSection state={state} send={send} online={online} /> : null}
      {!hasScreen && lampSlots.length === 0 ? (
        <Card withBorder padding="md" radius="md" className="panel">
          <Text size="sm" c="dimmed">
            {t('rgb.absent')}
          </Text>
        </Card>
      ) : null}
    </Stack>
  );
}
