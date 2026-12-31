import { useEffect, useState } from 'react';
import { Button, Checkbox, Group, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import { capabilityAvailability, capabilityStateKey } from '../capabilities';
import type { ActionSender } from '../action';
import type { Action, DeviceState, EnvSensor } from '../schemas';

type Send = ActionSender;

const TIMEZONE_MINUTES = Array.from(
  { length: (840 - -720) / 15 + 1 },
  (_, index) => -720 + index * 15,
);

function offsetLabel(minutes: number): string {
  const sign = minutes < 0 ? '-' : '+';
  const magnitude = Math.abs(minutes);
  const hours = String(Math.trunc(magnitude / 60)).padStart(2, '0');
  const rest = String(magnitude % 60).padStart(2, '0');
  return `UTC${sign}${hours}:${rest}`;
}

function localInput(state: DeviceState): string {
  if (state.clock_availability !== 3) return '';
  const pad = (value: number) => String(value).padStart(2, '0');
  return `${state.clock_year}-${pad(state.clock_month)}-${pad(state.clock_date)}T${pad(
    state.clock_hour,
  )}:${pad(state.clock_minute)}:${pad(state.clock_second)}`;
}

function formatClock(state: DeviceState): string {
  if (state.clock_availability !== 3) return '—';
  const pad = (value: number) => String(value).padStart(2, '0');
  return `${state.clock_year}-${pad(state.clock_month)}-${pad(state.clock_date)} ${pad(
    state.clock_hour,
  )}:${pad(state.clock_minute)}:${pad(state.clock_second)}`;
}

function availabilityColor(code: number): string {
  if (code === 3) return 'teal';
  if (code === 2) return 'orange';
  return 'dimmed';
}

const SENSOR_BMP180 = 0;
const SENSOR_DHT12 = 1;
const SENSOR_PCF8591 = 3;
const SENSOR_ABSENT = 0;
const SENSOR_READY = 1;
const SENSOR_INVALID = 2;

interface Slot {
  kind: number;
  address: number;
}

const TEMPERATURE_SLOTS: readonly Slot[] = [
  { kind: SENSOR_BMP180, address: 0x77 },
  { kind: SENSOR_BMP180, address: 0x76 },
  { kind: SENSOR_DHT12, address: 0x5c },
];
const HUMIDITY_SLOTS: readonly Slot[] = [{ kind: SENSOR_DHT12, address: 0x5c }];
const PRESSURE_SLOTS: readonly Slot[] = [
  { kind: SENSOR_BMP180, address: 0x77 },
  { kind: SENSOR_BMP180, address: 0x76 },
];
const ADC_SLOTS: readonly Slot[] = Array.from({ length: 8 }, (_, index) => ({
  kind: SENSOR_PCF8591,
  address: 0x48 + index,
}));

function tenths(value: number): string {
  const sign = value < 0 ? '-' : '';
  const magnitude = Math.abs(value);
  return `${sign}${Math.trunc(magnitude / 10)}.${magnitude % 10}`;
}

function sourceLabel(entry: EnvSensor): string {
  const name =
    entry.kind === SENSOR_BMP180
      ? 'BMP180'
      : entry.kind === SENSOR_DHT12
        ? 'DHT12'
        : entry.kind === SENSOR_PCF8591
          ? 'PCF8591'
          : 'SENSOR';
  return `${name} 0x${entry.address.toString(16).toUpperCase().padStart(2, '0')}`;
}

interface SensorRow {
  key: string;
  source: string;
  text: string;
  ready: boolean;
}

function slotKey(slot: Slot): string {
  return `${slot.kind}:${slot.address}`;
}

function slotSource(slot: Slot): string {
  return sourceLabel({ kind: slot.kind, address: slot.address, state: SENSOR_ABSENT });
}

function readingText(entry: EnvSensor, reading: (entry: EnvSensor) => number | undefined): string | undefined {
  if (entry.state !== SENSOR_READY) return undefined;
  const value = reading(entry);
  return value === undefined ? undefined : String(value);
}

export function EnvironmentPanel({ state }: { state: DeviceState }) {
  const { t } = useTranslation();
  const [showMissing, setShowMissing] = useState(false);
  const availability = capabilityAvailability(state, 'environment');
  const status = capabilityStateKey(state, 'environment');
  const entryFor = (slot: Slot): EnvSensor | undefined =>
    state.env_sensors.find((entry) => entry.kind === slot.kind && entry.address === slot.address);

  const stateText = (entry: EnvSensor): string => {
    if (entry.kind === SENSOR_PCF8591 && entry.state === SENSOR_READY) {
      return t('overview.sensors.pcfUnconfigured');
    }
    if (entry.state === SENSOR_ABSENT) return t('overview.sensorState.noHardware');
    if (entry.state === SENSOR_INVALID) return t('overview.sensorState.invalid');
    return t('overview.sensorState.noData');
  };

  const rowsFor = (
    slots: readonly Slot[],
    reading: (entry: EnvSensor) => number | undefined,
    format: (value: number) => string,
  ): SensorRow[] => {
    const rows: SensorRow[] = [];
    for (const slot of slots) {
      const entry = entryFor(slot);
      const absent = entry === undefined || entry.state === SENSOR_ABSENT;
      if (absent && !showMissing) continue;
      if (absent) {
        rows.push({
          key: slotKey(slot),
          source: slotSource(slot),
          text: t('overview.sensors.slotNoHardware'),
          ready: false,
        });
        continue;
      }
      const raw = readingText(entry, reading);
      rows.push({
        key: slotKey(slot),
        source: sourceLabel(entry),
        text:
          raw !== undefined && entry.state === SENSOR_READY
            ? format(Number(raw))
            : stateText(entry),
        ready: raw !== undefined && entry.state === SENSOR_READY,
      });
    }
    return rows;
  };

  const adcRows = (): SensorRow[] => {
    const rows: SensorRow[] = [];
    for (const slot of ADC_SLOTS) {
      const entry = entryFor(slot);
      const absent = entry === undefined || entry.state === SENSOR_ABSENT;
      if (absent && !showMissing) continue;
      rows.push({
        key: slotKey(slot),
        source: slotSource(slot),
        text: absent ? t('overview.sensors.slotNoHardware') : stateText(entry),
        ready: false,
      });
    }
    return rows;
  };

  const groups = [
    {
      key: 'temperature',
      label: t('overview.sensors.temperature'),
      rows: rowsFor(
        TEMPERATURE_SLOTS,
        (entry) => entry.temperature_c10,
        (value) => `${tenths(value)} °C`,
      ),
    },
    {
      key: 'humidity',
      label: t('overview.sensors.humidity'),
      rows: rowsFor(
        HUMIDITY_SLOTS,
        (entry) => entry.humidity_rh_x10,
        (value) => `${tenths(value)} %`,
      ),
    },
    {
      key: 'pressure',
      label: t('overview.sensors.pressure'),
      rows: rowsFor(
        PRESSURE_SLOTS,
        (entry) => entry.pressure_pa,
        (value) => `${tenths(Math.trunc(value / 10))} hPa`,
      ),
    },
    {
      key: 'adc',
      label: t('overview.sensors.adc'),
      rows: adcRows(),
    },
  ];
  const visibleGroups = showMissing ? groups : groups.filter((group) => group.rows.length > 0);

  return (
    <Stack gap="xs">
      <Text size="sm">{t('overview.sensors.environment')}</Text>
      <Checkbox
        size="xs"
        label={t('overview.sensors.showMissing')}
        checked={showMissing}
        onChange={(event) => setShowMissing(event.currentTarget.checked)}
      />
      {visibleGroups.length === 0 ? (
        <Text size="xs" c={availabilityColor(availability)}>
          {status ? t(status) : t('overview.sensorState.noHardware')}
        </Text>
      ) : (
        visibleGroups.map((group) => (
          <Stack key={group.key} gap={2}>
            <Text size="xs" c="dimmed" fw={600}>
              {group.label}
            </Text>
            {group.rows.map((row) => (
              <Group key={row.key} justify="space-between" gap="xs" wrap="nowrap">
                <Text size="xs" className="mono">
                  {row.source}
                </Text>
                <Text size="xs" c={row.ready ? undefined : 'orange'} className="mono">
                  {row.text}
                </Text>
              </Group>
            ))}
          </Stack>
        ))
      )}
    </Stack>
  );
}

function calendarDayValid(year: number, month: number, date: number): boolean {
  if (!Number.isInteger(year) || year < 2000 || year >= 2200) return false;
  if (!Number.isInteger(month) || month < 1 || month > 12) return false;
  const days =
    month === 2
      ? (year % 4 === 0 && year % 100 !== 0) || year % 400 === 0
        ? 29
        : 28
      : [4, 6, 9, 11].includes(month)
        ? 30
        : 31;
  return Number.isInteger(date) && date >= 1 && date <= days;
}

function clockWriteKey(code: number): string | null {
  if (code === 1) return 'overview.sensors.clockWrite.saving';
  if (code === 2) return 'overview.sensors.clockWrite.confirmed';
  if (code === 3) return 'overview.sensors.clockWrite.failed';
  return null;
}

const SNTP_PRESETS = [
  'pool.ntp.org',
  'ntp.aliyun.com',
  'time.cloudflare.com',
  'time.google.com',
] as const;

function sntpSyncKey(code: number): string | null {
  if (code === 1) return 'overview.sensors.syncing';
  if (code === 2) return 'overview.sensors.synced';
  if (code === 3) return 'overview.sensors.syncFailed';
  return null;
}

function normalizeSntpServer(input: string): string | null {
  const server = input.trim().toLowerCase();
  if (!server || server.length > 63) return null;
  if (/^[0-9.]+$/.test(server)) {
    const parts = server.split('.');
    if (
      parts.length !== 4 ||
      !parts.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255)
    ) {
      return null;
    }
    return server;
  }
  const labels = server.split('.');
  if (
    labels.some((label) => !/^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?$/.test(label))
  ) {
    return null;
  }
  return server;
}

