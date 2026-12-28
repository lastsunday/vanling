import { useEffect } from 'react';
import { Button, Stack, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { displayDeviceTitle } from '../identity';
import type { RemoteForm } from '../remoteProtocol';
import { RemoteMirrorPage } from './RemoteMirrorPage';
import { RemoteScenePage } from './RemoteScenePage';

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
      {form === 'mirror' ? (
        <RemoteMirrorPage
          entry={entry}
          standalone
          heading={title}
          onCloseWindow={closeWindow}
        />
      ) : (
        <RemoteScenePage
          entry={entry}
          standalone
          heading={title}
          onCloseWindow={closeWindow}
        />
      )}
    </div>
  );
}
