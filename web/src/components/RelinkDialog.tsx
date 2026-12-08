import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { Modal } from './Modal';
import { Preview } from './Preview';
import { Button, ErrorBox, ui } from './ui';
import s from './RelinkDialog.module.css';
import { useI18n } from '../i18n';
import type { TKey } from '../i18n';
import { api } from '../api/client';
import { useInvalidateDesigns } from '../lib/hooks';
import type { RelinkCandidate } from '../api/types';

/** Choose which present file replaces a missing one (C5). */
export function RelinkDialog({
  fileId,
  name,
  onClose,
}: {
  fileId: number;
  name: string;
  onClose: () => void;
}) {
  const { t, fmtBytes } = useI18n();
  const invalidate = useInvalidateDesigns();
  const [q, setQ] = useState('');
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  const candidates = useQuery({
    queryKey: ['candidates', fileId, q],
    queryFn: () =>
      api.get<RelinkCandidate[]>(
        `/files/${fileId}/candidates${q.trim() ? `?q=${encodeURIComponent(q.trim())}` : ''}`,
      ),
    placeholderData: (prev) => prev,
  });

  const choose = async (c: RelinkCandidate) => {
    setBusy(true);
    try {
      await api.post(`/files/${fileId}/relink`, { file_id: c.file_id });
      invalidate();
      onClose();
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal title={t('relink.title', { name })} onClose={onClose} wide>
      <p className={ui.hint}>{t('relink.text')}</p>
      <input
        className={ui.input}
        type="search"
        placeholder={t('relink.search')}
        aria-label={t('relink.search')}
        value={q}
        onChange={(e) => setQ(e.target.value)}
      />
      <ErrorBox error={error ?? candidates.error} />
      {candidates.data?.length === 0 && <p className={ui.muted}>{t('relink.none')}</p>}
      <ul className={s.list}>
        {candidates.data?.map((c) => (
          <li key={c.file_id} className={s.item}>
            <Preview
              fileId={c.has_preview ? c.file_id : null}
              category="other"
              className={s.thumb}
            />
            <div className={s.main}>
              <span className={s.path}>
                {c.library_name}: {c.rel_path}
              </span>
              <span className={ui.muted}>
                {fmtBytes(c.size)}, {t('relink.inDesign', { name: c.design_name })}
              </span>
              <span className={s.reasons}>
                {c.reasons.map((r) => (
                  <span key={r} className={`${s.reason} ${r === 'hash' ? s.strong : ''}`}>
                    {t(`relink.reason.${r}` as TKey)}
                  </span>
                ))}
              </span>
            </div>
            <Button small variant="primary" disabled={busy} onClick={() => choose(c)}>
              {t('relink.choose')}
            </Button>
          </li>
        ))}
      </ul>
    </Modal>
  );
}
