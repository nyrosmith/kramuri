import { useState } from 'react';
import { Link, useSearchParams } from 'react-router';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import s from './Duplicates.module.css';
import { Button, ErrorBox, ui } from '../components/ui';
import { Confirm, Modal } from '../components/Modal';
import { Preview } from '../components/Preview';
import { useInfo, useInvalidateDesigns } from '../lib/hooks';
import { useI18n } from '../i18n';
import type { TKey } from '../i18n';
import { api } from '../api/client';
import { Icon } from '../components/Icon';
import type {
  DesignDetail,
  DuplicateDesign,
  DuplicateEntry,
  DuplicateOverview,
} from '../api/types';

const SHOWN_FILES = 4;

type PluralKey =
  | 'dupes.summary'
  | 'dupes.sameFiles'
  | 'dupes.files'
  | 'dupes.removeExternal'
  | 'dupes.removeManaged';

/** `key` for several, `keyOne` for exactly one. */
function plural(t: (k: TKey, p?: Record<string, string | number>) => string) {
  return (key: PluralKey, count: number, params: Record<string, string | number> = {}) =>
    t(count === 1 ? (`${key}One` as TKey) : key, { count, ...params });
}

function useRefresh() {
  const qc = useQueryClient();
  const invalidate = useInvalidateDesigns();
  return () => {
    qc.invalidateQueries({ queryKey: ['duplicates'] });
    qc.invalidateQueries({ queryKey: ['catalog'] });
    qc.invalidateQueries({ queryKey: ['libraries'] });
    invalidate();
  };
}

/** Merge the designs of an entry; the user picks the one that stays. */
function MergeDialog({ entry, onClose }: { entry: DuplicateEntry; onClose: () => void }) {
  const { t } = useI18n();
  const refresh = useRefresh();
  // The design with the most files is most likely the "real" one.
  const [target, setTarget] = useState(
    () => [...entry.designs].sort((a, b) => b.file_count - a.file_count)[0].id,
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  return (
    <Modal
      title={t('dupes.mergeTitle', { count: entry.designs.length })}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>{t('common.cancel')}</Button>
          <Button
            variant="primary"
            icon="merge"
            disabled={busy}
            onClick={async () => {
              setBusy(true);
              try {
                await api.post('/designs/merge', {
                  design_ids: entry.designs.map((d) => d.id),
                  target_id: target,
                });
                refresh();
                onClose();
              } catch (e) {
                setError(e);
                setBusy(false);
              }
            }}
          >
            {t('dupes.merge')}
          </Button>
        </>
      }
    >
      <div className={s.dialogBody}>
        <p className={s.question}>{t('dupes.mergeKeep')}</p>
        <div className={s.radios} role="radiogroup">
          {entry.designs.map((d) => (
            <label key={d.id} className={s.radio}>
              <input
                type="radio"
                name="target"
                checked={target === d.id}
                onChange={() => setTarget(d.id)}
              />
              <span>
                <strong>{d.name}</strong>
                <span className={s.meta}>
                  {' '}
                  · {plural(t)('dupes.files', d.file_count)} · {d.library_name}
                </span>
              </span>
            </label>
          ))}
        </div>
        <p className={ui.hint}>{t('dupes.mergeText')}</p>
        <ErrorBox error={error} />
      </div>
    </Modal>
  );
}

/** Labels for removing a design's copy: in an external library Kramuri only hides it
 *  (the files stay on disk), in the Kramuri storage it deletes it. */
function removeLabels(d: DuplicateDesign): { action: TKey; title: TKey } {
  if (d.managed) {
    return d.full_copy
      ? { action: 'dupes.removeDesignAction', title: 'dupes.removeDesignTitle' }
      : { action: 'dupes.remove', title: 'dupes.removeTitle' };
  }
  return d.full_copy
    ? { action: 'dupes.hideDesign', title: 'dupes.hideDesignTitle' }
    : { action: 'dupes.hide', title: 'dupes.hideTitle' };
}

/** Removes the shared files of one design: excluded from an external library, deleted
 *  from the managed store. */
