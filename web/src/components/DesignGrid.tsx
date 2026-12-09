import { useEffect, useRef, useState } from 'react';
import type { CSSProperties } from 'react';
import { Link } from 'react-router';
import s from './DesignGrid.module.css';
import { Preview, catColor } from './Preview';
import { Icon } from './Icon';
import { useI18n } from '../i18n';
import type { DesignSummary } from '../api/types';
import { requestThumbnail } from '../three/thumbnail';
import { api } from '../api/client';

export function DesignCard({
  d,
  selected,
  selecting,
  onToggleSelect,
  onToggleFavorite,
  onClientPreview,
  observe,
  typeInfo,
}: {
  d: DesignSummary;
  selected: boolean;
  selecting: boolean;
  onToggleSelect: (id: number, range: boolean) => void;
  onToggleFavorite: (d: DesignSummary) => void;
  onClientPreview: () => void;
  observe: (el: Element | null, id: number) => void;
  typeInfo: (fileType: string) => { label: string; category: string };
}) {
  const { t, catName } = useI18n();
  const ref = useRef<HTMLElement>(null);

  useEffect(() => {
    observe(ref.current, d.id);
    return () => observe(null, d.id);
  }, [observe, d.id]);

  useEffect(() => {
    if (d.client_render) {
      requestThumbnail(d.client_render.file_id, d.client_render.file_type, onClientPreview);
    }
  }, [d.client_render, onClientPreview]);

  const allMissing = d.missing_count > 0 && d.missing_count === d.file_count;
  return (
    <article
      ref={ref}
      className={`${s.card} ${selected ? s.selected : ''} ${selecting ? s.selecting : ''}`}
    >
      <Link to={`/designs/${d.id}`} className={s.thumbLink} tabIndex={-1} aria-hidden>
        <Preview
          fileId={d.cover_file_id}
          category={d.icon_category}
          className={s.thumb}
          version={d.updated_at}
        />
      </Link>
      <div className={s.overlay}>
        <button
          type="button"
          className={`${s.check} ${selected ? s.on : ''}`}
          aria-pressed={selected}
          aria-label={t('card.select')}
          onClick={(e) => onToggleSelect(d.id, e.shiftKey)}
        >
          {selected && <Icon name="check" />}
        </button>
        <button
          type="button"
          className={`${s.fav} ${d.favorite ? s.on : ''}`}
          aria-pressed={d.favorite}
          aria-label={d.favorite ? t('card.unfavorite') : t('card.favorite')}
          onClick={() => onToggleFavorite(d)}
        >
          <Icon name="star" filled={d.favorite} />
        </button>
      </div>
      <div className={s.body}>
        <Link to={`/designs/${d.id}`} className={s.name} title={d.name}>
          {d.name}
        </Link>
        <div className={s.meta}>
          {/* File formats tell more than category dots: "SVG", "LightBurn", "STL" … */}
          {d.types.slice(0, 3).map((ft) => {
            const info = typeInfo(ft);
            return (
              <span
                key={ft}
                className={s.type}
                style={{ '--dot': catColor(info.category) } as CSSProperties}
                title={catName(info.category)}
              >
                {info.label}
              </span>
            );
          })}
          {d.types.length > 3 && <span className={s.more}>+{d.types.length - 3}</span>}
          {allMissing ? (
            <span className={s.badge}>{t('card.missing')}</span>
          ) : d.missing_count > 0 ? (
            <span className={s.badge}>{t('card.missingSome', { count: d.missing_count })}</span>
          ) : d.duplicate_files > 0 ? (
            <span className={s.badge}>
              {d.duplicate_files >= d.file_count
                ? t('card.fullCopy')
                : d.duplicate_files === 1
                  ? t('card.duplicateFile')
                  : t('card.duplicateFiles', { count: d.duplicate_files })}
            </span>
          ) : null}
        </div>
      </div>
    </article>
  );
}

/** Reports visible design ids to the server so their previews are generated first. */
class VisibleReporter {
  private visible = new Set<number>();
  private elements = new Map<Element, number>();
  private timer: number | undefined;
  private io: IntersectionObserver | null =
    typeof IntersectionObserver === 'undefined'
      ? null
      : new IntersectionObserver((entries) => {
          for (const e of entries) {
            const id = this.elements.get(e.target);
            if (id === undefined) continue;
            if (e.isIntersecting) this.visible.add(id);
            else this.visible.delete(id);
          }
          this.flush();
        });

  private flush() {
    window.clearTimeout(this.timer);
    this.timer = window.setTimeout(() => {
      api.post('/queue/visible', { design_ids: [...this.visible] }).catch(() => {});
    }, 400);
  }

  observe = (el: Element | null, id: number) => {
    if (el) {
      this.elements.set(el, id);
      this.io?.observe(el);
      return;
    }
    for (const [e, i] of this.elements) {
      if (i === id) {
        this.io?.unobserve(e);
        this.elements.delete(e);
        this.visible.delete(id);
      }
    }
  };

  disconnect() {
    this.io?.disconnect();
    window.clearTimeout(this.timer);
  }
}

export function useVisibleReporter() {
  const [reporter] = useState(() => new VisibleReporter());
  useEffect(() => () => reporter.disconnect(), [reporter]);
  return reporter.observe;
}

export function InfiniteSentinel({ onVisible }: { onVisible: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const io = new IntersectionObserver((e) => e[0]?.isIntersecting && onVisible(), {
      rootMargin: '600px',
    });
    io.observe(el);
    return () => io.disconnect();
  }, [onVisible]);
  return <div ref={ref} className={s.sentinel} />;
}

export const gridStyles = s;
