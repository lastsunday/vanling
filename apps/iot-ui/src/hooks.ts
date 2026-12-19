import { useCallback, useEffect, useRef, useState } from 'react';

export function usePoll<T>(load: () => Promise<T>, intervalMs: number, active = true) {
  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [reloadKey, setReloadKey] = useState(0);
  const loadRef = useRef(load);
  loadRef.current = load;

  useEffect(() => {
    if (!active) {
      return;
    }
    let cancelled = false;
    let timer: number | undefined;

    const run = async () => {
      try {
        const next = await loadRef.current();
        if (!cancelled) {
          setData(next);
          setError(null);
        }
      } catch (next) {
        if (!cancelled) {
          setError(next);
        }
      }
      if (!cancelled) {
        timer = window.setTimeout(run, intervalMs);
      }
    };

    void run();
    return () => {
      cancelled = true;
      if (timer !== undefined) {
        window.clearTimeout(timer);
      }
    };
  }, [active, intervalMs, reloadKey]);

  return {
    data,
    error,
    reload: useCallback(() => setReloadKey((key) => key + 1), []),
    forget: useCallback(() => {
      setData(null);
      setError(null);
    }, []),
  };
}

/** Narrow one session's state stream per consumer; each owner registers and clears its own view. */
export function useSessionFields(
  session: { setFields: (fields: string[] | null, owner?: string) => void; clearFields: (owner?: string) => void },
  fields: string[] | null,
  owner: string,
  active = true,
): void {
  const key = fields === null ? 'null' : fields.join(',');
  useEffect(() => {
    if (!active) {
      return;
    }
    session.setFields(fields, owner);
    return () => session.clearFields(owner);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [session, owner, key, active]);
}

export function useHashView<T extends string>(fallback: T, views: readonly T[]): [T, (view: T) => void] {
  // `lights` was the old tab; a bookmarked hash still lands on RGB.
  const read = (): T => {
    const hash = window.location.hash.replace('#', '');
    const name = hash === 'lights' ? 'rgb' : hash;
    return (views as readonly string[]).includes(name) ? (name as T) : fallback;
  };
  const [view, setView] = useState<T>(read);

  useEffect(() => {
    const onHash = () => setView(read());
    window.addEventListener('hashchange', onHash);
    return () => window.removeEventListener('hashchange', onHash);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const select = useCallback((next: T) => {
    window.location.hash = next;
    setView(next);
  }, []);

  return [view, select];
}
