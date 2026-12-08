import { useState } from 'react';
import type { CSSProperties } from 'react';
import s from './Preview.module.css';
import { Icon, categoryIcon } from './Icon';

export function catColor(category: string): string {
  return `var(--color-cat-${category.replace('_', '-')})`;
}

/** `r=2`: previews used to be cached for a day without revalidation; the new parameter
 *  makes browsers ignore those old entries (file ids can be reused). */
export function previewUrl(fileId: number, version?: number | string): string {
  return `/api/files/${fileId}/preview?r=2${version ? `&v=${version}` : ''}`;
}

/** Cover or file preview on the grid "mat"; falls back to the category icon. */
export function Preview({
  fileId,
  category,
  label,
  version,
  className,
  alt = '',
}: {
  fileId: number | null;
  category: string;
  label?: string;
  version?: number | string;
  className?: string;
  alt?: string;
}) {
  const [failed, setFailed] = useState<string | null>(null);
  const url = fileId !== null ? previewUrl(fileId, version) : null;
  const showImage = url !== null && failed !== url;
  return (
    <div className={`${s.mat} ${className ?? ''}`}>
      {showImage ? (
        <img
          className={s.img}
          src={url}
          alt={alt}
          loading="lazy"
          decoding="async"
          onError={() => setFailed(url)}
        />
      ) : (
        <div className={s.icon} style={{ '--cat-color': catColor(category) } as CSSProperties}>
          <Icon name={categoryIcon(category)} size="100%" className={s.iconGlyph} />
          {label && <span className={s.label}>{label}</span>}
        </div>
      )}
    </div>
  );
}
