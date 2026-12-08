import { useState } from 'react';
import { Modal } from './Modal';
import { TagInput } from './TagInput';
import { Button, ErrorBox, Field, ui } from './ui';
import { useI18n } from '../i18n';
import { api } from '../api/client';
import { useInvalidateDesigns } from '../lib/hooks';
import type { DesignSummary } from '../api/types';

/** Add/remove tags on several designs at once. */
export function BulkTagsDialog({
  designs,
  onClose,
}: {
  designs: DesignSummary[];
  onClose: () => void;
}) {
  const { t } = useI18n();
  const invalidate = useInvalidateDesigns();
  const [add, setAdd] = useState<string[]>([]);
  const [remove, setRemove] = useState<string[]>([]);
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  // Tags present on any selected design, most common first.
  const counts = new Map<string, number>();
  designs.forEach((d) => d.tags.forEach((tag) => counts.set(tag, (counts.get(tag) ?? 0) + 1)));
  const existing = [...counts.entries()].sort((a, b) => b[1] - a[1]);

  const save = async () => {
    setBusy(true);
    try {
      await api.post('/designs/tags', { design_ids: designs.map((d) => d.id), add, remove });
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
      title={t('tags.bulkTitle', { count: designs.length })}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>{t('common.cancel')}</Button>
          <Button
            variant="primary"
            disabled={busy || (!add.length && !remove.length)}
            onClick={save}
          >
            {t('common.save')}
          </Button>
        </>
      }
    >
      <ErrorBox error={error} />
      <Field label={t('tags.bulkAdd')}>
        <TagInput
          value={add}
          onAdd={(tag) => setAdd((a) => [...a, tag])}
          onRemove={(tag) => setAdd((a) => a.filter((x) => x !== tag))}
        />
      </Field>
      {existing.length > 0 && (
        <Field label={t('tags.bulkRemove')}>
          <div className={ui.row}>
            {existing.map(([tag, n]) => (
              <Button
                key={tag}
                small
                variant={remove.includes(tag) ? 'danger' : 'default'}
                aria-pressed={remove.includes(tag)}
                onClick={() =>
                  setRemove((r) => (r.includes(tag) ? r.filter((x) => x !== tag) : [...r, tag]))
                }
              >
                {tag} ({n})
              </Button>
            ))}
          </div>
        </Field>
      )}
    </Modal>
  );
}
