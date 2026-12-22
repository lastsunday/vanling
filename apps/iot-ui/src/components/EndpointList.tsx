import { Badge, Button, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { CopyValueButton } from './CopyValueButton';

/** Shared device endpoint rows used by system info and the edit modal. */
export function EndpointList({
  addresses,
  onRemove,
}: {
  addresses: readonly string[];
  onRemove?: (endpoint: string) => void;
}) {
  const { t } = useTranslation();
  if (addresses.length === 0) {
    return (
      <Text size="xs" c="dimmed">
        —
      </Text>
    );
  }
  return (
    <div className="modal-endpoint-list">
      {addresses.map((endpoint, index) => (
        <div key={endpoint} className="modal-endpoint-row">
          {index === 0 ? (
            <Badge size="xs" variant="light" color="teal" className="endpoint-primary">
              {t('device.primaryEndpoint')}
            </Badge>
          ) : null}
          <span className="mono modal-endpoint-value" title={endpoint}>
            {endpoint}
          </span>
          <CopyValueButton
            value={endpoint}
            copyLabel={t('common.copy')}
            copiedLabel={t('common.copied')}
            failedLabel={t('common.copyFailed')}
          />
          {onRemove && addresses.length > 1 ? (
            <Button
              size="compact-xs"
              variant="subtle"
              color="red"
              aria-label={`${t('device.removeEndpoint')} ${endpoint}`}
              onClick={() => onRemove(endpoint)}
            >
              {t('device.removeEndpoint')}
            </Button>
          ) : null}
        </div>
      ))}
    </div>
  );
}