function RemoveDialog({ design, onClose }: { design: DuplicateDesign; onClose: () => void }) {
  const { t } = useI18n();
  const refresh = useRefresh();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const count = design.shared_file_ids.length;
  const labels = removeLabels(design);
  const local = useInfo().data?.local_actions === true;
  return (
    <Confirm
      title={t(labels.title, { name: design.name })}
      text={
        <>
          <p>
            {design.managed
              ? plural(t)('dupes.removeManaged', count)
              : plural(t)('dupes.removeExternal', count, { library: design.library_name })}
          </p>
          {design.full_copy && <p>{t('dupes.removeDesign', { name: design.name })}</p>}
          {local && !design.managed && (
            <Button
              small
              icon="folder"
              onClick={() =>
                api
                  .post(`/files/${design.shared_file_ids[0]}/open`, { reveal: true })
                  .catch(setError)
              }
            >
              {t('detail.reveal')}
            </Button>
          )}
          <ErrorBox error={error} />
        </>
      }
      confirmLabel={t(labels.action)}
      danger={design.managed || design.full_copy}
      busy={busy}
      onClose={onClose}
      onConfirm={async () => {
        setBusy(true);
        try {
          await api.post('/duplicates/remove', { file_ids: design.shared_file_ids });
          refresh();
          onClose();
        } catch (e) {
          setError(e);
          setBusy(false);
        }
      }}
    />
  );
}

function DesignTile({
  d,
  primary,
  canRemove,
  onRemove,
}: {
  d: DuplicateDesign;
  primary: boolean;
  canRemove: boolean;
  onRemove: () => void;
}) {
  const { t } = useI18n();
  return (
    <li className={`${s.tile} ${primary ? s.tilePrimary : ''}`}>
      <Link to={`/designs/${d.id}`} className={s.tileLink}>
        <Preview fileId={d.cover_file_id} category={d.icon_category} className={s.thumb} />
        <span className={s.tileMain}>
          <span className={s.tileName}>{d.name}</span>
          <span className={s.meta}>
            {d.library_name}
            {d.folder && ` · ${d.folder}`}
          </span>
          <span className={s.meta}>
            {t('dupes.sharedOf', { shared: d.shared_file_ids.length, total: d.file_count })}
            {d.full_copy && <span className={s.fullCopy}>{t('dupes.fullCopy')}</span>}
          </span>
        </span>
      </Link>
      {canRemove && (
        <Button
          small
          variant="ghost"
          icon={d.managed ? 'trash' : 'eyeOff'}
          className={s.tileAction}
          onClick={onRemove}
        >
          {t(removeLabels(d).action)}
        </Button>
      )}
    </li>
  );
}

function EntryCard({
  entry,
  copy,
  ignored,
  onMerge,
  onRemove,
}: {
  entry: DuplicateEntry;
  /** A complete copy: the first design is the copy, the others hold its content. */
  copy: boolean;
  ignored: boolean;
  onMerge: () => void;
  onRemove: (d: DuplicateDesign) => void;
}) {
  const { t, fmtBytes } = useI18n();
  const refresh = useRefresh();
  const [busy, setBusy] = useState(false);
  const toggleIgnore = async () => {
    setBusy(true);
    try {
      await api.post(ignored ? '/duplicates/unignore' : '/duplicates/ignore', {
        hashes: entry.hashes,
      });
      refresh();
    } finally {
      setBusy(false);
    }
  };
  const names = entry.files.map((f) => f.name);
  return (
    <li className={`${s.card} ${ignored ? s.cardIgnored : ''}`}>
      <div className={s.head}>
        <div className={s.summary}>
          <span className={s.headline}>
            {copy
              ? t('dupes.copyHeadline', { name: entry.designs[0].name })
              : plural(t)('dupes.sameFiles', entry.files.length)}
            {entry.wasted > 0 && (
              <span className={s.meta}>
                {' '}
                · {t('dupes.wasted', { size: fmtBytes(entry.wasted) })}
              </span>
            )}
          </span>
          <span className={s.fileNames} title={names.join('\n')}>
            {names.slice(0, SHOWN_FILES).join(' · ')}
            {names.length > SHOWN_FILES &&
              ` ${t('missing.andMore', { count: names.length - SHOWN_FILES })}`}
          </span>
        </div>
        <div className={s.actions}>
          {!ignored && (
            <Button small icon="merge" onClick={onMerge}>
              {t('dupes.merge')}
            </Button>
          )}
          <Button small variant="ghost" disabled={busy} onClick={toggleIgnore}>
            {ignored ? t('dupes.unignore') : t('dupes.ignore')}
          </Button>
        </div>
      </div>
      <ul className={s.tiles}>
        {entry.designs.map((d, i) => (
          <DesignTile
            key={d.id}
            d={d}
            primary={copy && i === 0}
            // In a copy entry only complete copies go; the others keep files of their own.
            canRemove={!ignored && (!copy || d.full_copy)}
            onRemove={() => onRemove(d)}
          />
        ))}
      </ul>
    </li>
  );
}

