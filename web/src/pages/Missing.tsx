import { useState } from 'react';
import { Link } from 'react-router';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import s from './Tags.module.css';
import { Button, ErrorBox, ui } from '../components/ui';
import { RelinkDialog } from '../components/RelinkDialog';
import { Confirm } from '../components/Modal';
import { useInvalidateDesigns } from '../lib/hooks';
import { useI18n } from '../i18n';
import { api } from '../api/client';
import type { MissingFile } from '../api/types';

/** Designs that would lose their last files when `files` are removed. */
function emptiedDesigns(files: MissingFile[]): string[] {
  const byDesign = new Map<number, { name: string; count: number; total: number }>();
  for (const f of files) {
    const d = byDesign.get(f.design_id) ?? { name: f.design_name, count: 0, total: f.design_files };
    d.count += 1;
    byDesign.set(f.design_id, d);
  }
  return [...byDesign.values()].filter((d) => d.count >= d.total).map((d) => d.name);
}

/**
 * Asks before files leave the index: they are gone on disk already, but designs that
 * only consisted of them disappear with their tags and description.
 */
function ForgetDialog({ files, onClose }: { files: MissingFile[]; onClose: () => void }) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const invalidate = useInvalidateDesigns();
  const [busy, setBusy] = useState(false);
  const emptied = emptiedDesigns(files);
  return (
    <Confirm
      title={
        files.length === 1
          ? t('missing.forgetOne', { name: files[0].rel_path.split('/').pop() ?? '' })
          : t('missing.forgetMany', { count: files.length })
      }
      text={
        <>
          <p>{t('missing.forgetText')}</p>
          {emptied.length > 0 && (
            <p>
              {emptied.length === 1
                ? t('missing.forgetDesign')
                : t('missing.forgetDesigns', { count: emptied.length })}{' '}
              <strong>{emptied.slice(0, 5).join(', ')}</strong>
              {emptied.length > 5 && ` ${t('missing.andMore', { count: emptied.length - 5 })}`}
            </p>
          )}
        </>
      }
      confirmLabel={t('missing.forget')}
      danger={emptied.length > 0}
      busy={busy}
      onClose={onClose}
      onConfirm={async () => {
        setBusy(true);
        await api.post('/files/missing/forget', { file_ids: files.map((f) => f.file_id) });
        qc.invalidateQueries({ queryKey: ['catalog'] });
        qc.invalidateQueries({ queryKey: ['libraries'] });
        invalidate();
        onClose();
      }}
    />
  );
}

/** All missing files with manual re-linking (C5) or removal from the index. */
export function MissingPage() {
  const { t, fmtDate } = useI18n();
  const missing = useQuery({
    queryKey: ['designs', 'missing'],
    queryFn: () => api.get<MissingFile[]>('/files/missing'),
  });
  const [relink, setRelink] = useState<MissingFile | null>(null);
  const [forget, setForget] = useState<MissingFile[] | null>(null);
  return (
    <div className={s.page}>
      <div className={ui.row}>
        <h1 className={s.title} style={{ flex: 1 }}>
          {t('missing.title')}
        </h1>
        {(missing.data?.length ?? 0) > 1 && (
          <Button icon="trash" onClick={() => setForget(missing.data!)}>
            {t('missing.forgetAll', { count: missing.data!.length })}
          </Button>
        )}
      </div>
      <p className={ui.hint}>{t('missing.hint')}</p>
      <ErrorBox error={missing.error} />
      {missing.data?.length === 0 && <p className={ui.muted}>{t('missing.empty')}</p>}
      <ul className={s.list}>
        {missing.data?.map((m) => (
          <li key={m.file_id} className={s.item}>
            <span className={s.name}>
              {m.library_name}: {m.rel_path}
              <br />
              <Link to={`/designs/${m.design_id}`}>{m.design_name}</Link>
              {m.missing_since && (
                <span className={ui.muted}>
                  {' '}
                  – {t('missing.since', { date: fmtDate(m.missing_since) })}
                </span>
              )}
            </span>
            <Button small icon="link" onClick={() => setRelink(m)}>
              {t('relink.action')}
            </Button>
            <Button small variant="ghost" icon="trash" onClick={() => setForget([m])}>
              {t('missing.forget')}
            </Button>
          </li>
        ))}
      </ul>
      {forget && <ForgetDialog files={forget} onClose={() => setForget(null)} />}
      {relink && (
        <RelinkDialog
          fileId={relink.file_id}
          name={relink.rel_path.split('/').pop() ?? relink.rel_path}
          onClose={() => setRelink(null)}
        />
      )}
    </div>
  );
}
