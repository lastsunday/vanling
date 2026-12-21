import { useSyncExternalStore } from 'react';
import { useTranslation } from 'react-i18next';
import { getFeedback, subscribeFeedback } from '../feedback';
import { CheckIcon, CloseIcon, WarningIcon } from './Icons';

/** Fixed-size inline slot for transient command feedback on a card, row or workspace. */
export function CommandFeedback({
  scope,
  className,
}: {
  scope: string;
  className?: string;
}) {
  const { t } = useTranslation();
  const feedback = useSyncExternalStore(
    subscribeFeedback,
    () => getFeedback(scope),
    () => null,
  );
  const label = feedback ? t(feedback.message, feedback.params) : '';
  return (
    <span
      className={`command-feedback-slot${className ? ` ${className}` : ''}`}
      role="status"
      aria-live="polite"
    >
      {feedback ? (
        <span
          className={`command-feedback tone-${feedback.tone}`}
          data-tone={feedback.tone}
          title={label}
        >
          {feedback.tone === 'ok' ? (
            <CheckIcon size={13} />
          ) : feedback.tone === 'info' ? (
            <CheckIcon size={13} />
          ) : feedback.tone === 'warn' ? (
            <WarningIcon size={13} />
          ) : (
            <CloseIcon size={13} />
          )}
          <span className="sr-only">{label}</span>
        </span>
      ) : null}
    </span>
  );
}
