import { useEffect, useMemo, useRef, useState } from 'react';
import { Modal, TextInput, Text } from '@mantine/core';
import { useTranslation } from 'react-i18next';
import type { DeviceEntry } from '../devices';
import { sessionFor } from '../hub';
import { VIEW_LABEL, consoleViews, resolveManifest, type View } from '../manifest';

interface Command {
  id: string;
  group: string;
  label: string;
  hint: string;
  run: () => void;
}

function hostOf(address: string): string {
  try {
    return new URL(address).host;
  } catch {
    return address;
  }
}

/** Keyboard-first switch between devices, views and console actions. */
export function CommandPalette({
  entries,
  selectedAddress,
  onNavigate,
  onOpenMatrix,
  onToggleTheme,
  onAddDevice,
  onClose,
}: {
  entries: readonly DeviceEntry[];
  selectedAddress: string | null;
  onNavigate: (address: string, selection: string) => void;
  onOpenMatrix: () => void;
  onToggleTheme: () => void;
  onAddDevice: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    input.current?.focus();
  }, []);

  const commands = useMemo<Command[]>(() => {
    const list: Command[] = [];
    for (const entry of entries) {
      const snapshot = sessionFor(entry).getSnapshot();
      const title = entry.label || snapshot.device?.name || hostOf(entry.address);
      list.push({
        id: `device:${entry.address}`,
        group: t('palette.device'),
        label: title,
        hint: entry.address,
        run: () => onNavigate(entry.address, 'overview'),
      });
    }
    const selected = entries.find((entry) => entry.address === selectedAddress);
    if (selected) {
      const session = sessionFor(selected);
      const snapshot = session.getSnapshot();
      const resolved = resolveManifest(snapshot.manifest, snapshot.state);
      const views: View[] = resolved.supported ? consoleViews(resolved.views) : [];
      const title = selected.label || snapshot.device?.name || hostOf(selected.address);
      for (const view of views) {
        list.push({
          id: `view:${selected.address}:${view}`,
          group: t('palette.view'),
          label: t(VIEW_LABEL[view]),
          hint: title,
          run: () => onNavigate(selected.address, view),
        });
      }
    }
    list.push(
      {
        id: 'action:matrix',
        group: t('palette.action'),
        label: t('palette.matrix'),
        hint: '',
        run: onOpenMatrix,
      },
      {
        id: 'action:theme',
        group: t('palette.action'),
        label: t('palette.theme'),
        hint: '',
        run: onToggleTheme,
      },
      {
        id: 'action:add',
        group: t('palette.action'),
        label: t('palette.add'),
        hint: '',
        run: onAddDevice,
      },
    );
    return list;
  }, [entries, selectedAddress, t, onNavigate, onOpenMatrix, onToggleTheme, onAddDevice]);

  const needle = query.trim().toLowerCase();
  const filtered = useMemo(
    () =>
      commands.filter((command) =>
        `${command.group} ${command.label} ${command.hint}`.toLowerCase().includes(needle),
      ),
    [commands, needle],
  );

  useEffect(() => {
    setActive(0);
  }, [needle]);

  const choose = (command: Command | undefined) => {
    if (!command) {
      return;
    }
    command.run();
    onClose();
  };

  return (
    <Modal opened onClose={onClose} title={t('palette.title')} centered size="lg" className="deck-modal">
      <TextInput
        ref={input}
        value={query}
        onChange={(event) => setQuery(event.currentTarget.value)}
        placeholder={t('palette.placeholder')}
        aria-label={t('palette.placeholder')}
        autoComplete="off"
        onKeyDown={(event) => {
          if (event.key === 'ArrowDown') {
            event.preventDefault();
            setActive((index) => Math.min(index + 1, Math.max(filtered.length - 1, 0)));
          } else if (event.key === 'ArrowUp') {
            event.preventDefault();
            setActive((index) => Math.max(index - 1, 0));
          } else if (event.key === 'Enter') {
            event.preventDefault();
            choose(filtered[active]);
          }
        }}
      />
      <div className="palette-list" role="listbox" aria-label={t('palette.title')}>
        {filtered.length === 0 ? (
          <Text size="xs" c="dimmed" p="sm">
            {t('palette.empty')}
          </Text>
        ) : (
          filtered.map((command, index) => (
            <button
              key={command.id}
              type="button"
              role="option"
              aria-selected={index === active}
              className={`palette-item${index === active ? ' active' : ''}`}
              onMouseEnter={() => setActive(index)}
              onClick={() => choose(command)}
            >
              <span className="palette-item-group">{command.group}</span>
              <span className="palette-item-label">{command.label}</span>
              {command.hint ? <span className="palette-item-hint mono">{command.hint}</span> : null}
            </button>
          ))
        )}
      </div>
    </Modal>
  );
}
