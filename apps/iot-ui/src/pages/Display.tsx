import { Button, Card, Group, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../action';
import { RemoteSlider } from '../components/RemoteSlider';
import { LIGHTING_CONTROL, ROLE_SCREEN, type DeviceState } from '../schemas';

/** The glass: backlight only. Colour on a screen comes from the glow, not the lamp verbs. */
export function Display({
  state,
  send,
  goRgb,
}: {
  state: DeviceState;
  send: ActionSender;
  goRgb: () => void;
}) {
  const { t } = useTranslation();
  if (!state.roles.includes(ROLE_SCREEN)) {
    return (
      <Card withBorder padding="md" radius="md" className="panel">
        <Text size="sm" c="dimmed">
          {t('display.absent')}
        </Text>
      </Card>
    );
  }

  return (
    <Stack gap="md">
      <Card withBorder padding="md" radius="md" className="panel">
        <Text size="xs" c="dimmed" tt="uppercase" mb="xs">
          {t('display.backlight')}
        </Text>
        <RemoteSlider
          label={t('display.level')}
          value={state.backlight}
          unit="%"
          onCommit={(pct) => void send({ op: 'lighting', control: LIGHTING_CONTROL.backlight, pct })}
        />
        <Text size="xs" c="dimmed" mt="sm">
          {t('display.hint')}
        </Text>
      </Card>

      <Card withBorder padding="md" radius="md" className="panel">
        <Group justify="space-between">
          <Stack gap={0}>
            <Text size="xs" c="dimmed" tt="uppercase">
              {t('display.page')}
            </Text>
            <Text size="sm" className="mono">
              {state.page.name || t('common.none')}
            </Text>
          </Stack>
          <Button size="xs" variant="light" onClick={goRgb}>
            {t('display.toRgb')}
          </Button>
        </Group>
      </Card>
    </Stack>
  );
}
