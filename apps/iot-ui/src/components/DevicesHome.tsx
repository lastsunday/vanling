import { lazy, Suspense, type ComponentType } from 'react';
import { ActionIcon, Affix, Center, Loader, SegmentedControl, Stack, Tooltip } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import type {
  ColumnMode,
  DeviceListColumn,
  DeviceViewMode,
  DeviceViewPrefs,
} from '../layout';
const DeviceList = lazy(() =>
  import('./DeviceList').then((module) => ({ default: module.DeviceList })),
) as ComponentType<Parameters<typeof import('./DeviceList').DeviceList>[0]>;
const DevicesView = lazy(() =>
  import('./DeviceCard').then((module) => ({ default: module.DevicesView })),
) as ComponentType<Parameters<typeof import('./DeviceCard').DevicesView>[0]>;
import { GridIcon, ListIcon, PlusIcon } from './Icons';


/** Devices home shell: cards and list share the view switch and add button. */
export function DevicesHome({
  entries,
  prefs,
  setColumns,
  setView,
  setListColumns,
  onOpen,
  onAdd,
  onEdit,
  onRemove,
}: {
  entries: readonly DeviceEntry[];
  prefs: DeviceViewPrefs;
  setColumns: (columns: ColumnMode) => void;
  setView: (view: DeviceViewMode) => void;
  setListColumns: (columns: readonly DeviceListColumn[]) => void;
  onOpen: (entry: DeviceEntry, selection?: string) => void;
  onAdd: () => void;
  onEdit: (entry: DeviceEntry) => void;
  onRemove: (entry: DeviceEntry) => void;
}) {
  const { t } = useTranslation();
  const hasDevices = entries.length > 0;

  const toggleColumn = (column: DeviceListColumn) => {
    setListColumns(
      prefs.listColumns.includes(column)
        ? prefs.listColumns.filter((item) => item !== column)
        : [...prefs.listColumns, column],
    );
  };

  return (
    <Stack gap="md" className="devices-home">
      {hasDevices ? (
        <div className="devices-view-toolbar">
          <SegmentedControl
            size="xs"
            value={prefs.view}
            onChange={(value) => setView(value as DeviceViewMode)}
            data={[
              {
                value: 'cards',
                label: (
                  <span className="device-view-option">
                    <GridIcon size={14} />
                    {t('deviceList.cards')}
                  </span>
                ),
              },
              {
                value: 'list',
                label: (
                  <span className="device-view-option">
                    <ListIcon size={14} />
                    {t('deviceList.list')}
                  </span>
                ),
              },
            ]}
            aria-label={t('deviceList.viewLabel')}
            className="device-view-switch"
          />
        </div>
      ) : null}

      <Suspense fallback={<Center mih="20vh"><Loader size="sm" /></Center>}>
        {hasDevices && prefs.view === 'list' ? (
          <DeviceList
            entries={entries}
            listColumns={prefs.listColumns}
            onToggleColumn={toggleColumn}
            onResetColumns={() => setListColumns([])}
            onEdit={onEdit}
            onRemove={onRemove}
          />
        ) : (
          <DevicesView
            entries={entries}
            prefs={prefs}
            setColumns={setColumns}
            onOpen={onOpen}
            onAdd={onAdd}
            onEdit={onEdit}
            onRemove={onRemove}
          />
        )}
      </Suspense>

      {hasDevices ? (
        <Affix position={{ bottom: 24, right: 24 }} zIndex={90} className="device-add-affix">
          <Tooltip label={t('device.add')}>
            <ActionIcon
              size="xl"
              radius="xl"
              variant="default"
              color="gray"
              aria-label={t('device.add')}
              className="device-add-fab"
              onClick={onAdd}
            >
              <PlusIcon size={22} />
            </ActionIcon>
          </Tooltip>
        </Affix>
      ) : null}
    </Stack>
  );
}
