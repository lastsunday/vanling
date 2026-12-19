import { Badge, Group } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { BACKED, ROLE_LAMP, ROLE_SCREEN, type DeviceState } from '../schemas';

const CAPS = [
  ['motion', BACKED.motion],
  ['audio', BACKED.audio],
  ['playback', BACKED.playback],
  ['camera', BACKED.camera],
  ['network', BACKED.network],
  ['recording', BACKED.recording],
] as const;

/** Role and backed-capability badges shared by cards, facts and overviews. */
export function DeviceCapabilities({
  state,
  compact = false,
}: {
  state: DeviceState;
  compact?: boolean;
}) {
  const { t } = useTranslation();
  return (
    <Group gap={compact ? 3 : 4} className={compact ? 'device-capabilities compact' : 'device-capabilities'}>
      {state.roles.includes(ROLE_SCREEN) ? (
        <Badge size="xs" variant="light">
          {t('overview.roles.screen')}
        </Badge>
      ) : null}
      {state.roles.includes(ROLE_LAMP) ? (
        <Badge size="xs" variant="light">
          {t('overview.roles.lamp')}
        </Badge>
      ) : null}
      {CAPS.filter(([, bit]) => (state.backed & bit) !== 0).map(([name]) => (
        <Badge key={name} size="xs" variant="light">
          {t(`overview.caps.${name}`)}
        </Badge>
      ))}
    </Group>
  );
}