export function ClockPanel({ state, send }: { state: DeviceState; send: Send }) {
  const { t } = useTranslation();
  const live = localInput(state);
  const [value, setValue] = useState(live);
  const [dirty, setDirty] = useState(false);
  const [feedback, setFeedback] = useState<string | null>(null);
  const [zoneDraft, setZoneDraft] = useState<string | null>(null);
  const [zoneFeedback, setZoneFeedback] = useState<string | null>(null);
  const [customServer, setCustomServer] = useState(
    !SNTP_PRESETS.includes(state.sntp_server as (typeof SNTP_PRESETS)[number]),
  );
  const [serverDraft, setServerDraft] = useState(state.sntp_server);
  const [serverFeedback, setServerFeedback] = useState<string | null>(null);
  const [syncFeedback, setSyncFeedback] = useState<string | null>(null);
  const availability = capabilityAvailability(state, 'clock');
  const status = capabilityStateKey(state, 'clock');
  const zoneValue = zoneDraft ?? String(state.timezone_minutes);
  const writeStatus = clockWriteKey(state.clock_write);
  const syncStatus = sntpSyncKey(state.sntp_sync);
  const showCustomServer =
    customServer ||
    !SNTP_PRESETS.includes(state.sntp_server as (typeof SNTP_PRESETS)[number]);
  useEffect(() => {
    if (!dirty) setValue(live);
  }, [dirty, live]);
  useEffect(() => {
    if (zoneDraft !== null && Number(zoneDraft) === state.timezone_minutes) {
      setZoneDraft(null);
    }
  }, [state.timezone_minutes, zoneDraft]);
  useEffect(() => {
    if (!customServer) setServerDraft(state.sntp_server);
  }, [customServer, state.sntp_server]);
  useEffect(() => {
    if (state.sntp_sync !== 0) setSyncFeedback(null);
  }, [state.sntp_sync]);
  const setNow = () => {
    // Convert the browser instant into the device's fixed local offset.
    const now = new Date(Date.now() + state.timezone_minutes * 60_000);
    const pad = (part: number) => String(part).padStart(2, '0');
    setDirty(true);
    setValue(
      `${now.getUTCFullYear()}-${pad(now.getUTCMonth() + 1)}-${pad(now.getUTCDate())}T${pad(
        now.getUTCHours(),
      )}:${pad(now.getUTCMinutes())}:${pad(now.getUTCSeconds())}`,
    );
  };
  const save = () => {
    const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2}))?$/.exec(value);
    if (!match) {
      setFeedback(t('overview.sensors.invalidTime'));
      return;
    }
    const [, year, month, date, hour, minute, second = '0'] = match;
    const values = {
      year: Number(year),
      month: Number(month),
      date: Number(date),
      hour: Number(hour),
      minute: Number(minute),
      second: Number(second),
    };
    if (
      !calendarDayValid(values.year, values.month, values.date) ||
      values.hour > 23 ||
      values.minute > 59 ||
      values.second > 59
    ) {
      setFeedback(t('overview.sensors.invalidTime'));
      return;
    }
    const action: Action = { op: 'clock', ...values };
    setFeedback(send(action) === false ? t('deviceFeedback.offline') : t('overview.sensors.sent'));
  };
  const saveZone = () => {
    const minutes = Number(zoneValue);
    const action: Action = { op: 'timezone', minutes };
    const sent = send(action) !== false;
    setZoneFeedback(
      sent ? t('overview.sensors.timezoneSent') : t('deviceFeedback.offline'),
    );
  };
  const chooseServer = (value: string) => {
    if (value === '__custom') {
      setCustomServer(true);
      setServerDraft(state.sntp_server);
      setServerFeedback(null);
      return;
    }
    setCustomServer(false);
    const sent = send({ op: 'sntp', server: value }) !== false;
    setServerFeedback(
      sent ? t('overview.sensors.serverSent') : t('deviceFeedback.offline'),
    );
  };
  const saveServer = () => {
    const normalized = normalizeSntpServer(serverDraft);
    if (!normalized) {
      setServerFeedback(t('overview.sensors.serverInvalid'));
      return;
    }
    const sent = send({ op: 'sntp', server: normalized }) !== false;
    if (!sent) {
      setServerFeedback(t('deviceFeedback.offline'));
      return;
    }
    if (SNTP_PRESETS.includes(normalized as (typeof SNTP_PRESETS)[number])) {
      setCustomServer(false);
    } else {
      setServerDraft(normalized);
    }
    setServerFeedback(t('overview.sensors.serverSent'));
  };
  const syncNow = () => {
    const sent = send({ op: 'sntp-sync' }) !== false;
    setSyncFeedback(
      sent ? t('overview.sensors.syncRequested') : t('deviceFeedback.offline'),
    );
  };
  return (
    <Stack gap="xs">
      <Text size="sm">{t('overview.sensors.clock')}</Text>
      <Text size="xs" className="mono" c={availabilityColor(availability)}>
        {formatClock(state)} · {offsetLabel(state.timezone_minutes)} ·{' '}
        {status ? t(status) : t('overview.sensorState.noHardware')}
      </Text>
      {writeStatus ? (
        <Text size="xs" c={state.clock_write === 3 ? 'red' : 'dimmed'}>
          {t(writeStatus)}
        </Text>
      ) : null}
      {availability > 0 ? (
        <>
          <Group gap="xs" align="end" wrap="wrap">
            <label>
              <Text component="span" size="xs" c="dimmed" display="block">
                {t('overview.sensors.timezone')}
              </Text>
              <select
                aria-label={t('overview.sensors.timezone')}
                value={zoneValue}
                onChange={(event) => setZoneDraft(event.currentTarget.value)}
              >
                {TIMEZONE_MINUTES.map((minutes) => (
                  <option key={minutes} value={String(minutes)}>
                    {offsetLabel(minutes)}
                  </option>
                ))}
              </select>
            </label>
            <Button size="compact-xs" variant="light" onClick={saveZone}>
              {t('overview.sensors.saveTimezone')}
            </Button>
          </Group>
          {zoneFeedback ? (
            <Text size="xs" c="dimmed">
              {zoneFeedback}
            </Text>
          ) : null}
          <Group gap="xs" align="end" wrap="wrap">
            <input
              type="datetime-local"
              step={1}
              value={value}
              aria-label={t('overview.sensors.clock')}
              onChange={(event) => {
                setDirty(true);
                setValue(event.currentTarget.value);
              }}
            />
            <Button size="compact-xs" variant="light" onClick={setNow}>
              {t('overview.sensors.now')}
            </Button>
            <Button size="compact-xs" onClick={save} disabled={availability === 1}>
              {t('overview.sensors.save')}
            </Button>
          </Group>
          {availability === 1 ? (
            <Text size="xs" c="dimmed">
              {t('overview.sensors.noRtcHint')}
            </Text>
          ) : null}
          {feedback ? (
            <Text size="xs" c="dimmed">
              {feedback}
            </Text>
          ) : null}
        </>
      ) : null}
      <Group gap="xs" align="end" wrap="wrap">
        <label>
          <Text component="span" size="xs" c="dimmed" display="block">
            {t('overview.sensors.sntpServer')}
          </Text>
          <select
            aria-label={t('overview.sensors.sntpServer')}
            value={showCustomServer ? '__custom' : state.sntp_server}
            onChange={(event) => chooseServer(event.currentTarget.value)}
          >
            {SNTP_PRESETS.map((preset) => (
              <option key={preset} value={preset}>
                {preset}
              </option>
            ))}
            <option value="__custom">{t('overview.sensors.customOption')}</option>
          </select>
        </label>
        <Button size="compact-xs" variant="light" onClick={syncNow}>
          {t('overview.sensors.syncNow')}
        </Button>
      </Group>
      {showCustomServer ? (
        <Group gap="xs" align="end" wrap="wrap">
          <input
            type="text"
            aria-label={t('overview.sensors.customServer')}
            placeholder={t('overview.sensors.customServer')}
            value={serverDraft}
            onChange={(event) => {
              setCustomServer(true);
              setServerDraft(event.currentTarget.value);
            }}
          />
          <Button size="compact-xs" variant="light" onClick={saveServer}>
            {t('overview.sensors.saveServer')}
          </Button>
        </Group>
      ) : null}
      {serverFeedback ? (
        <Text size="xs" c="dimmed">
          {serverFeedback}
        </Text>
      ) : null}
      {syncStatus ? (
        <Text size="xs" c={state.sntp_sync === 3 ? 'red' : 'dimmed'}>
          {t(syncStatus)}
        </Text>
      ) : null}
      {syncFeedback ? (
        <Text size="xs" c="dimmed">
          {syncFeedback}
        </Text>
      ) : null}
    </Stack>
  );
}
