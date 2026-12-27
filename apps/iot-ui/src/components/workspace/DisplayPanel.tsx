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
import { hsvColor, lampAction, screenLit, type LampPatch } from '../../deviceActions';
import { RemoteHue, RemoteSlider } from '../RemoteSlider';
import type { SectionId } from '../../sections';
import type { View } from '../../manifest';
import {
  EFFECT_NAMES,
  EFFECT_STEADY,
  LIGHTING_CONTROL,
  DISPLAY_POLICIES,
  LIGHT_MODES,
  ROLE_LAMP,
  ROLE_SCREEN,
  type DeviceState,
  type DisplayPolicyName,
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
      <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
        {t('display.backlight')}
      </Text>
      <RemoteSlider
        label={t('display.level')}
        value={state.backlight}
        unit="%"
        disabled={!online}
        onCommit={(pct) => send({ op: 'lighting', control: LIGHTING_CONTROL.backlight, pct })}
      />
      <Text size="xs" c="dimmed" mt="sm">
        {t('display.hint')}
      </Text>
    </Card>
  );
}

export function DisplayPolicySection({ state, send, online = true }: DisplaySectionProps) {
  const { t } = useTranslation();
  const display = state.display;
  if (!display) {
    return null;
  }
  const policy: DisplayPolicyName = DISPLAY_POLICIES[display.policy] ?? 'sync';
  return (
    <Card withBorder padding="md" radius="md" className="panel media-section display-policy">
      <Group justify="space-between" mb="xs">
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
          {t('display.policy')}
        </Text>
        <Badge size="xs" variant="light" color={display.panelPresent ? 'teal' : 'gray'}>
          {t(display.panelPresent ? 'display.panelPresent' : 'display.panelAbsent')}
        </Badge>
      </Group>
      <SegmentedControl
        fullWidth
        size="xs"
        disabled={!online}
        data={DISPLAY_POLICIES.map((name) => ({
          label: t(`display.policies.${name}`),
          value: name,
        }))}
        value={policy}
        onChange={(value) =>
          void send({ op: 'display', action: 'policy', policy: value as DisplayPolicyName })
        }
      />
      <Text size="xs" c="dimmed" mt="sm">
        {t('display.policyHint')}
      </Text>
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
      saturation: next.saturation,
      peak: next.peak,
    });
  };

  return (
    <Card withBorder padding="md" radius="md" className="panel media-section">
      <Group justify="space-between" mb="xs">
        <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow">
          {t('rgb.screen')}
        </Text>
        <Group gap="xs">
          <Badge variant="light">{t(`lights.patterns.${EFFECT_NAMES[glow.pattern] ?? 'breath'}`)}</Badge>
          <span
            className="color-chip"
            style={{ background: hsvColor(glow.hue, glow.saturation, glow.peak) }}
            aria-hidden
          />
        </Group>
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
          label={t('rgb.saturation')}
          value={glow.saturation}
          min={0}
          max={255}
          disabled={disabled}
          onCommit={(saturation) => set({ saturation })}
        />
        <RemoteSlider
          label={t('rgb.peak')}
          value={glow.peak}
          min={0}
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
    <SimpleGrid cols={lampSlots.length === 1 ? 1 : { base: 1, sm: 2 }} spacing="md">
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
  const set = (patch: LampPatch) =>
    send(lampAction(instance, light, patch));

  return (
    <Card withBorder padding="md" radius="md" className="panel media-section">
      <Group justify="space-between" mb="xs">
        <Text size="sm" fw={500}>
          {t('rgb.lamp')} {instance + 1}
        </Text>
        <span
          className="color-chip"
          style={{ background: hsvColor(light.hue, light.saturation, light.brightness) }}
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
          onCommit={(brightness) =>
            set(mode === 'off' ? { mode: 'solid', brightness } : { brightness })
          }
        />
        <RemoteHue
          label={t('rgb.hue')}
          value={light.hue}
          disabled={disabled}
          onCommit={(hue) => set({ hue })}
        />
        <RemoteSlider
          label={t('rgb.saturation')}
          value={light.saturation}
          min={0}
          max={255}
          disabled={disabled}
          onCommit={(saturation) => set({ saturation })}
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
  const showPolicy = Boolean(state.display) && (!views || views.includes('display'));
  const showBacklight = hasScreen && (!views || views.includes('display'));
  const showGlow = hasScreen && (!views || views.includes('rgb'));
  if (!showPolicy && !showBacklight && !showGlow) {
    return null;
  }
  return (
    <Stack gap="md" className="media-section">
      {showPolicy ? <DisplayPolicySection state={state} send={send} online={online} /> : null}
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
  const hasDisplay = Boolean(state.display);
  const lit = screenLit(state);
  const glowName = EFFECT_NAMES[state.glow.pattern] ?? 'breath';
  const lampsOn = lampSlots.filter(
    (instance) => (LIGHT_MODES[state.lights[instance].mode] ?? 'off') !== 'off',
  ).length;
  const policyName: DisplayPolicyName | null = state.display
    ? (DISPLAY_POLICIES[state.display.policy] ?? 'sync')
    : null;

  return (
    <Stack gap="md">
      {hasScreen || hasDisplay || lampSlots.length > 0 ? (
        <section className="panel display-summary">
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
            {t('display.summary')}
          </Text>
          <Group gap="xs" wrap="wrap">
            {hasScreen ? (
              <>
                <Badge size="xs" variant="light" color={lit ? 'teal' : 'gray'}>
                  {t(lit ? 'overview.lit' : 'overview.dark')}
                </Badge>
                <Badge size="xs" variant="light">
                  {t('display.backlight')} {state.backlight}%
                </Badge>
                <Badge size="xs" variant="light">
                  {t(`lights.patterns.${glowName}`)}
                </Badge>
                <span
                  className="color-chip"
                  style={{ background: hsvColor(state.glow.hue, state.glow.saturation, state.glow.peak) }}
                  aria-hidden
                />
              </>
            ) : null}
            {state.display && policyName ? (
              <>
                <Badge size="xs" variant="light">
                  {t(`display.policies.${policyName}`)}
                </Badge>
                <Badge
                  size="xs"
                  variant="light"
                  color={state.display.panelPresent ? 'teal' : 'gray'}
                >
                  {t(state.display.panelPresent ? 'display.panelPresent' : 'display.panelAbsent')}
                </Badge>
              </>
            ) : null}
            {lampSlots.length > 0 ? (
              <Badge size="xs" variant="light">
                {t('display.lampsSummary', { on: lampsOn, total: lampSlots.length })}
              </Badge>
            ) : null}
          </Group>
        </section>
      ) : null}

      {hasScreen || hasDisplay ? (
        <section className="display-group">
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
            {t('display.screenGroup')}
          </Text>
          <div className="display-screen-grid">
            {hasDisplay ? (
              <DisplayPolicySection state={state} send={send} online={online} />
            ) : null}
            {hasScreen ? (
              <>
                <BacklightSection state={state} send={send} online={online} />
                <GlowSection state={state} send={send} online={online} />
              </>
            ) : null}
          </div>
        </section>
      ) : null}

      {lampSlots.length > 0 ? (
        <section className="display-group">
          <Text size="xs" c="dimmed" tt="uppercase" className="eyebrow" mb="xs">
            {t('display.lampsGroup')}
          </Text>
          <LampsSection state={state} send={send} online={online} />
        </section>
      ) : null}

      {!hasScreen && !hasDisplay && lampSlots.length === 0 ? (
        <Card withBorder padding="md" radius="md" className="panel">
          <Text size="sm" c="dimmed">
            {t('rgb.absent')}
          </Text>
        </Card>
      ) : null}
    </Stack>
  );
}
