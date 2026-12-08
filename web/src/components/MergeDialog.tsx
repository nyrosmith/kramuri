import { useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import s from './DesignFix.module.css';
import { Modal } from './Modal';
import { Preview } from './Preview';
import { Button, ErrorBox, ui } from './ui';
import { useI18n } from '../i18n';
import { api } from '../api/client';
import { useInvalidateDesigns } from '../lib/hooks';
import type { DesignDetail, DesignSummary, SearchResponse } from '../api/types';

/** Parent of the folder of the design's first library file ("" = none). */
function nearbyFolder(d: DesignDetail): string {
  const f = d.files.find((x) => x.library_kind === 'external');
  if (!f) return '';
  return f.rel_path.split('/').slice(0, -2).join('/');
}

/**
 * Pulls another design into this one: search (or designs from the surrounding folder),
 * pick, merge. This design keeps its id, the other one's files and metadata move here.
 */
export function MergeDialog({ d, onClose }: { d: DesignDetail; onClose: () => void }) {
  const { t, lang, fmtNumber } = useI18n();
  const invalidate = useInvalidateDesigns();
  const [text, setText] = useState('');
  const [target, setTarget] = useState<DesignSummary | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const nearby = nearbyFolder(d);
  const q = text.trim() || (nearby ? `ordner:"${nearby.replaceAll('"', '')}"` : '');
  const results = useQuery({
    queryKey: ['merge-candidates', q, lang],
    queryFn: () =>
      api.get<SearchResponse>(`/designs?${new URLSearchParams({ q, limit: '30', lang })}`),
    enabled: q !== '',
    placeholderData: (prev) => prev,
  });
  const items = (results.data?.items ?? []).filter((x) => x.id !== d.id);

  const merge = async () => {
    if (!target) return;
    setBusy(true);
    setError(null);
    try {
      await api.post('/designs/merge', { design_ids: [d.id, target.id], target_id: d.id });
      invalidate();
      onClose();
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      title={t('merge.title')}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>{t('common.cancel')}</Button>
          <Button variant="primary" icon="merge" disabled={busy || !target} onClick={merge}>
            {t('merge.apply')}
          </Button>
        </>
      }
    >
      <div className={s.stack}>
        <p className={ui.hint}>{t('merge.text', { name: d.name })}</p>
        <input
          className={ui.input}
          type="search"
          autoFocus
          placeholder={t('merge.search')}
          value={text}
          onChange={(e) => setText(e.target.value)}
        />
        {!text.trim() && nearby && (
          <p className={ui.hint}>{t('merge.nearby', { folder: nearby })}</p>
        )}
        {q && results.isSuccess && items.length === 0 && (
          <p className={ui.muted}>{t('merge.none')}</p>
        )}
        <ul className={s.list}>
          {items.map((x) => (
            <li key={x.id}>
              <button
                type="button"
                className={s.item}
                aria-pressed={target?.id === x.id}
                onClick={() => setTarget(x)}
              >
                <Preview
                  className={s.thumb}
                  fileId={x.cover_file_id}
                  category={x.icon_category}
                  version={x.updated_at}
                />
                <span className={s.main}>
                  <span className={s.name}>{x.name}</span>
                  <span className={s.meta}>
                    {t('merge.files', { count: fmtNumber(x.file_count) })}
                  </span>
                </span>
              </button>
            </li>
          ))}
        </ul>
        <ErrorBox error={error ?? results.error} />
      </div>
    </Modal>
  );
}
