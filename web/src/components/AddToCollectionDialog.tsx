import { useState } from 'react';
import { Modal } from './Modal';
import { Button, ErrorBox, Field, ui } from './ui';
import { useI18n } from '../i18n';
import { api } from '../api/client';
import { useCollections, useInvalidateDesigns } from '../lib/hooks';
import type { Collection } from '../api/types';

export function AddToCollectionDialog({
  designIds,
  onClose,
}: {
  designIds: number[];
  onClose: () => void;
}) {
  const { t } = useI18n();
  const collections = useCollections();
  const invalidate = useInvalidateDesigns();
  const [name, setName] = useState('');
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);

  const addTo = async (c: Collection) => {
    setBusy(true);
    try {
      await api.post(`/collections/${c.id}/items`, { design_ids: designIds });
      invalidate();
      onClose();
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  const create = async () => {
    setBusy(true);
    try {
      const c = await api.post<Collection>('/collections', { name: name.trim() });
      await addTo(c);
    } catch (e) {
      setError(e);
      setBusy(false);
    }
  };

  return (
    <Modal title={t('col.addTo')} onClose={onClose}>
      <ErrorBox error={error} />
      <div className={ui.row}>
        {collections.data?.map((c) => (
          <Button key={c.id} icon="stack" disabled={busy} onClick={() => addTo(c)}>
            {c.name} <span className={ui.muted}>({c.item_count})</span>
          </Button>
        ))}
      </div>
      <form
        className={ui.row}
        onSubmit={(e) => {
          e.preventDefault();
          if (name.trim()) create();
        }}
      >
        <Field label={t('col.new')}>
          <input className={ui.input} value={name} onChange={(e) => setName(e.target.value)} />
        </Field>
        <Button type="submit" variant="primary" icon="plus" disabled={busy || !name.trim()}>
          {t('col.create')}
        </Button>
      </form>
    </Modal>
  );
}
