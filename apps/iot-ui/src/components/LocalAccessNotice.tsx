import { Alert, Button, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { LocalAccess } from '../localNetwork';

export function localAccessBlocked(permission: LocalAccess | null | undefined): boolean {
  return permission === 'prompt' || permission === 'denied';
}

/** Explains Local Network Access state and provides the user gesture that asks the browser. */
export function LocalAccessNotice({
  permission,
  onAuthorize,
  compact = false,
}: {
  permission: LocalAccess | null | undefined;
  onAuthorize: () => void;
  compact?: boolean;
}) {
  const { t } = useTranslation();
  if (permission === 'prompt') {
    return (
      <Alert
        color="yellow"
        title={compact ? undefined : t('permission.title')}
        p={compact ? 'xs' : undefined}
      >
        <Stack gap="xs" align="flex-start">
          <Text size={compact ? 'xs' : 'sm'}>{t('permission.prompt')}</Text>
          <Button size="xs" variant={compact ? 'light' : 'filled'} onClick={onAuthorize}>
            {t('permission.allow')}
          </Button>
        </Stack>
      </Alert>
    );
  }
  if (permission === 'denied') {
    return (
      <Alert
        color="red"
        title={compact ? undefined : t('permission.title')}
        p={compact ? 'xs' : undefined}
      >
        <Text size={compact ? 'xs' : 'sm'}>{t('permission.denied')}</Text>
      </Alert>
    );
  }
  if (permission === 'requesting') {
    return (
      <Alert
        color="blue"
        title={compact ? undefined : t('permission.title')}
        p={compact ? 'xs' : undefined}
      >
        <Text size={compact ? 'xs' : 'sm'}>{t('permission.requesting')}</Text>
      </Alert>
    );
  }
  return null;
}
