import { useEffect, useMemo } from 'react';
import { Button, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { ActionSender } from '../action';
import type { DeviceEntry } from '../devices';
import { useSessionFields } from '../hooks';
import { sessionFor } from '../hub';
import { displayDeviceTitle } from '../identity';
import { resolveManifest } from '../manifest';
import type { RemoteForm } from '../remoteProtocol';
import { useDeviceSnapshot } from '../session';
import { reportFeedback } from '../components/DeviceControls';
import { RemoteMirrorPage } from './RemoteMirrorPage';
import { RemoteScenePage } from './RemoteScenePage';

function StandaloneRemote({
  entry,
  form,
  heading,
  onCloseWindow,
}: {
  entry: DeviceEntry;
  form: RemoteForm;
  heading: string;
  onCloseWindow: () => void;
}) {
  const session = sessionFor(entry);
  const snapshot = useDeviceSnapshot(session);
  useSessionFields(session, ['roles', 'display'], 'remote-window');
  const state = snapshot.state;
  const views = useMemo(
    () => resolveManifest(snapshot.manifest, state).views,
    [snapshot.manifest, state],
  );
  const online = snapshot.status === 'open';
  const send: ActionSender = (action) => {
    if (!online) {
      reportFeedback('offline', entry.id);
      return false;
    }
    const ok = session.sendAction(action);
    reportFeedback(ok ? 'sent' : 'failed', entry.id);
    return ok;
  };
  const display = { state, send, online, views, feedbackScope: entry.id };

  return form === 'mirror' ? (
    <RemoteMirrorPage
      entry={entry}
      standalone
      heading={heading}
      onCloseWindow={onCloseWindow}
      display={display}
    />
  ) : (
    <RemoteScenePage
      entry={entry}
      standalone
      heading={heading}
      onCloseWindow={onCloseWindow}
      display={display}
    />
  );
}

/** Dedicated popup page: only the remote screen and its compact window chrome. */
export function RemoteWindowPage({
  entry,
  form,
}: {
  entry: DeviceEntry | null;
  form: RemoteForm;
}) {
  const { t } = useTranslation();
  const formTitle = t(form === 'mirror' ? 'remote.mirror.title' : 'remote.scene.title');
  const title = entry ? `${displayDeviceTitle(entry.id, entry.label)} · ${formTitle}` : formTitle;

  useEffect(() => {
    const previous = document.title;
    document.title = title;
    return () => {
      document.title = previous;
    };
  }, [title]);

  const closeWindow = () => {
    window.close();
  };

  if (!entry) {
    return (
      <div className="remote-window remote-window-missing">
        <Stack align="center" gap="sm" className="remote-window-missing-card">
          <Text fw={600}>{formTitle}</Text>
          <Text size="sm" c="dimmed">
            {t('remote.windowMissing')}
          </Text>
          <Button size="compact-xs" variant="light" onClick={closeWindow}>
            {t('remote.closeWindow')}
          </Button>
        </Stack>
      </div>
    );
  }

  return (
    <div className="remote-window">
      <StandaloneRemote entry={entry} form={form} heading={title} onCloseWindow={closeWindow} />
    </div>
  );
}
