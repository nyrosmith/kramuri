import { useRef, useState } from 'react';
import { useNavigate } from 'react-router';
import s from './UploadDialog.module.css';
import { Modal } from './Modal';
import { Icon } from './Icon';
import { Button, ErrorBox, Field, ui } from './ui';
import { useI18n } from '../i18n';
import { useInvalidateDesigns } from '../lib/hooks';
import { uploadFiles } from '../lib/upload';

/** Upload of single/multiple files or a ZIP into the managed library. With `designId`
 *  the files are added to that design. */
export function UploadDialog({ designId, onClose }: { designId?: number; onClose: () => void }) {
  const { t, fmtBytes } = useI18n();
  const navigate = useNavigate();
  const invalidate = useInvalidateDesigns();
  const input = useRef<HTMLInputElement>(null);
  const [files, setFiles] = useState<File[]>([]);
  const [name, setName] = useState('');
  const [dragging, setDragging] = useState(false);
  const [progress, setProgress] = useState<number | null>(null);
  const [error, setError] = useState<unknown>(null);

  const start = () => {
    setError(null);
    setProgress(0);
    uploadFiles({ files, designId, name: name.trim() || undefined, onProgress: setProgress })
      .then((r) => {
        invalidate();
        onClose();
        if (r.design_ids.length === 1 && r.design_ids[0] !== designId) {
          navigate(`/designs/${r.design_ids[0]}`);
        }
      })
      .catch(setError)
      .finally(() => setProgress(null));
  };

  const hasZip = files.some((f) => f.name.toLowerCase().endsWith('.zip'));
  return (
    <Modal
      title={designId ? t('detail.addFiles') : t('upload.title')}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>{t('common.cancel')}</Button>
          <Button
            variant="primary"
            icon="upload"
            disabled={files.length === 0 || progress !== null}
            onClick={start}
          >
            {t('upload.start')}
          </Button>
        </>
      }
    >
      <ErrorBox error={error} />
      <div
        className={`${s.drop} ${dragging ? s.dragging : ''}`}
        onDragOver={(e) => {
          e.preventDefault();
          setDragging(true);
        }}
        onDragLeave={() => setDragging(false)}
        onDrop={(e) => {
          e.preventDefault();
          setDragging(false);
          setFiles((f) => [...f, ...Array.from(e.dataTransfer.files)]);
        }}
      >
        <Icon name="upload" size="2rem" />
        <span>{t('upload.drop')}</span>
        <Button onClick={() => input.current?.click()}>{t('upload.choose')}</Button>
        <input
          ref={input}
          type="file"
          multiple
          hidden
          onChange={(e) => setFiles((f) => [...f, ...Array.from(e.target.files ?? [])])}
        />
      </div>
      {files.length > 0 && (
        <ul className={s.list}>
          {files.map((f, i) => (
            <li key={`${f.name}-${i}`}>
              <span>{f.name}</span>
              <span className={ui.muted}>{fmtBytes(f.size)}</span>
            </li>
          ))}
        </ul>
      )}
      {hasZip && <p className={ui.hint}>{t('upload.zipHint')}</p>}
      {!designId && !hasZip && files.length > 1 && (
        <Field label={t('upload.designName')}>
          <input className={ui.input} value={name} onChange={(e) => setName(e.target.value)} />
        </Field>
      )}
      {progress !== null && (
        <div className={s.progress} role="progressbar" aria-valuenow={Math.round(progress * 100)}>
          <div className={s.bar} style={{ width: `${progress * 100}%` }} />
        </div>
      )}
    </Modal>
  );
}
