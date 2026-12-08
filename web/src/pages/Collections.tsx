import { useState } from 'react';
import type { ReactNode } from 'react';
import { Link, useNavigate, useParams, useSearchParams } from 'react-router';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import s from './Collections.module.css';
import { Browse } from './Browse';
import { Preview } from '../components/Preview';
import { gridStyles } from '../components/DesignGrid';
import { Button, ErrorBox, Field, ui } from '../components/ui';
import { Confirm, Modal } from '../components/Modal';
import { useI18n } from '../i18n';
import { useCollections, useInvalidateDesigns } from '../lib/hooks';
import { api } from '../api/client';
import type { Collection, DesignSummary } from '../api/types';

function CollectionDialog({
  collection,
  onClose,
}: {
  collection?: Collection;
  onClose: (c?: Collection) => void;
}) {
  const { t } = useI18n();
  const [name, setName] = useState(collection?.name ?? '');
  const [description, setDescription] = useState(collection?.description ?? '');
  const [error, setError] = useState<unknown>(null);
  const invalidate = useInvalidateDesigns();
  const save = async () => {
    try {
      const body = { name, description };
      const c = collection
        ? await api.patch<Collection>(`/collections/${collection.id}`, body)
        : await api.post<Collection>('/collections', body);
      invalidate();
      onClose(c);
    } catch (e) {
      setError(e);
    }
  };
  return (
    <Modal
      title={collection ? collection.name : t('col.new')}
      onClose={() => onClose()}
      footer={
        <>
          <Button onClick={() => onClose()}>{t('common.cancel')}</Button>
          <Button variant="primary" disabled={!name.trim()} onClick={save}>
            {collection ? t('common.save') : t('col.create')}
          </Button>
        </>
      }
    >
      <ErrorBox error={error} />
      <Field label={t('col.name')}>
        <input
          className={ui.input}
          value={name}
          autoFocus
          onChange={(e) => setName(e.target.value)}
        />
      </Field>
      <Field label={t('col.description')}>
        <textarea
          className={ui.input}
          value={description}
          onChange={(e) => setDescription(e.target.value)}
        />
      </Field>
    </Modal>
  );
}

export function CollectionsPage() {
  const { t } = useI18n();
  const collections = useCollections();
  const navigate = useNavigate();
  const [creating, setCreating] = useState(false);
  return (
    <div className={s.page}>
      <div className={s.head}>
        <h1 className={s.title}>
          {t('col.title')}
          {collections.data && <span className={s.count}>{collections.data.length}</span>}
        </h1>
        <Button variant="primary" icon="plus" onClick={() => setCreating(true)}>
          {t('col.new')}
        </Button>
      </div>
      <ErrorBox error={collections.error} />
      {collections.data?.length === 0 && <p className={s.empty}>{t('col.empty')}</p>}
      <div className={s.grid}>
        {collections.data?.map((c) => (
          <Link key={c.id} to={`/collections/${c.id}`} className={s.card}>
            <Preview
              fileId={c.cover_file_id}
              category="other"
              className={s.cover}
              version={c.updated_at}
            />
            <div className={s.body}>
              <span className={s.name}>{c.name}</span>
              <span className={s.meta}>{t('col.items', { count: c.item_count })}</span>
            </div>
          </Link>
        ))}
      </div>
      {creating && (
        <CollectionDialog
          onClose={(c) => {
            setCreating(false);
            if (c) navigate(`/collections/${c.id}`);
          }}
        />
      )}
    </div>
  );
}

