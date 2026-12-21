import { useEffect, useRef, useState } from 'react';
import { Group, HueSlider, Slider, Stack, Text } from '@mantine/core';

type CommitResult = void | boolean | Promise<void | boolean>;

function settle(
  result: CommitResult,
  onDone: (failed: boolean) => void,
): void {
  if (result === undefined) {
    onDone(false);
    return;
  }
  Promise.resolve(result).then(
    (ok) => onDone(ok === false),
    () => onDone(true),
  );
}

/** A slider the device owns: it follows polls until the finger takes it. */
export function RemoteSlider({
  label,
  value,
  min = 0,
  max = 100,
  step = 1,
  unit = '',
  disabled = false,
  onCommit,
}: {
  label: string;
  value: number;
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  disabled?: boolean;
  onCommit: (value: number) => CommitResult;
}) {
  const [local, setLocal] = useState(value);
  const held = useRef(false);
  const latest = useRef(value);
  latest.current = value;

  useEffect(() => {
    if (!held.current) {
      setLocal(value);
    }
  }, [value]);

  return (
    <Stack gap={2}>
      <Group justify="space-between">
        <Text size="xs" c="dimmed">
          {label}
        </Text>
        <Text size="xs" className="mono">
          {local}
          {unit}
        </Text>
      </Group>
      <Slider
        size="sm"
        min={min}
        max={max}
        step={step}
        value={local}
        disabled={disabled}
        thumbLabel={label}
        onChange={(next) => {
          held.current = true;
          setLocal(next);
        }}
        onChangeEnd={(next) => {
          let result: CommitResult;
          try {
            result = onCommit(next);
          } catch {
            held.current = false;
            setLocal(latest.current);
            return;
          }
          settle(result, (failed) => {
            held.current = false;
            if (failed) {
              setLocal(latest.current);
            }
          });
        }}
      />
    </Stack>
  );
}

/** The same, for a hue the device keeps as 0–255 while the slider shows degrees. */
export function RemoteHue({
  label,
  value,
  disabled = false,
  onCommit,
}: {
  label: string;
  value: number;
  disabled?: boolean;
  onCommit: (hue: number) => CommitResult;
}) {
  const degrees = Math.round((value / 255) * 360);
  const [local, setLocal] = useState(degrees);
  const held = useRef(false);
  const latest = useRef(degrees);
  latest.current = degrees;

  useEffect(() => {
    if (!held.current) {
      setLocal(degrees);
    }
  }, [degrees]);

  return (
    <Stack
      gap={2}
      aria-disabled={disabled || undefined}
      style={disabled ? { opacity: 0.55, pointerEvents: 'none' } : undefined}
    >
      <Group justify="space-between">
        <Text size="xs" c="dimmed">
          {label}
        </Text>
        <Text size="xs" className="mono">
          {local}°
        </Text>
      </Group>
      <HueSlider
        size="sm"
        value={local}
        focusable={!disabled}
        onChange={(next) => {
          if (disabled) {
            return;
          }
          held.current = true;
          setLocal(next);
        }}
        onChangeEnd={(next) => {
          if (disabled) {
            return;
          }
          let result: CommitResult;
          try {
            result = onCommit(Math.round((next / 360) * 255));
          } catch {
            held.current = false;
            setLocal(latest.current);
            return;
          }
          settle(result, (failed) => {
            held.current = false;
            if (failed) {
              setLocal(latest.current);
            }
          });
        }}
      />
    </Stack>
  );
}
