import { useState } from 'react';
import { Link } from 'react-router';
import type { ReactNode } from 'react';
import s from './Facets.module.css';
import { Icon } from './Icon';
import { ui } from './ui';
import { useI18n } from '../i18n';
import type { Facets as FacetData, FacetValue, FileType, Query } from '../api/types';
import {
  listState,
  setTagMode,
  tagMode,
  tagState,
  toggleExclude,
  toggleInclude,
  toggleTagExclude,
  toggleTagInclude,
} from '../query/format';
import type { ListPair, ValueState } from '../query/format';
import { fuzzyFilter } from '../lib/fuzzy';
import { useLibraries, useUserSettings } from '../lib/hooks';

function Row({
  label,
  title,
  count,
  state,
  onInclude,
  onExclude,
}: {
  label: string;
  title?: string;
  count: number;
  state: ValueState;
  onInclude: () => void;
  onExclude: () => void;
}) {
  const { t } = useI18n();
  return (
    <div className={s.row}>
      <label
        className={`${s.check} ${state === 'include' ? s.included : ''} ${state === 'exclude' ? s.excluded : ''}`}
        title={title}
      >
        <input type="checkbox" checked={state === 'include'} onChange={onInclude} />
        <span className={s.label}>{label}</span>
        <span className={s.count}>{count}</span>
      </label>
      <button
        type="button"
        className={`${s.exclude} ${state === 'exclude' ? s.on : ''}`}
        aria-pressed={state === 'exclude'}
        aria-label={t('facets.exclude', { v: label })}
        title={t('facets.exclude', { v: label })}
        onClick={onExclude}
      >
        <Icon name="minus" size="1em" />
      </button>
    </div>
  );
}

function Group({
  title,
  selected,
  defaultOpen,
  children,
}: {
  title: string;
  selected: number;
  defaultOpen?: boolean;
  children: ReactNode;
}) {
  return (
    <details className={s.group} open={defaultOpen || selected > 0}>
      <summary className={s.summary}>
        <Icon name="forward" size="0.9em" className={s.chevron} />
        {title}
        {selected > 0 && <span className={s.badge}>{selected}</span>}
      </summary>
      {children}
    </details>
  );
}

/** Values with the selected ones first (also those without hits in the current results). */
function withSelected(list: FacetValue[], selected: string[]): FacetValue[] {
  const present = new Set(list.map((f) => f.value));
  const extra = selected.filter((v) => !present.has(v)).map((value) => ({ value, count: 0 }));
  const all = [...list, ...extra];
  return [
    ...all.filter((f) => selected.includes(f.value)),
    ...all.filter((f) => !selected.includes(f.value)),
  ];
}

function Items({ items, limit = 8 }: { items: ReactNode[]; limit?: number }) {
  const [all, setAll] = useState(false);
  const { t } = useI18n();
  return (
    <div className={s.items}>
      {all ? items : items.slice(0, limit)}
      {items.length > limit && (
        <button type="button" className={s.more} onClick={() => setAll((a) => !a)}>
          {all ? t('facets.less') : t('facets.more', { count: items.length - limit })}
        </button>
      )}
    </div>
  );
}

/** Filter column. Every change produces a new query structure; the page formats it into
 *  the search syntax, so field, chips and filters always agree. */
