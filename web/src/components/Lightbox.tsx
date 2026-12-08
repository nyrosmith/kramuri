import { useEffect, useRef, useState } from 'react';
import s from './Lightbox.module.css';
import { Icon } from './Icon';
import { Preview, previewUrl } from './Preview';
import { useI18n } from '../i18n';
import type { FileInfo } from '../api/types';

/** Raster images are shown in full resolution (the original); everything else as preview. */
const ORIGINAL_TYPES = ['jpeg', 'png', 'webp'];

function originalUrl(f: FileInfo): string | null {
  return f.downloadable && ORIGINAL_TYPES.includes(f.file_type)
    ? `/api/files/${f.id}/download`
    : null;
}

function Slide({ f, version }: { f: FileInfo; version?: number }) {
  const { t } = useI18n();
  const original = originalUrl(f);
  const [loaded, setLoaded] = useState<string | null>(null);
  if (f.preview_status !== 'ready' && !original) {
    return (
      <Preview
        fileId={null}
        category={f.category}
        label={f.viewable_3d ? t('gallery.only3d') : undefined}
        className={s.placeholder}
      />
    );
  }
  return (
    <div className={s.slide}>
      {/* The preview shows at once; the original fades in over it when loaded. */}
      {f.preview_status === 'ready' && (
        <img className={s.img} src={previewUrl(f.id, version)} alt="" draggable={false} />
      )}
      {original && (
        <img
          className={`${s.img} ${s.original} ${loaded === original ? s.loaded : ''}`}
          src={original}
          alt={f.name}
          draggable={false}
          onLoad={() => setLoaded(original)}
        />
      )}
    </div>
  );
}

/** Full-screen gallery: arrows, ←/→, swipe, Esc or a click beside the image closes it. */
export function Lightbox({
  items,
  index,
  version,
  onIndex,
  onClose,
}: {
  items: FileInfo[];
  index: number;
  version?: number;
  onIndex: (i: number) => void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const close = useRef<HTMLButtonElement>(null);
  const touchX = useRef<number | null>(null);
  const n = items.length;
  const f = items[index];
  const go = (dir: 1 | -1) => n > 1 && onIndex((index + dir + n) % n);

  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    close.current?.focus();
    const overflow = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    return () => {
      document.body.style.overflow = overflow;
      previous?.focus();
    };
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
      else if (e.key === 'ArrowLeft' && n > 1) onIndex((index - 1 + n) % n);
      else if (e.key === 'ArrowRight' && n > 1) onIndex((index + 1) % n);
      else return;
      e.preventDefault();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [index, n, onIndex, onClose]);

  // Neighbours in the background, so stepping through feels instant.
  useEffect(() => {
    for (const i of [index + 1, index - 1]) {
      const g = items[(i + n) % n];
      const src =
        g && (originalUrl(g) ?? (g.preview_status === 'ready' ? previewUrl(g.id, version) : null));
      if (src) new Image().src = src;
    }
  }, [index, items, n, version]);

  if (!f) return null;
  return (
    <div
      className={s.overlay}
      role="dialog"
      aria-modal="true"
      aria-label={f.name}
      onClick={(e) => e.target === e.currentTarget && onClose()}
      onTouchStart={(e) => {
        touchX.current = e.touches[0].clientX;
      }}
      onTouchEnd={(e) => {
        const start = touchX.current;
        touchX.current = null;
        if (start === null) return;
        const dx = e.changedTouches[0].clientX - start;
        if (Math.abs(dx) > 40) go(dx < 0 ? 1 : -1);
      }}
    >
      <div className={s.bar}>
        <div className={s.title}>
          <span className={s.name}>{f.name}</span>
          {n > 1 && (
            <span className={s.count}>
              {index + 1} / {n}
            </span>
          )}
        </div>
        {f.downloadable && (
          <a
            className={s.tool}
            href={`/api/files/${f.id}/download`}
            download
            title={t('detail.download')}
            aria-label={t('detail.download')}
          >
            <Icon name="download" />
          </a>
        )}
        <button
          ref={close}
          type="button"
          className={s.tool}
          title={`${t('common.close')} (Esc)`}
          aria-label={t('common.close')}
          onClick={onClose}
        >
          <Icon name="close" />
        </button>
      </div>
      <div className={s.stage} onClick={(e) => e.target === e.currentTarget && onClose()}>
        <Slide key={f.id} f={f} version={version} />
      </div>
      {n > 1 && (
        <>
          <button
            type="button"
            className={`${s.nav} ${s.prev}`}
            aria-label={t('gallery.prev')}
            title={`${t('gallery.prev')} (←)`}
            onClick={() => go(-1)}
          >
            <Icon name="back" />
          </button>
          <button
            type="button"
            className={`${s.nav} ${s.next}`}
            aria-label={t('gallery.next')}
            title={`${t('gallery.next')} (→)`}
            onClick={() => go(1)}
          >
            <Icon name="forward" />
          </button>
        </>
      )}
    </div>
  );
}
