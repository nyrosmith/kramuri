import type { CSSProperties, MouseEvent } from 'react';
import s from './CategoryBar.module.css';
import { catColor } from './Preview';
import { useI18n } from '../i18n';
import type { Category, Facets, Query } from '../api/types';

/** Category tabs above the results. Click: only this category; Ctrl/⌘/Shift: several. */
export function CategoryBar({
  query,
  facets,
  categories,
  onChange,
}: {
  query: Query;
  facets: Facets;
  categories: Category[];
  onChange: (q: Query) => void;
}) {
  const { t, catName } = useI18n();
  const counts = new Map(facets.categories.map((f) => [f.value, f.count]));
  const selected = query.categories;
  const shown = categories.filter((c) => (counts.get(c.id) ?? 0) > 0 || selected.includes(c.id));
  if (shown.length === 0) return null;

  const pick = (id: string, e: MouseEvent) => {
    const multi = e.ctrlKey || e.metaKey || e.shiftKey;
    let next: string[];
    if (multi) {
      next = selected.includes(id) ? selected.filter((x) => x !== id) : [...selected, id];
    } else {
      next = selected.length === 1 && selected[0] === id ? [] : [id];
    }
    onChange({
      ...query,
      categories: next,
      not_categories: query.not_categories.filter((x) => !next.includes(x)),
    });
  };

  return (
    <div
      className={s.bar}
      role="tablist"
      aria-label={t('facets.categories')}
      title={t('cats.multiHint')}
    >
      <button
        type="button"
        role="tab"
        aria-selected={selected.length === 0}
        className={`${s.tab} ${selected.length === 0 ? s.active : ''}`}
        onClick={() => onChange({ ...query, categories: [] })}
      >
        {t('cats.all')}
        <span className={s.count}>{facets.all_categories}</span>
      </button>
      {shown.map((c) => {
        const active = selected.includes(c.id);
        return (
          <button
            key={c.id}
            type="button"
            role="tab"
            aria-selected={active}
            className={`${s.tab} ${active ? s.active : ''}`}
            onClick={(e) => pick(c.id, e)}
          >
            <span className={s.dot} style={{ '--dot': catColor(c.id) } as CSSProperties} />
            {catName(c.id)}
            <span className={s.count}>{counts.get(c.id) ?? 0}</span>
          </button>
        );
      })}
    </div>
  );
}
