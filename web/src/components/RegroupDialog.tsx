import { Fragment, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Link, useNavigate } from 'react-router';
import s from './DesignFix.module.css';
import { Modal } from './Modal';
import { Button, ErrorBox, ui } from './ui';
import { FOLDER_GROUPINGS, GroupingChooser } from './GroupingChooser';
import { useI18n } from '../i18n';
import { api } from '../api/client';
import { useInvalidateDesigns } from '../lib/hooks';
import type { DesignDetail, FileInfo, FolderInfo, Grouping } from '../api/types';

const dirOf = (rel: string) => rel.split('/').slice(0, -1);

/** Deepest folder that contains all files (as path segments). */
function commonFolder(files: FileInfo[]): string[] {
  const dirs = files.map((f) => dirOf(f.rel_path));
  const first = dirs[0] ?? [];
  let n = first.length;
  for (const d of dirs) {
    let i = 0;
    while (i < n && i < d.length && d[i] === first[i]) i++;
    n = i;
  }
  return first.slice(0, n);
}

/** External files of the library holding most of the design's files. */
function mainLibraryFiles(d: DesignDetail): FileInfo[] {
  const external = d.files.filter((f) => f.library_kind === 'external');
  const counts = new Map<number, number>();
  external.forEach((f) => counts.set(f.library_id, (counts.get(f.library_id) ?? 0) + 1));
  const lib = [...counts].sort((a, b) => b[1] - a[1])[0]?.[0];
  return external.filter((f) => f.library_id === lib);
}

/** Can the grouping of this design be corrected (files in an external library)? */
export function canRegroup(d: DesignDetail): boolean {
  return d.files.some((f) => f.library_kind === 'external');
}

/**
 * Correction from a design page: pick the folder the design is about (breadcrumb) and how
 * it is grouped. Stored as folder setting, so it survives rescans and new files.
 */
export function RegroupDialog({ d, onClose }: { d: DesignDetail; onClose: () => void }) {
  const { t, fmtNumber } = useI18n();
  const navigate = useNavigate();
  const invalidate = useInvalidateDesigns();
  const files = mainLibraryFiles(d);
  const anchor = files[0];
  const libId = anchor?.library_id;
  const segments = commonFolder(files);
  const [depth, setDepth] = useState(segments.length);
  const folder = segments.slice(0, depth).join('/');
  const folders = useQuery({
    queryKey: ['library-folders', libId],
    queryFn: () => api.get<FolderInfo[]>(`/libraries/${libId}/folders`),
    enabled: libId !== undefined,
  });
  const info = folders.data?.find((f) => f.folder === folder);
  const [picked, setPicked] = useState<Record<string, Grouping>>({});
  const value = picked[folder] ?? info?.override ?? 'whole';
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const manual = d.files.filter((f) => f.assignment === 'manual').length;

  const apply = async (grouping: Grouping | null) => {
    setBusy(true);
    setError(null);
    try {
      const r = await api.put<{ design_id: number | null }>(`/libraries/${libId}/folder-grouping`, {
        folder,
        grouping,
        file_id: anchor.id,
      });
      invalidate();
      onClose();
      if (r.design_id && r.design_id !== d.id)
        navigate(`/designs/${r.design_id}`, { replace: true });
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      title={t('regroup.title')}
      onClose={onClose}
      wide
      footer={
        <>
          {info?.override && (
            <Button variant="ghost" disabled={busy} onClick={() => apply(null)}>
              {t('grouping.inherit')}
            </Button>
          )}
          <Button onClick={onClose}>{t('common.cancel')}</Button>
          <Button
            variant="primary"
            disabled={busy || segments.length === 0}
            onClick={() => apply(value)}
          >
            {t('regroup.apply')}
          </Button>
        </>
      }
    >
      <div className={s.stack}>
        <p className={ui.hint}>{t('regroup.text')}</p>
        {segments.length === 0 ? (
          <div className={ui.notice}>
            {t('regroup.root')} <Link to="/libraries">{t('regroup.toLibraries')}</Link>
          </div>
        ) : (
          <>
            <nav className={s.crumbs} aria-label={t('regroup.folder')}>
              <span className={s.crumbRoot}>{anchor.library_name}</span>
              {segments.map((seg, i) => (
                <Fragment key={i}>
                  <span className={s.sep}>/</span>
                  <button
                    type="button"
                    className={s.crumb}
                    aria-pressed={depth === i + 1}
                    onClick={() => setDepth(i + 1)}
                  >
                    {seg}
                  </button>
                </Fragment>
              ))}
            </nav>
            {depth < segments.length && <p className={ui.hint}>{t('regroup.parentHint')}</p>}
            <GroupingChooser
              key={folder}
              request={{ library_id: libId, folder }}
              value={value}
              onChange={(g) => setPicked((p) => ({ ...p, [folder]: g }))}
              options={FOLDER_GROUPINGS}
            />
          </>
        )}
        {manual > 0 && (
          <p className={ui.hint}>{t('regroup.manual', { count: fmtNumber(manual) })}</p>
        )}
        <ErrorBox error={error ?? folders.error} />
      </div>
    </Modal>
  );
}
