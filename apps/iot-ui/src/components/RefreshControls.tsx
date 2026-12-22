import { ActionIcon, Button, Group, Menu } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import {
  REFRESH_INTERVAL_OPTIONS,
  refreshInterval,
  refreshSessions,
  setRefreshInterval,
  useRefreshInterval,
} from '../refresh';
import { CheckIcon, ChevronDownIcon, RefreshIcon } from './Icons';

export function refreshIntervalLabel(ms: number, t: (key: string, options?: Record<string, unknown>) => string): string {
  if (ms <= 0) {
    return t('refresh.off');
  }
  return ms < 60_000
    ? t('refresh.seconds', { count: Math.round(ms / 1_000) })
    : t('refresh.minutes', { count: Math.round(ms / 60_000) });
}

/** Immediate full-state refresh plus the shared auto-refresh interval selector. */
export function RefreshControls({
  ids,
  disabled = false,
}: {
  ids: readonly string[];
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  const interval = useRefreshInterval();
  const label = refreshIntervalLabel(interval, t);
  const canRefresh = !disabled && ids.length > 0;

  return (
    <Group gap={2} wrap="nowrap" className="refresh-controls">
      <Button
        size="compact-xs"
        variant="subtle"
        color="gray"
        disabled={!canRefresh}
        leftSection={<RefreshIcon size={14} />}
        onClick={() => refreshSessions(ids)}
      >
        {t('refresh.now')}
      </Button>
      <Menu position="bottom-end" width={170} withinPortal>
        <Menu.Target>
          <ActionIcon
            size="sm"
            variant="subtle"
            color="gray"
            aria-label={t('refresh.active', { label })}
            title={t('refresh.active', { label })}
          >
            <ChevronDownIcon size={14} />
          </ActionIcon>
        </Menu.Target>
        <Menu.Dropdown>
          <Menu.Label>{t('refresh.auto')}</Menu.Label>
          {REFRESH_INTERVAL_OPTIONS.map((option) => {
            const optionLabel = refreshIntervalLabel(option, t);
            const active = option === refreshInterval();
            return (
              <Menu.Item
                key={option}
                leftSection={active ? <CheckIcon size={12} /> : <span className="menu-check-space" />}
                onClick={() => setRefreshInterval(option)}
              >
                {optionLabel}
              </Menu.Item>
            );
          })}
        </Menu.Dropdown>
      </Menu>
    </Group>
  );
}
