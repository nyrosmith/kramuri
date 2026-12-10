import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { Link, useNavigate, useSearchParams } from 'react-router';
import { useQueryClient } from '@tanstack/react-query';
import s from './Browse.module.css';
import {
  DesignCard,
  InfiniteSentinel,
  gridStyles,
  useVisibleReporter,
} from '../components/DesignGrid';
import { FacetPanel } from '../components/Facets';
import { CategoryBar } from '../components/CategoryBar';
import { ActiveFilters } from '../components/ActiveFilters';
import { Icon } from '../components/Icon';
import { Button, ErrorBox, ui } from '../components/ui';
import { Confirm } from '../components/Modal';
import { BulkTagsDialog } from '../components/BulkTagsDialog';
import { AddToCollectionDialog } from '../components/AddToCollectionDialog';
import { UploadDialog } from '../components/UploadDialog';
import { useI18n } from '../i18n';
import { useCatalog, useInvalidateDesigns, useSearch } from '../lib/hooks';
import { clearFilters, emptyQuery, formatQuery, hasFilters } from '../query/format';
import { api } from '../api/client';
import type { DesignSummary, Query, Sort } from '../api/types';

export interface BrowseProps {
  /** Fixed context in search syntax (e.g. `fav:ja`), not shown in the search field. */
  base?: string;
  title?: string;
  hide?: { favorite?: boolean; collections?: boolean };
  sorts?: Sort[];
  defaultSort?: Sort;
  header?: ReactNode;
  /** Extra actions for the current selection (e.g. "remove from collection"). */
  selectionActions?: (ids: number[], clear: () => void) => ReactNode;
  /** Shown instead of "no designs found" while nothing is searched (e.g. no favorites yet). */
  empty?: string;
  /** Replaces the grid (e.g. sortable collection view). */
  renderItems?: (items: DesignSummary[], card: (d: DesignSummary) => ReactNode) => ReactNode;
}

const DEFAULT_SORTS: Sort[] = ['relevance', 'name', 'added', 'modified'];

