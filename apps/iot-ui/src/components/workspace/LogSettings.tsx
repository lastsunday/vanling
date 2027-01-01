import { useEffect, useState } from 'react';
import { Button, Card, Group, NumberInput, Stack, Switch, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../../action';
import type { DeviceState } from '../../schemas';

const FLUSH_MIN = 5;
const FLUSH_MAX = 600;
const SEGMENT_MIN = 64;
const SEGMENT_MAX = 4096;
const TOTAL_MIN = 256;
const TOTAL_MAX = 16384;
const RETENTION_MIN = 1;
const RETENTION_MAX = 365;

function intOf(value: number | string): number | null {
  const number = typeof value === 'number' ? value : Number(value);
  return Number.isInteger(number) ? number : null;
}

function inRange(value: number | null, min: number, max: number): value is number {
  return value !== null && value >= min && value <= max;
}

/** Persisted system log interval/size/retention settings; ranges mirror the firmware model. */
export function LogSettings({
  state,
  send,
  online = true,
  compact = false,
}: {
  state: DeviceState;
  send: ActionSender;
  online?: boolean;
  compact?: boolean;
}) {
  const { t } = useTranslation();
  const [enabled, setEnabled] = useState(state.log_enabled);
  const [flush, setFlush] = useState<number | string>(state.log_flush_secs);
  const [segment, setSegment] = useState<number | string>(
    Math.round(state.log_segment_bytes / 1024),
  );
  const [total, setTotal] = useState<number | string>(
    Math.round(state.log_total_bytes / 1024),
  );
  const [retention, setRetention] = useState<number | string>(
    state.log_retention_days,
  );

  useEffect(() => {
    setEnabled(state.log_enabled);
    setFlush(state.log_flush_secs);
    setSegment(Math.round(state.log_segment_bytes / 1024));
    setTotal(Math.round(state.log_total_bytes / 1024));
    setRetention(state.log_retention_days);
  }, [
    state.log_enabled,
    state.log_flush_secs,
    state.log_segment_bytes,
    state.log_total_bytes,
    state.log_retention_days,
  ]);

  const flushValue = intOf(flush);
  const segmentValue = intOf(segment);
  const totalValue = intOf(total);
  const retentionValue = intOf(retention);
  const valid =
    inRange(flushValue, FLUSH_MIN, FLUSH_MAX) &&
    inRange(segmentValue, SEGMENT_MIN, SEGMENT_MAX) &&
    inRange(totalValue, TOTAL_MIN, TOTAL_MAX) &&
    inRange(retentionValue, RETENTION_MIN, RETENTION_MAX) &&
    segmentValue !== null &&
    totalValue !== null &&
    totalValue >= segmentValue;

  const save = () => {
    if (!valid) {
      return;
    }
    void send({
      op: 'log-config',
      enabled,
      flush_secs: flushValue,
      segment_bytes: segmentValue * 1024,
      total_bytes: totalValue * 1024,
      retention_days: retentionValue,
    });
  };

  return (
    <Card
      withBorder
      padding={compact ? 'sm' : 'md'}
      radius="md"
      className="files-log-settings"
    >
      <Stack gap="xs">
        <div>
          <Text fw={600} size="sm">
            {t('files.logTitle')}
          </Text>
          <Text size="xs" c="dimmed">
            {t('files.logHint')}
          </Text>
        </div>
        <Switch
          size="sm"
          checked={enabled}
          disabled={!online}
          label={t('files.logEnabled')}
          description={t('files.logEnabledHint')}
          onChange={(event) => setEnabled(event.currentTarget.checked)}
        />
        <div className="files-log-grid">
          <NumberInput
            size="xs"
            label={t('files.logFlush')}
            min={FLUSH_MIN}
            max={FLUSH_MAX}
            step={5}
            allowDecimal={false}
            value={flush}
            onChange={setFlush}
            disabled={!online}
          />
          <NumberInput
            size="xs"
            label={t('files.logSegment')}
            min={SEGMENT_MIN}
            max={SEGMENT_MAX}
            step={64}
            allowDecimal={false}
            value={segment}
            onChange={setSegment}
            disabled={!online}
          />
          <NumberInput
            size="xs"
            label={t('files.logTotal')}
            min={TOTAL_MIN}
            max={TOTAL_MAX}
            step={256}
            allowDecimal={false}
            value={total}
            onChange={setTotal}
            disabled={!online}
          />
          <NumberInput
            size="xs"
            label={t('files.logRetention')}
            min={RETENTION_MIN}
            max={RETENTION_MAX}
            step={1}
            allowDecimal={false}
            value={retention}
            onChange={setRetention}
            disabled={!online}
          />
        </div>
        <Group justify="space-between" align="center" gap="sm">
          <div>
            {!online ? (
              <Text size="xs" c="red">
                {t('files.logOffline')}
              </Text>
            ) : !valid ? (
              <Text size="xs" c="red">
                {t('files.logInvalid')}
              </Text>
            ) : null}
          </div>
          <Button
            size="compact-xs"
            variant="light"
            disabled={!online || !valid}
            onClick={save}
          >
            {t('files.logSave')}
          </Button>
        </Group>
      </Stack>
    </Card>
  );
}