export function FacetPanel({
  query,
  facets,
  types,
  hide,
  onChange,
}: {
  query: Query;
  facets: FacetData;
  types: FileType[];
  hide?: { favorite?: boolean; collections?: boolean };
  onChange: (q: Query) => void;
}) {
  const { t } = useI18n();
  const settings = useUserSettings();
  const managedName = useLibraries().data?.find((l) => l.kind === 'managed')?.name;
  // Off by default; an active folder filter keeps it visible so it can be changed.
  const showFolders =
    settings.data?.show_folder_facet === true ||
    query.folders.length + query.not_folders.length > 0;
  const [tagFilter, setTagFilter] = useState('');
  const typeLabel = (id: string) => types.find((x) => x.id === id)?.label ?? id;

  const listGroup = (
    pair: ListPair,
    title: string,
    values: FacetValue[],
    label: (v: string) => string = (v) => v,
  ) => {
    const [inc, exc] = pair;
    const selected = [...query[inc], ...query[exc]];
    const list = withSelected(values, selected);
    if (list.length === 0) return null;
    return (
      <Group title={title} selected={selected.length}>
        <Items
          items={list.map((f) => (
            <Row
              key={f.value}
              label={label(f.value)}
              title={f.value}
              count={f.count}
              state={listState(query, pair, f.value)}
              onInclude={() => onChange(toggleInclude(query, pair, f.value))}
              onExclude={() => onChange(toggleExclude(query, pair, f.value))}
            />
          ))}
        />
      </Group>
    );
  };

  const includedTags = query.tags.flat();
  const selectedTags = [...includedTags, ...query.not_tags];
  const tagValues = withSelected(facets.tags, selectedTags);
  const visibleTags = tagFilter.trim()
    ? fuzzyFilter(tagFilter, tagValues, (f) => f.value, 50)
    : tagValues;

  const flag = (key: 'favorite' | 'missing' | 'duplicates', label: string, count: number) => {
    const v = query[key];
    if (count === 0 && v === null) return null;
    const state: ValueState = v === true ? 'include' : v === false ? 'exclude' : 'off';
    return (
      <Row
        key={key}
        label={label}
        count={count}
        state={state}
        onInclude={() => onChange({ ...query, [key]: v === true ? null : true })}
        onExclude={() => onChange({ ...query, [key]: v === false ? null : false })}
      />
    );
  };
  const flags = [
    hide?.favorite ? null : flag('favorite', t('facets.favorite'), facets.favorite),
    flag('missing', t('facets.missing'), facets.missing),
    flag('duplicates', t('facets.duplicates'), facets.duplicates),
  ].filter(Boolean);
  const flagsSelected = [query.favorite, query.missing, query.duplicates].filter(
    (x) => x !== null,
  ).length;

  return (
    <div className={s.panel} aria-label={t('facets.title')}>
      {tagValues.length > 0 && (
        <Group title={t('facets.tags')} selected={selectedTags.length} defaultOpen>
          {tagValues.length > 8 && (
            <input
              className={`${ui.input} ${s.search}`}
              type="search"
              value={tagFilter}
              placeholder={t('facets.searchTags')}
              aria-label={t('facets.searchTags')}
              onChange={(e) => setTagFilter(e.target.value)}
            />
          )}
          {includedTags.length > 1 && (
            <div className={s.mode}>
              {t('facets.modeLabel')}
              <span className={s.segmented} role="group">
                <button
                  type="button"
                  aria-pressed={tagMode(query) === 'all'}
                  onClick={() => onChange(setTagMode(query, 'all'))}
                >
                  {t('facets.modeAll')}
                </button>
                <button
                  type="button"
                  aria-pressed={tagMode(query) === 'any'}
                  onClick={() => onChange(setTagMode(query, 'any'))}
                >
                  {t('facets.modeAny')}
                </button>
              </span>
            </div>
          )}
          <Items
            limit={10}
            items={visibleTags.map((f) => (
              <Row
                key={f.value}
                label={f.value}
                count={f.count}
                state={tagState(query, f.value)}
                onInclude={() => onChange(toggleTagInclude(query, f.value))}
                onExclude={() => onChange(toggleTagExclude(query, f.value))}
              />
            ))}
          />
        </Group>
      )}
      {showFolders &&
        listGroup(
          ['folders', 'not_folders'],
          t('facets.folders'),
          facets.folders,
          (v) => v.split('/').pop() ?? v,
        )}
      {listGroup(['types', 'not_types'], t('facets.types'), facets.types, typeLabel)}
      {facets.libraries.length + query.libraries.length > 1 &&
        listGroup(['libraries', 'not_libraries'], t('facets.libraries'), facets.libraries, (v) =>
          v === managedName ? t('lib.managedShort') : v,
        )}
      {!hide?.collections &&
        listGroup(['collections', 'not_collections'], t('facets.collections'), facets.collections)}
      {flags.length > 0 && (
        <Group title={t('facets.status')} selected={flagsSelected}>
          <div className={s.items}>{flags}</div>
          {facets.duplicates > 0 && (
            <Link to="/duplicates" className={s.more}>
              {t('facets.manageDuplicates')} →
            </Link>
          )}
        </Group>
      )}
    </div>
  );
}