export function Browse({
  base = '',
  title,
  hide,
  sorts = DEFAULT_SORTS,
  defaultSort,
  header,
  selectionActions,
  empty,
  renderItems,
}: BrowseProps) {
  const { t, lang, catName } = useI18n();
  const [params, setParams] = useSearchParams();
  const navigate = useNavigate();
  const q = params.get('q') ?? '';
  const sort = (params.get('sort') as Sort | null) ?? defaultSort ?? null;
  const [input, setInput] = useState(q);
  const [showFacets, setShowFacets] = useState(false);
  const [showHelp, setShowHelp] = useState(false);
  const [selected, setSelected] = useState<number[]>([]);
  const lastClicked = useRef<number | null>(null);
  const [dialog, setDialog] = useState<'tags' | 'merge' | 'collection' | 'upload' | null>(null);
  const catalog = useCatalog();
  const invalidate = useInvalidateDesigns();
  const qc = useQueryClient();
  const observe = useVisibleReporter();

  const search = useSearch(q, sort, lang, base);
  const pages = search.data?.pages;
  const items = useMemo(() => pages?.flatMap((p) => p.items) ?? [], [pages]);
  const first = pages?.[0];

  // Keep the field in sync when navigation changes the query (facets, sidebar).
  const [shownQ, setShownQ] = useState(q);
  if (shownQ !== q) {
    setShownQ(q);
    setInput(q);
  }

  const setQuery = useCallback(
    (next: string, replace = true) => {
      const p = new URLSearchParams(params);
      if (next) p.set('q', next);
      else p.delete('q');
      setParams(p, { replace });
    },
    [params, setParams],
  );

  // Live search while typing.
  useEffect(() => {
    if (input === q) return;
    const h = window.setTimeout(() => setQuery(input.trim()), 350);
    return () => window.clearTimeout(h);
  }, [input, q, setQuery]);

  const applyQuery = (next: Query) => setQuery(formatQuery(next, lang), false);

  const toggleSelect = (id: number, range: boolean) => {
    setSelected((sel) => {
      if (range && lastClicked.current !== null) {
        const a = items.findIndex((d) => d.id === lastClicked.current);
        const b = items.findIndex((d) => d.id === id);
        if (a >= 0 && b >= 0) {
          const ids = items.slice(Math.min(a, b), Math.max(a, b) + 1).map((d) => d.id);
          return [...new Set([...sel, ...ids])];
        }
      }
      lastClicked.current = id;
      return sel.includes(id) ? sel.filter((x) => x !== id) : [...sel, id];
    });
  };

  const toggleFavorite = async (d: DesignSummary) => {
    if (d.favorite) await api.del(`/designs/${d.id}/favorite`);
    else await api.put(`/designs/${d.id}/favorite`);
    invalidate();
  };

  const onClientPreview = useCallback(() => {
    qc.invalidateQueries({ queryKey: ['designs'] });
  }, [qc]);

  const merge = async () => {
    const r = await api.post<{ design_id: number }>('/designs/merge', { design_ids: selected });
    setSelected([]);
    setDialog(null);
    invalidate();
    navigate(`/designs/${r.design_id}`);
  };

  const heading = useMemo(() => {
    if (title) return title;
    const qq = first?.query;
    // A plain category view ("kat:laser") is titled with the category name.
    if (
      qq?.categories.length === 1 &&
      formatQuery(qq, lang) === formatQuery({ ...emptyQuery(), categories: qq.categories }, lang)
    ) {
      return catName(qq.categories[0]);
    }
    return t('nav.all');
  }, [title, first, lang, catName, t]);

  const isEmptyInstance = !base && !q && catalog.data?.total === 0;
  if (isEmptyInstance) {
    return (
      <div className={s.empty}>
        <h1 className={s.emptyTitle}>{t('empty.title')}</h1>
        <p className={s.emptyText}>{t('empty.text')}</p>
        <div className={ui.row}>
          <Link to="/libraries?add=1">
            <Button variant="primary" icon="folder" tabIndex={-1}>
              {t('empty.addLibrary')}
            </Button>
          </Link>
          <Button icon="upload" onClick={() => setDialog('upload')}>
            {t('empty.upload')}
          </Button>
        </div>
        {dialog === 'upload' && <UploadDialog onClose={() => setDialog(null)} />}
      </div>
    );
  }

  const typeInfo = (id: string) => {
    const ft = catalog.data?.types.find((x) => x.id === id);
    return { label: ft?.label ?? id, category: ft?.category ?? 'other' };
  };

  const card = (d: DesignSummary) => (
    <DesignCard
      key={d.id}
      d={d}
      selected={selected.includes(d.id)}
      selecting={selected.length > 0}
      onToggleSelect={toggleSelect}
      onToggleFavorite={toggleFavorite}
      onClientPreview={onClientPreview}
      observe={observe}
      typeInfo={typeInfo}
    />
  );

  return (
    <div className={`${s.page} ${showFacets ? s.showFacets : ''}`}>
      <header className={s.top}>
        <div className={s.titleRow}>
          <h1 className={s.title}>{heading}</h1>
          {first && (
            <span className={s.count}>
              {first.total === 1 ? t('search.result') : t('search.results', { count: first.total })}
            </span>
          )}
          <span style={{ flex: 1 }} />
          <Button icon="upload" onClick={() => setDialog('upload')}>
            {t('nav.upload')}
          </Button>
        </div>
        {header}
        <form
          className={s.searchRow}
          role="search"
          onSubmit={(e) => {
            e.preventDefault();
            setQuery(input.trim(), false);
          }}
        >
          <label className={s.search}>
            <span className={ui.srOnly}>{t('search.placeholder')}</span>
            <Icon name="search" className={s.searchIcon} />
            <input
              className={s.searchInput}
              type="search"
              value={input}
              placeholder={t('search.placeholder')}
              onChange={(e) => setInput(e.target.value)}
              spellCheck={false}
              autoComplete="off"
            />
          </label>
          <Button
            variant="ghost"
            icon="help"
            aria-label={t('search.helpToggle')}
            title={t('search.helpToggle')}
            aria-expanded={showHelp}
            onClick={() => setShowHelp((v) => !v)}
          />
          <select
            className={s.select}
            aria-label={t('search.sort')}
            value={
              sort ??
              // Relevance only means something with search words; filters alone sort by name.
              ((first?.query.text.length ?? 0) > 0
                ? 'relevance'
                : sorts.includes('manual')
                  ? 'manual'
                  : 'name')
            }
            onChange={(e) => {
              const p = new URLSearchParams(params);
              p.set('sort', e.target.value);
              setParams(p, { replace: true });
            }}
          >
            {sorts.map((x) => (
              <option key={x} value={x}>
                {t(`sort.${x}`)}
              </option>
            ))}
          </select>
          <Button
            className={s.filterToggle}
            icon="filter"
            aria-expanded={showFacets}
            onClick={() => setShowFacets((v) => !v)}
          >
            {showFacets ? t('facets.hide') : t('facets.show')}
          </Button>
        </form>
        {showHelp && <p className={ui.hint}>{t('search.help')}</p>}
        {first && (
          <>
            <CategoryBar
              query={first.query}
              facets={first.facets}
              categories={catalog.data?.categories ?? []}
              onChange={applyQuery}
            />
            <ActiveFilters
              query={first.query}
              types={catalog.data?.types ?? []}
              hide={hide}
              onChange={applyQuery}
            />
          </>
        )}
      </header>

      <div className={s.content}>
        <aside className={s.facets}>
          {first && (
            <FacetPanel
              query={first.query}
              facets={first.facets}
              types={catalog.data?.types ?? []}
              hide={hide}
              onChange={applyQuery}
            />
          )}
        </aside>
        <section className={s.results} aria-busy={search.isFetching}>
          <ErrorBox error={search.error} />
          {first?.suggestion && (
            <p className={s.suggestion}>
              {t('search.didYouMean')}{' '}
              <a
                href={`?q=${encodeURIComponent(first.suggestion)}`}
                onClick={(e) => {
                  e.preventDefault();
                  setQuery(first.suggestion!, false);
                }}
              >
                {first.suggestion}
              </a>
              ?
            </p>
          )}
          {first && first.total === 0 && (
            <div className={s.none}>
              <p>{empty && !q ? empty : t('search.noResults')}</p>
              {q && <p className={ui.hint}>{t('search.noResultsHint')}</p>}
              <div className={ui.row} style={{ justifyContent: 'center' }}>
                {hasFilters(first.query) && (
                  <Button onClick={() => applyQuery(clearFilters(first.query))}>
                    {t('chips.clear')}
                  </Button>
                )}
                {first.query.text.length + first.query.not_text.length > 0 && (
                  <Button
                    variant="ghost"
                    onClick={() => applyQuery({ ...first.query, text: [], not_text: [] })}
                  >
                    {t('search.clearText')}
                  </Button>
                )}
              </div>
            </div>
          )}
          {renderItems ? (
            renderItems(items, card)
          ) : (
            <div className={gridStyles.grid}>{items.map(card)}</div>
          )}
          {search.hasNextPage && (
            <InfiniteSentinel
              onVisible={() => {
                if (!search.isFetchingNextPage) search.fetchNextPage();
              }}
            />
          )}
        </section>
      </div>

      {selected.length > 0 && (
        <div className={s.selectionBar} role="toolbar">
          <span className={s.selectionCount}>
            {t('selection.count', { count: selected.length })}
          </span>
          <Button small icon="tag" onClick={() => setDialog('tags')}>
            {t('selection.tags')}
          </Button>
          <Button small icon="stack" onClick={() => setDialog('collection')}>
            {t('selection.addToCollection')}
          </Button>
          {selected.length > 1 && (
            <Button small icon="merge" onClick={() => setDialog('merge')}>
              {t('selection.merge')}
            </Button>
          )}
          {selectionActions?.(selected, () => setSelected([]))}
          <span style={{ flex: 1 }} />
          <Button small variant="ghost" onClick={() => setSelected(items.map((d) => d.id))}>
            {t('selection.selectAll')}
          </Button>
          <Button small variant="ghost" icon="close" onClick={() => setSelected([])}>
            {t('selection.clear')}
          </Button>
        </div>
      )}

      {dialog === 'tags' && (
        <BulkTagsDialog
          designs={items.filter((d) => selected.includes(d.id))}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog === 'collection' && (
        <AddToCollectionDialog designIds={selected} onClose={() => setDialog(null)} />
      )}
      {dialog === 'merge' && (
        <Confirm
          title={t('selection.merge')}
          text={t('selection.mergeConfirm', { count: selected.length })}
          confirmLabel={t('selection.merge')}
          onConfirm={merge}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog === 'upload' && <UploadDialog onClose={() => setDialog(null)} />}
    </div>
  );
}
