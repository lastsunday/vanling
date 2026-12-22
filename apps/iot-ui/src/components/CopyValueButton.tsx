import { ActionIcon } from '@mantine/core';
import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { copyText } from '../clipboard';
import { CheckIcon, CopyIcon } from './Icons';

type CopyState = 'idle' | 'copied' | 'failed';

/** Copies the full stored value even when the visible label is abbreviated. */
export function CopyValueButton({
  value,
  copyLabel,
  copiedLabel,
  failedLabel,
}: {
  value: string;
  copyLabel?: string;
  copiedLabel?: string;
  failedLabel?: string;
}) {
  const { t } = useTranslation();
  const [state, setState] = useState<CopyState>('idle');
  const timer = useRef<number | null>(null);

  useEffect(
    () => () => {
      if (timer.current !== null) {
        window.clearTimeout(timer.current);
      }
    },
    [],
  );

  const handleCopy = async () => {
    if (timer.current !== null) {
      window.clearTimeout(timer.current);
    }
    const ok = await copyText(value);
    setState(ok ? 'copied' : 'failed');
    timer.current = window.setTimeout(() => setState('idle'), 1_600);
  };

  const label =
    state === 'copied'
      ? (copiedLabel ?? t('device.deviceIdCopied'))
      : state === 'failed'
        ? (failedLabel ?? t('device.copyFailed'))
        : (copyLabel ?? t('device.copyDeviceId'));

  return (
    <>
      <ActionIcon
        type="button"
        variant="subtle"
        color="gray"
        size="xs"
        className="copy-value-button"
        aria-label={label}
        title={label}
        onClick={(event) => {
          event.stopPropagation();
          void handleCopy();
        }}
      >
        {state === 'copied' ? <CheckIcon size={13} /> : <CopyIcon size={13} />}
      </ActionIcon>
      <span className="sr-only" role="status" aria-live="polite">
        {state === 'idle' ? '' : label}
      </span>
    </>
  );
}
