import { useEffect, useRef } from 'react';
import { useQuery } from '@tanstack/react-query';
import s from './GroupingChooser.module.css';
import { ErrorBox } from './ui';
import { Icon } from './Icon';
import { useI18n } from '../i18n';
import type { TKey } from '../i18n';
import { api } from '../api/client';
import type {
  Grouping,
  GroupingOption,
  GroupingPreview,
  GroupingPreviewRequest,
} from '../api/types';

export const GROUPINGS: Grouping[] = ['auto', 'stem', 'folder', 'tree'];
/** For a single folder also "this folder is one design". */
export const FOLDER_GROUPINGS: Grouping[] = [...GROUPINGS, 'whole'];

/**
 * One example folder, grouped by every strategy: the folder the setting applies to, two
 * loose motifs (one in two formats) and a project folder with photos. Per row the design
 * it ends up in, per strategy (index into the group colours).
 */
const EXAMPLE: {
  depth: number;
  name: TKey | string;
  folder?: boolean;
  groups?: Record<Grouping, number>;
}[] = [
  { depth: 0, name: 'grouping.example.root', folder: true },
  {
    depth: 1,
    name: 'grouping.example.fox',
    groups: { auto: 0, stem: 0, folder: 0, tree: 0, whole: 0 },
  },
  {
    depth: 1,
    name: 'grouping.example.foxLaser',
    groups: { auto: 0, stem: 0, folder: 0, tree: 0, whole: 0 },
  },
  {
    depth: 1,
    name: 'grouping.example.hare',
    groups: { auto: 1, stem: 1, folder: 0, tree: 0, whole: 0 },
  },
  { depth: 1, name: 'grouping.example.project', folder: true },
  {
    depth: 2,
    name: 'grouping.example.lamp',
    groups: { auto: 2, stem: 2, folder: 1, tree: 0, whole: 0 },
  },
  { depth: 2, name: 'grouping.example.photos', folder: true },
  { depth: 3, name: '1.jpg', groups: { auto: 2, stem: 3, folder: 2, tree: 0, whole: 0 } },
];

/** Group colours: the category tokens, cycled. */
const DOT_COLORS = ['vector', 'cad', 'mesh', 'image'];

/** Small picture of what a strategy does to the example folder (decorative). */
function Example({ g }: { g: Grouping }) {
  const { t, fmtNumber } = useI18n();
  const designs = new Set(EXAMPLE.flatMap((r) => (r.groups ? [r.groups[g]] : []))).size;
  return (
    <span className={s.example} aria-hidden="true">
      {EXAMPLE.map((r, i) => (
        <span key={i} className={s.exampleRow} style={{ paddingInlineStart: `${r.depth}em` }}>
          {r.folder ? (
            <Icon name="folder" size="1em" />
          ) : (
            <span
              className={s.dot}
              style={{ background: `var(--color-cat-${DOT_COLORS[r.groups![g]]})` }}
            />
          )}
          <span className={r.folder ? s.exampleFolder : undefined}>
            {r.name.startsWith('grouping.') ? t(r.name as TKey) : r.name}
          </span>
        </span>
      ))}
      <span className={s.exampleSum}>= {t('grouping.designs', { count: fmtNumber(designs) })}</span>
    </span>
  );
}

export function groupingTitle(t: (k: TKey) => string, g: Grouping): string {
  return t(`grouping.${g}.title` as TKey);
}

function Stats({ o }: { o: GroupingOption }) {
  const { t, fmtNumber } = useI18n();
  return (
    <>
      <span className={s.count}>{t('grouping.designs', { count: fmtNumber(o.designs) })}</span>
      {o.single_file_designs > 0 && (
        <span className={s.meta}>
          {t('grouping.singles', { count: fmtNumber(o.single_file_designs) })}
        </span>
      )}
      {o.largest[0] && o.largest[0].files > 1 && (
        <ul className={s.largest} aria-label={t('grouping.largest')}>
          {o.largest
            .filter((g) => g.files > 1)
            .map((g) => (
              <li key={`${g.folder}/${g.name}`} title={g.sample.join('\n')}>
                <span className={s.groupName}>{g.name}</span>
                <span className={s.meta}>{fmtNumber(g.files)}</span>
              </li>
            ))}
        </ul>
      )}
      {o.warnings.map((w) => (
        <span key={w.kind} className={s.warning}>
          {t(
            `grouping.warn.${w.kind}` as TKey,
            Object.fromEntries(
              Object.entries(w).map(([k, v]) => [k, typeof v === 'number' ? fmtNumber(v) : v]),
            ),
          )}
        </span>
      ))}
    </>
  );
}

/**
 * The grouping options as cards with a preview of the designs each would create
 * (count, largest designs, warnings) and a recommendation.
 */
export function GroupingChooser({
  request,
  value,
  onChange,
  autoSelect,
  options = GROUPINGS,
}: {
  /** What to analyse; `null` = nothing yet (no folder chosen). */
  request: GroupingPreviewRequest | null;
  value: Grouping;
  onChange: (g: Grouping) => void;
  /** Take over the recommendation until the user picks an option. */
  autoSelect?: boolean;
  options?: Grouping[];
}) {
  const { t, fmtNumber } = useI18n();
  const preview = useQuery({
    queryKey: ['grouping-preview', request],
    queryFn: () => api.post<GroupingPreview>('/libraries/grouping-preview', request),
    enabled: request !== null,
    retry: false,
    staleTime: 60_000,
  });
  const picked = useRef(false);
  const recommended = preview.data?.recommended;
  useEffect(() => {
    if (autoSelect && !picked.current && recommended) onChange(recommended);
  }, [autoSelect, recommended, onChange]);

  return (
    <div className={s.wrap}>
      <div className={s.status} aria-live="polite">
        {preview.isFetching
          ? t('grouping.analysing')
          : preview.data &&
            t(preview.data.truncated ? 'grouping.truncated' : 'grouping.analysed', {
              count: fmtNumber(preview.data.files),
            })}
      </div>
      <div className={s.cards} role="radiogroup">
        {options.map((g) => {
          const o = preview.data?.options.find((x) => x.strategy === g);
          return (
            <label key={g} className={`${s.card} ${value === g ? s.selected : ''}`}>
              <input
                type="radio"
                className={s.radio}
                name={`grouping-${request?.folder ?? ''}`}
                checked={value === g}
                onChange={() => {
                  picked.current = true;
                  onChange(g);
                }}
              />
              <span className={s.head}>
                <span className={s.title}>{groupingTitle(t, g)}</span>
                {recommended === g && <span className={s.badge}>{t('grouping.recommended')}</span>}
              </span>
              <span className={s.desc}>{t(`grouping.${g}.desc` as TKey)}</span>
              <Example g={g} />
              <span className={s.fits}>{t(`grouping.${g}.fits` as TKey)}</span>
              {o && !preview.isFetching && <Stats o={o} />}
            </label>
          );
        })}
      </div>
      <ErrorBox error={preview.error} />
    </div>
  );
}
