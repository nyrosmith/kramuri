import { useState } from 'react';
import { Link } from 'react-router';
import s from './Tags.module.css';
import { Button, ErrorBox, Field, ui } from '../components/ui';
import { Modal } from '../components/Modal';
import { useI18n } from '../i18n';
import { useInvalidateDesigns, useTags } from '../lib/hooks';
import { api } from '../api/client';
import type { TagCount } from '../api/types';

/** Rename a tag; renaming onto an existing tag merges both. */
function RenameDialog({
  tag,
  all,
  onClose,
}: {
  tag: TagCount;
  all: TagCount[];
  onClose: () => void;
}) {
  const { t } = useI18n();
  const invalidate = useInvalidateDesigns();
  const [to, setTo] = useState(tag.name);
  const [error, setError] = useState<unknown>(null);
  const target = to.trim().toLowerCase();
  const merges = target !== tag.name && all.some((x) => x.name === target);
  const save = async () => {
    try {
      await api.post('/tags/rename', { from: tag.name, to });
      invalidate();
      onClose();
    } catch (e) {
      setError(e);
    }
  };
  return (
    <Modal
      title={`${t('common.rename')}: ${tag.name}`}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>{t('common.cancel')}</Button>
          <Button variant="primary" disabled={!target || target === tag.name} onClick={save}>
            {merges ? t('tags.mergeInto') : t('common.rename')}
          </Button>
        </>
      }
    >
      <ErrorBox error={error} />
      <Field label={t('tags.renameTo')}>
        <input
          className={ui.input}
          value={to}
          autoFocus
          list="tag-names"
          onChange={(e) => setTo(e.target.value)}
        />
        <datalist id="tag-names">
          {all.map((x) => (
            <option key={x.name} value={x.name} />
          ))}
        </datalist>
      </Field>
      {merges && (
        <p className={ui.notice}>
          {t('tags.mergeInto')} „{target}“
        </p>
      )}
    </Modal>
  );
}

export function TagsPage() {
  const { t, lang } = useI18n();
  const tags = useTags();
  const [rename, setRename] = useState<TagCount | null>(null);
  return (
    <div className={s.page}>
      <h1 className={s.title}>{t('tags.manage')}</h1>
      <ErrorBox error={tags.error} />
      {tags.data?.length === 0 && <p className={ui.muted}>{t('tags.empty')}</p>}
      <ul className={s.list}>
        {tags.data?.map((tag) => (
          <li key={tag.name} className={s.item}>
            <Link
              className={s.name}
              to={`/?q=${encodeURIComponent(`tag:${/[\s,":]/.test(tag.name) ? `"${tag.name}"` : tag.name}`)}`}
            >
              {tag.name}
            </Link>
            <span className={s.count}>
              {t('tags.count', { count: tag.count.toLocaleString(lang) })}
            </span>
            <Button small variant="ghost" icon="edit" onClick={() => setRename(tag)}>
              {t('common.rename')}
            </Button>
          </li>
        ))}
      </ul>
      {rename && (
        <RenameDialog tag={rename} all={tags.data ?? []} onClose={() => setRename(null)} />
      )}
    </div>
  );
}
