import { Fragment, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import s from './FolderPicker.module.css';
import { Modal } from './Modal';
import { Icon } from './Icon';
import { Button, ErrorBox, ui } from './ui';
import { useI18n } from '../i18n';
import { api } from '../api/client';

interface Listing {
  path: string;
  parent: string | null;
  entries: { name: string; path: string; library: string | null; has_children: boolean }[];
  shortcuts: { label: string; path: string }[];
  library: string | null;
  is_data_dir: boolean;
  truncated: boolean;
  files: number;
  crumbs: { label: string; path: string }[];
  programs: { label: string; path: string }[];
}

/** Browses folders on the server to choose a library root, or (`program`) a program:
 *  an executable, AppImage or `.app` bundle. */
export function FolderPicker({
  initial,
  mode = 'folder',
  onPick,
  onClose,
}: {
  initial?: string;
  mode?: 'folder' | 'program';
  onPick: (path: string) => void;
  onClose: () => void;
}) {
  const programMode = mode === 'program';
  const { t } = useI18n();
  const [path, setPath] = useState(initial?.trim() || '');
  const [typed, setTyped] = useState<string | null>(null);
  const [hidden, setHidden] = useState(false);
  // A folder in the list chosen without opening it (e.g. one without subfolders).
  const [selected, setSelected] = useState<string | null>(null);
  const listing = useQuery({
    queryKey: ['fs', path, hidden, mode],
    queryFn: () =>
      api.get<Listing>(
        `/fs/dirs?${new URLSearchParams({
          ...(path ? { path } : {}),
          hidden: String(hidden),
          ...(programMode ? { programs: 'true' } : {}),
        })}`,
      ),
    placeholderData: (prev) => prev,
    retry: false,
  });
  const d = listing.data;
  const go = (p: string) => {
    setPath(p);
    setTyped(null);
    setSelected(null);
  };
  const selectedEntry = d?.entries.find((e) => e.path === selected) ?? null;
  const selectedProgram = d?.programs.find((p) => p.path === selected) ?? null;
  const target = programMode
    ? selectedProgram && {
        path: selectedProgram.path,
        name: selectedProgram.label,
        library: null,
        dataDir: false,
      }
    : selectedEntry
      ? {
          path: selectedEntry.path,
          name: selectedEntry.name,
          library: selectedEntry.library,
          dataDir: false,
        }
      : d
        ? {
            path: d.path,
            name: d.crumbs[d.crumbs.length - 1]?.label ?? d.path,
            library: d.library,
            dataDir: d.is_data_dir,
          }
        : null;

  return (
    <Modal
      title={programMode ? t('picker.programTitle') : t('picker.title')}
      onClose={onClose}
      wide
      footer={
        <>
          <Button onClick={onClose}>{t('common.cancel')}</Button>
          <Button
            variant="primary"
            icon="check"
            disabled={!target || target.dataDir || !!target.library}
            onClick={() => target && onPick(target.path)}
          >
            {target
              ? t('picker.chooseNamed', { name: target.name })
              : programMode
                ? t('picker.chooseProgram')
                : t('picker.choose')}
          </Button>
        </>
      }
    >
      <div className={s.shortcuts}>
        {d?.shortcuts.map((sc) => (
          <Button key={sc.path} small icon="folder" onClick={() => go(sc.path)}>
            {sc.label}
          </Button>
        ))}
      </div>
      <form
        className={ui.row}
        onSubmit={(e) => {
          e.preventDefault();
          if (typed !== null) go(typed.trim());
        }}
      >
        <input
          className={ui.input}
          style={{ flex: 1 }}
          value={typed ?? d?.path ?? path}
          spellCheck={false}
          aria-label={t('lib.path')}
          onChange={(e) => setTyped(e.target.value)}
        />
        {typed !== null && typed.trim() !== d?.path && (
          <Button type="submit">{t('picker.go')}</Button>
        )}
      </form>
      {d && (
        <div className={s.crumbs}>
          {/* Segments come from the server, so Windows paths (C:\…) work as well. */}
          {d.crumbs.map((c, i) => {
            const last = i === d.crumbs.length - 1;
            return (
              <Fragment key={c.path}>
                {i > 0 && d.crumbs[i - 1].label !== '/' && <span className={s.sep}>›</span>}
                <button
                  type="button"
                  className={`${s.crumb} ${last ? s.current : ''}`}
                  onClick={() => go(c.path)}
                >
                  {c.label}
                </button>
              </Fragment>
            );
          })}
        </div>
      )}
      <ErrorBox error={listing.error} />
      <ul className={s.list}>
        {d?.parent && (
          <li>
            <button type="button" className={s.entry} onClick={() => go(d.parent!)}>
              <Icon name="back" />
              <span className={s.entryName}>{t('picker.up')}</span>
            </button>
          </li>
        )}
        {d?.entries.map((e) => (
          <li key={e.path} className={s.row}>
            <button
              type="button"
              className={`${s.entry} ${selected === e.path ? s.selected : ''}`}
              aria-pressed={selected === e.path}
              onClick={() => setSelected(selected === e.path ? null : e.path)}
              onDoubleClick={() => go(e.path)}
            >
              <Icon name="folder" />
              <span className={s.entryName}>{e.name}</span>
              {e.library && (
                <span className={s.badge}>{t('picker.isLibrary', { name: e.library })}</span>
              )}
            </button>
            {e.has_children && (
              <Button
                small
                variant="ghost"
                icon="forward"
                aria-label={`${t('picker.open')}: ${e.name}`}
                title={t('picker.open')}
                onClick={() => go(e.path)}
              />
            )}
          </li>
        ))}
        {d?.programs.map((p) => (
          <li key={p.path} className={s.row}>
            <button
              type="button"
              className={`${s.entry} ${selected === p.path ? s.selected : ''}`}
              aria-pressed={selected === p.path}
              onClick={() => setSelected(selected === p.path ? null : p.path)}
              onDoubleClick={() => onPick(p.path)}
            >
              <Icon name="external" />
              <span className={s.entryName}>{p.label}</span>
            </button>
          </li>
        ))}
        {d && d.entries.length === 0 && d.programs.length === 0 && (
          <li className={s.empty}>{programMode ? t('picker.noPrograms') : t('picker.empty')}</li>
        )}
      </ul>
      <div className={ui.row}>
        <label className={ui.hint}>
          <input type="checkbox" checked={hidden} onChange={(e) => setHidden(e.target.checked)} />{' '}
          {t('picker.hidden')}
        </label>
        {d?.truncated && <span className={ui.hint}>{t('picker.truncated')}</span>}
        {d && !programMode && (
          <span className={ui.hint}>{t('picker.files', { count: d.files })}</span>
        )}
      </div>
      {!programMode && d?.library && (
        <p className={ui.notice}>{t('picker.isLibrary', { name: d.library })}</p>
      )}
      {!programMode && d?.is_data_dir && <p className={ui.notice}>{t('picker.dataDir')}</p>}
    </Modal>
  );
}