/** Designs that share content, grouped by the designs involved. */
export function DuplicatesPage() {
  const { t, fmtBytes } = useI18n();
  const [params, setParams] = useSearchParams();
  const ignored = params.get('view') === 'ignored';
  const design = params.get('design');
  const overview = useQuery({
    queryKey: ['duplicates', ignored, design],
    queryFn: () =>
      api.get<DuplicateOverview>(
        `/duplicates?ignored=${ignored}${design ? `&design=${encodeURIComponent(design)}` : ''}`,
      ),
  });
  const [merge, setMerge] = useState<DuplicateEntry | null>(null);
  const [remove, setRemove] = useState<DuplicateDesign | null>(null);
  const data = overview.data;
  const filtered = useQuery({
    queryKey: ['design', Number(design)],
    queryFn: () => api.get<DesignDetail>(`/designs/${design}`),
    enabled: design !== null,
  });
  const set = (key: string, value: string | null) => {
    const next = new URLSearchParams(params);
    if (value === null) next.delete(key);
    else next.set(key, value);
    setParams(next, { replace: true });
  };
  return (
    <div className={s.page}>
      <div className={s.top}>
        <div className={s.titleBlock}>
          <h1 className={s.title}>{t('dupes.title')}</h1>
          {data && data.total > 0 && (
            <p className={ui.muted}>
              {plural(t)('dupes.summary', data.total, { size: fmtBytes(data.wasted) })}
            </p>
          )}
        </div>
        <div className={s.segmented} role="group" aria-label={t('dupes.view')}>
          <button type="button" aria-pressed={!ignored} onClick={() => set('view', null)}>
            {t('dupes.open')}
            {data && <span className={s.count}>{data.open_total}</span>}
          </button>
          <button type="button" aria-pressed={ignored} onClick={() => set('view', 'ignored')}>
            {t('dupes.ignored')}
            {data && <span className={s.count}>{data.ignored_total}</span>}
          </button>
        </div>
      </div>
      <p className={ui.hint}>{t('dupes.hint')}</p>
      {design && (
        <div>
          <button
            type="button"
            className={s.chip}
            title={t('dupes.showAll')}
            onClick={() => set('design', null)}
          >
            {t('dupes.onlyDesign', { name: filtered.data?.name ?? '…' })}
            <Icon name="close" />
          </button>
        </div>
      )}
      <ErrorBox error={overview.error} />
      {data?.total === 0 && (
        <p className={ui.muted}>{ignored ? t('dupes.emptyIgnored') : t('dupes.empty')}</p>
      )}
      {data && data.copies.length > 0 && (
        <section className={s.section}>
          <h2 className={s.sectionTitle}>
            {t('dupes.copiesTitle')}
            <span className={s.count}>{data.copies_total}</span>
          </h2>
          <p className={ui.hint}>{t('dupes.copiesHint')}</p>
          <ul className={s.cards}>
            {data.copies.map((e) => (
              <EntryCard
                key={e.key}
                entry={e}
                copy
                ignored={ignored}
                onMerge={() => setMerge(e)}
                onRemove={setRemove}
              />
            ))}
          </ul>
          {data.copies_total > data.copies.length && (
            <p className={ui.muted}>
              {t('dupes.moreCopies', { count: data.copies_total - data.copies.length })}
            </p>
          )}
        </section>
      )}
      {data && data.entries.length > 0 && (
        <section className={s.section}>
          <h2 className={s.sectionTitle}>
            {t('dupes.sharedTitle')}
            <span className={s.count}>{data.entries_total}</span>
          </h2>
          <p className={ui.hint}>{t('dupes.sharedHint')}</p>
          <ul className={s.cards}>
            {data.entries.map((e) => (
              <EntryCard
                key={e.key}
                entry={e}
                copy={false}
                ignored={ignored}
                onMerge={() => setMerge(e)}
                onRemove={setRemove}
              />
            ))}
          </ul>
          {data.entries_total > data.entries.length && (
            <p className={ui.muted}>
              {t('dupes.more', { count: data.entries_total - data.entries.length })}
            </p>
          )}
        </section>
      )}
      {merge && <MergeDialog entry={merge} onClose={() => setMerge(null)} />}
      {remove && <RemoveDialog design={remove} onClose={() => setRemove(null)} />}
    </div>
  );
}