/** Grid with HTML5 drag & drop reordering (manual order of a collection). */
function SortableGrid({
  items,
  card,
  onReorder,
}: {
  items: DesignSummary[];
  card: (d: DesignSummary) => ReactNode;
  onReorder: (ids: number[]) => void;
}) {
  const { t } = useI18n();
  const [dragId, setDragId] = useState<number | null>(null);
  const [overId, setOverId] = useState<number | null>(null);
  const drop = (targetId: number) => {
    if (dragId === null || dragId === targetId) return;
    const ids = items.map((d) => d.id).filter((id) => id !== dragId);
    ids.splice(ids.indexOf(targetId), 0, dragId);
    onReorder(ids);
  };
  return (
    <div className={gridStyles.grid} title={t('col.reorderHint')}>
      {items.map((d) => (
        <div
          key={d.id}
          draggable
          className={`${s.sortable} ${dragId === d.id ? s.dragging : ''} ${overId === d.id && dragId !== d.id ? s.dropBefore : ''}`}
          onDragStart={(e) => {
            setDragId(d.id);
            e.dataTransfer.effectAllowed = 'move';
          }}
          onDragEnd={() => {
            setDragId(null);
            setOverId(null);
          }}
          onDragOver={(e) => {
            e.preventDefault();
            setOverId(d.id);
          }}
          onDrop={(e) => {
            e.preventDefault();
            drop(d.id);
            setDragId(null);
            setOverId(null);
          }}
        >
          {card(d)}
        </div>
      ))}
    </div>
  );
}

function quoteName(n: string): string {
  return `col:"${n}"`;
}

export function CollectionPage() {
  const { id } = useParams();
  const cid = Number(id);
  const { t } = useI18n();
  const navigate = useNavigate();
  const qc = useQueryClient();
  const invalidate = useInvalidateDesigns();
  const [params] = useSearchParams();
  const [dialog, setDialog] = useState<'edit' | 'delete' | null>(null);
  const collection = useQuery({
    queryKey: ['collection', cid],
    queryFn: () => api.get<Collection>(`/collections/${cid}`),
  });
  const c = collection.data;
  if (!c)
    return (
      <div className={s.page}>
        <ErrorBox error={collection.error} />
      </div>
    );

  const manual = (params.get('sort') ?? 'manual') === 'manual' && !params.get('q');
  const refresh = () => {
    qc.invalidateQueries({ queryKey: ['collection', cid] });
    invalidate();
  };

  return (
    <>
      <Browse
        key={c.name}
        base={quoteName(c.name)}
        title={c.name}
        hide={{ collections: true }}
        sorts={['manual', 'relevance', 'name', 'added', 'modified']}
        defaultSort="manual"
        header={
          <div className={ui.row}>
            <span className={s.meta}>{t('col.items', { count: c.item_count })}</span>
            {c.description && (
              <p className={s.desc} style={{ flex: 1 }}>
                {c.description}
              </p>
            )}
            <Button small icon="edit" onClick={() => setDialog('edit')}>
              {t('common.edit')}
            </Button>
            <Button small variant="ghost" icon="trash" onClick={() => setDialog('delete')}>
              {t('col.delete')}
            </Button>
          </div>
        }
        selectionActions={(ids, clear) => (
          <>
            <Button
              small
              icon="minus"
              onClick={async () => {
                await api.post(`/collections/${cid}/items/remove`, { design_ids: ids });
                clear();
                refresh();
              }}
            >
              {t('col.removeFrom')}
            </Button>
            {ids.length === 1 && (
              <Button
                small
                icon="image"
                onClick={async () => {
                  await api.patch(`/collections/${cid}`, { cover_design_id: ids[0] });
                  clear();
                  refresh();
                }}
              >
                {t('col.setCover')}
              </Button>
            )}
          </>
        )}
        renderItems={
          manual
            ? (items, card) => (
                <SortableGrid
                  items={items}
                  card={card}
                  onReorder={async (ids) => {
                    await api.put(`/collections/${cid}/order`, { design_ids: ids });
                    refresh();
                  }}
                />
              )
            : undefined
        }
      />
      {dialog === 'edit' && (
        <CollectionDialog
          collection={c}
          onClose={() => {
            setDialog(null);
            refresh();
          }}
        />
      )}
      {dialog === 'delete' && (
        <Confirm
          title={t('col.delete')}
          text={t('col.deleteConfirm', { name: c.name })}
          confirmLabel={t('common.delete')}
          danger
          onClose={() => setDialog(null)}
          onConfirm={async () => {
            await api.del(`/collections/${cid}`);
            invalidate();
            navigate('/collections');
          }}
        />
      )}
    </>
  );
}
