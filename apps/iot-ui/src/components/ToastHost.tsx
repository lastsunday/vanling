import { useSyncExternalStore } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { dismissToast, getToasts, subscribeToasts } from '../toast';
import { CloseIcon } from './Icons';

/** Fixed feedback layer: messages never shift the grid or row layout. */
export function ToastHost() {
  const { t } = useTranslation();
  const toasts = useSyncExternalStore(subscribeToasts, getToasts, getToasts);
  if (toasts.length === 0) {
    return null;
  }
  const content = (
    <div className="toast-host" role="status" aria-live="polite" aria-atomic="false">
      {toasts.map((item) => (
        <div key={item.id} className={`toast toast-${item.tone}`} data-tone={item.tone}>
          <span className="toast-message">{t(item.message)}</span>
          <button
            type="button"
            className="toast-close"
            aria-label={t('common.close')}
            onClick={() => dismissToast(item.id)}
          >
            <CloseIcon size={13} />
          </button>
        </div>
      ))}
    </div>
  );
  return typeof document === 'undefined' ? content : createPortal(content, document.body);
}
