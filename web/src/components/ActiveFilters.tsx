import s from './ActiveFilters.module.css';
import { Icon } from './Icon';
import { useI18n } from '../i18n';
import type { TKey } from '../i18n';
import type { FileType, Query } from '../api/types';
import { clearFilters } from '../query/format';

interface Chip {
  key: string;
  label: string;
  negative: boolean;
  remove: (q: Query) => Query;
}

/** Active filters as removable chips (the search field shows the same as syntax). */
export function ActiveFilters({
  query,
  types,
  hide,
  onChange,
}: {
  query: Query;
  types: FileType[];
  hide?: { favorite?: boolean; collections?: boolean };
  onChange: (q: Query) => void;
}) {
  const { t, catName } = useI18n();
  const typeLabel = (id: string) => types.find((x) => x.id === id)?.label ?? id;
  const chips: Chip[] = [];
  const list = (
    inc: 'categories' | 'types' | 'libraries' | 'collections' | 'folders',
    exc: 'not_categories' | 'not_types' | 'not_libraries' | 'not_collections' | 'not_folders',
    incKey: TKey,
    excKey: TKey,
    label: (v: string) => string = (v) => v,
  ) => {
    query[inc].forEach((v) =>
      chips.push({
        key: `${inc}:${v}`,
        label: t(incKey, { v: label(v) }),
        negative: false,
        remove: (q) => ({ ...q, [inc]: q[inc].filter((x) => x !== v) }),
      }),
    );
    query[exc].forEach((v) =>
      chips.push({
        key: `${exc}:${v}`,
        label: t(excKey, { v: label(v) }),
        negative: true,
        remove: (q) => ({ ...q, [exc]: q[exc].filter((x) => x !== v) }),
      }),
    );
  };
  // Included categories are shown by the category bar; only exclusions need a chip.
  query.not_categories.forEach((v) =>
    chips.push({
      key: `not_categories:${v}`,
      label: t('chips.notCategory', { v: catName(v) }),
      negative: true,
      remove: (q) => ({ ...q, not_categories: q.not_categories.filter((x) => x !== v) }),
    }),
  );
  query.tags.forEach((group, i) =>
    chips.push({
      key: `tags:${i}`,
      label: t('chips.tag', { v: group.join(` ${t('chips.or')} `) }),
      negative: false,
      remove: (q) => ({ ...q, tags: q.tags.filter((_, j) => j !== i) }),
    }),
  );
  query.not_tags.forEach((v) =>
    chips.push({
      key: `not_tags:${v}`,
      label: t('chips.notTag', { v }),
      negative: true,
      remove: (q) => ({ ...q, not_tags: q.not_tags.filter((x) => x !== v) }),
    }),
  );
  list('folders', 'not_folders', 'chips.folder', 'chips.notFolder');
  list('types', 'not_types', 'chips.type', 'chips.notType', typeLabel);
  list('libraries', 'not_libraries', 'chips.library', 'chips.notLibrary');
  if (!hide?.collections)
    list('collections', 'not_collections', 'chips.collection', 'chips.notCollection');
  const flag = (key: 'favorite' | 'missing' | 'duplicates', on: TKey, off: TKey) => {
    const v = query[key];
    if (v === null || (key === 'favorite' && hide?.favorite)) return;
    chips.push({
      key,
      label: t(v ? on : off),
      negative: !v,
      remove: (q) => ({ ...q, [key]: null }),
    });
  };
  flag('favorite', 'chips.favorite', 'chips.notFavorite');
  flag('missing', 'chips.missing', 'chips.notMissing');
  flag('duplicates', 'chips.duplicates', 'chips.notDuplicates');

  if (chips.length === 0) return null;
  return (
    <div className={s.row}>
      {chips.map((c) => (
        <button
          key={c.key}
          type="button"
          className={`${s.chip} ${c.negative ? s.negative : ''}`}
          aria-label={t('chips.remove', { v: c.label })}
          onClick={() => onChange(c.remove(query))}
        >
          {c.label}
          <span className={s.x} aria-hidden>
            <Icon name="close" size="0.9em" />
          </span>
        </button>
      ))}
      {chips.length > 1 && (
        <button type="button" className={s.clear} onClick={() => onChange(clearFilters(query))}>
          {t('chips.clear')}
        </button>
      )}
    </div>
  );
}
