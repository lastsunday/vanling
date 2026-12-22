import { Badge, Group } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { capabilitiesOf, capabilityLabelKey } from '../capabilities';
import type { DeviceState } from '../schemas';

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
      {capabilitiesOf(state).map((id) => (
        <Badge key={id} size="xs" variant="light">
          {t(capabilityLabelKey(id))}
        </Badge>
      ))}
    </Group>
  );
}
