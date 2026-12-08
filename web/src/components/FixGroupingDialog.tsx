import { Fragment, useState } from 'react';
import type { ReactNode } from 'react';
import { keepPreviousData, useQuery } from '@tanstack/react-query';
import { Link, useNavigate } from 'react-router';
import s from './FixGrouping.module.css';
import { Modal } from './Modal';
import { Preview } from './Preview';
import { Icon } from './Icon';
import type { IconName } from './Icon';
import { Button, ErrorBox, ui } from './ui';
import { FOLDER_GROUPINGS, groupingTitle } from './GroupingChooser';
import { useI18n } from '../i18n';
import type { TKey } from '../i18n';
import { api } from '../api/client';
import { useInvalidateDesigns } from '../lib/hooks';
import type {
  DesignDetail,
  FileInfo,
  FolderDiff,
  FolderDiffGroup,
  FolderInfo,
  Grouping,
  Neighbour,
  SearchResponse,
  SplitPreview,
} from '../api/types';

type Step = 'choose' | 'missing' | 'toomuch' | 'folder';

const dirOf = (rel: string) => rel.split('/').slice(0, -1);

/** Deepest folder that contains all files (as path segments). */
function commonFolder(files: FileInfo[]): string[] {
  const dirs = files.map((f) => dirOf(f.rel_path));
  const first = dirs[0] ?? [];
  let n = first.length;
  for (const d of dirs) {
    let i = 0;
    while (i < n && i < d.length && d[i] === first[i]) i++;
    n = i;
  }
  return first.slice(0, n);
}

/** External files of the library holding most of the design's files. */
function mainLibraryFiles(d: DesignDetail): FileInfo[] {
  const external = d.files.filter((f) => f.library_kind === 'external');
  const counts = new Map<number, number>();
  external.forEach((f) => counts.set(f.library_id, (counts.get(f.library_id) ?? 0) + 1));
  const lib = [...counts].sort((a, b) => b[1] - a[1])[0]?.[0];
  return external.filter((f) => f.library_id === lib);
}

/** Can the grouping of this design be corrected (files in an external library)? */
export function canFixGrouping(d: DesignDetail): boolean {
  return d.files.some((f) => f.library_kind === 'external');
}

/** Group colours: the category tokens, cycled (only an accent; groups are also boxed). */
const GROUP_COLORS = ['vector', 'cad', 'mesh', 'machine-code', 'image', 'document'];
const groupColor = (i: number) => `var(--color-cat-${GROUP_COLORS[i % GROUP_COLORS.length]})`;

/** One line explaining why the files form a design, with the way to correct it. */
export function OriginLine({ d, onFix }: { d: DesignDetail; onFix: () => void }) {
  const { t, fmtNumber } = useI18n();
  const navigate = useNavigate();
  const invalidate = useInvalidateDesigns();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const o = d.origin;
  const folder = o.folder || t('origin.root');
  const text = (() => {
    switch (o.kind) {
      case 'tree':
        return t(o.strategy === 'auto' ? 'origin.tree' : 'origin.treeWhole', { folder });
      case 'split':
        return t('origin.split', { folder });
      case 'stem':
        return t('origin.stem', { folder, name: o.name ?? '' });
      case 'folder':
        return t('origin.folder', { folder });
      case 'manual':
        return t('origin.manual');
      case 'managed':
        return t('origin.managed');
    }
  })();
  const automatic = o.kind !== 'manual' && o.kind !== 'managed' && o.strategy;
  const pinned = d.files.filter((f) => f.assignment === 'manual' && f.library_kind === 'external');

  const unpinAll = async () => {
    setBusy(true);
    setError(null);
    try {
      const r = await api.post<{ design_id: number | null }>(`/designs/${d.id}/unpin`, {
        file_ids: pinned.map((f) => f.id),
      });
      invalidate();
      if (r.design_id && r.design_id !== d.id)
        navigate(`/designs/${r.design_id}`, { replace: true });
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className={s.origin}>
      <Icon name={o.kind === 'manual' ? 'merge' : 'folder'} size="0.95em" />
      <span className={s.originText}>
        {text}
        {automatic && (
          <span className={s.originRule}>
            {' · '}
            {groupingTitle(t, o.strategy!)}
            {', '}
            {o.rule_folder !== null
              ? t('origin.rule', { folder: o.rule_folder })
              : t('origin.default')}
          </span>
        )}
        {o.manual_files > 0 && o.kind !== 'manual' && (
          <span className={s.originRule}>
            {' · '}
            {t('origin.manualFiles', { count: fmtNumber(o.manual_files) })}
          </span>
        )}
      </span>
      {pinned.length > 0 && (
        <button type="button" className={s.linkButton} disabled={busy} onClick={unpinAll}>
          {t('origin.unpinAll')}
        </button>
      )}
      <button type="button" className={s.linkButton} onClick={onFix}>
        {t('origin.wrong')}
      </button>
      <ErrorBox error={error} />
    </div>
  );
}

/**
 * Correction of a design's grouping, starting from the problem: missing files (merge),
 * too many files (split), or the folder rule is wrong (folder setting with before/after).
 * The first two change only this design, the rule changes the folder for good.
 */
export function FixGroupingDialog({
  d,
  onClose,
  initial = 'choose',
}: {
  d: DesignDetail;
  onClose: () => void;
  initial?: Step;
}) {
  const { t } = useI18n();
  const [step, setStep] = useState<Step>(initial);
  const title = step === 'choose' ? t('fix.title') : t(`fix.${step}.title` as TKey);
  const back =
    step !== 'choose' ? (
      <Button variant="ghost" icon="back" onClick={() => setStep('choose')}>
        {t('fix.back')}
      </Button>
    ) : null;
  const toRule = () => setStep('folder');

  switch (step) {
    case 'missing':
      return <MissingStep d={d} title={title} back={back} onClose={onClose} onRule={toRule} />;
    case 'toomuch':
      return <TooMuchStep d={d} title={title} back={back} onClose={onClose} onRule={toRule} />;
    case 'folder':
      return <FolderStep d={d} title={title} back={back} onClose={onClose} />;
    default:
      return <ChooseStep d={d} onPick={setStep} onClose={onClose} />;
  }
}

function ChooseStep({
  d,
  onPick,
  onClose,
}: {
  d: DesignDetail;
  onPick: (s: Step) => void;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const cards: { step: Step; icon: IconName; scope: TKey }[] = [
    { step: 'missing', icon: 'merge', scope: 'fix.scope.design' },
    { step: 'toomuch', icon: 'split', scope: 'fix.scope.design' },
    { step: 'folder', icon: 'folder', scope: 'fix.scope.folder' },
  ];
  return (
    <Modal title={t('fix.title')} onClose={onClose} wide>
      <div className={s.stack}>
        <p className={s.question}>{t('fix.question', { name: d.name })}</p>
        <div className={s.choices}>
          {cards.map((c) => (
            <button
              key={c.step}
              type="button"
              className={s.choice}
              disabled={
                (c.step === 'toomuch' && d.files.length < 2) ||
                (c.step === 'folder' && !canFixGrouping(d))
              }
              onClick={() => onPick(c.step)}
            >
              <span className={s.choiceHead}>
                <Icon name={c.icon} />
                <span className={s.choiceTitle}>{t(`fix.${c.step}.title` as TKey)}</span>
              </span>
              <span className={s.choiceDesc}>{t(`fix.${c.step}.desc` as TKey)}</span>
              <span className={`${s.scope} ${c.step === 'folder' ? s.scopeWide : ''}`}>
                {t(c.scope)}
              </span>
            </button>
          ))}
        </div>
      </div>
    </Modal>
  );
}

interface StepProps {
  d: DesignDetail;
  title: string;
  back: ReactNode;
  onClose: () => void;
}

/** A merge candidate: from the neighbourhood or from the search. */
interface Candidate {
  id: number;
  name: string;
  cover_file_id: number | null;
  icon_category: string;
  file_count: number;
  updated_at: number;
  neighbour?: Neighbour;
}

function MissingStep({ d, title, back, onClose, onRule }: StepProps & { onRule: () => void }) {
  const { t, lang, fmtNumber } = useI18n();
  const invalidate = useInvalidateDesigns();
  const [text, setText] = useState('');
  const [picked, setPicked] = useState<Candidate[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const q = text.trim();
  const neighbours = useQuery({
    queryKey: ['neighbours', d.id, d.updated_at],
    queryFn: () => api.get<Neighbour[]>(`/designs/${d.id}/neighbours`),
  });
  const results = useQuery({
    queryKey: ['merge-candidates', q, lang],
    queryFn: () =>
      api.get<SearchResponse>(`/designs?${new URLSearchParams({ q, limit: '30', lang })}`),
    enabled: q !== '',
    placeholderData: keepPreviousData,
  });
  const items: Candidate[] = q
    ? (results.data?.items ?? []).filter((x) => x.id !== d.id)
    : (neighbours.data ?? []).map((n) => ({ ...n, neighbour: n }));
  const loaded = q ? results.isSuccess : neighbours.isSuccess;
  const isPicked = (id: number) => picked.some((p) => p.id === id);
  const toggle = (x: Candidate) =>
    setPicked((p) => (isPicked(x.id) ? p.filter((y) => y.id !== x.id) : [...p, x]));
  const allNearby = !q && items.length > 1 && items.every((x) => isPicked(x.id));
  const where = (n: Neighbour) => {
    const folder = n.folder.split('/').pop() || t('origin.root');
    return t(`fix.near.${n.relation}` as TKey, { folder });
  };

  const merge = async () => {
    setBusy(true);
    setError(null);
    try {
      await api.post('/designs/merge', {
        design_ids: [d.id, ...picked.map((p) => p.id)],
        target_id: d.id,
      });
      invalidate();
      onClose();
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      title={title}
      onClose={onClose}
      wide
      footer={
        <>
          {back}
          <span className={s.grow} />
          <Button onClick={onClose}>{t('common.cancel')}</Button>
          <Button
            variant="primary"
            icon="merge"
            disabled={busy || picked.length === 0}
            onClick={merge}
          >
            {t('fix.missing.apply', { count: fmtNumber(picked.length) })}
          </Button>
        </>
      }
    >
      <div className={s.stack}>
        <p className={ui.hint}>{t('fix.missing.text', { name: d.name })}</p>
        <input
          className={ui.input}
          type="search"
          autoFocus
          placeholder={t('fix.missing.search')}
          value={text}
          onChange={(e) => setText(e.target.value)}
        />
        {!q && <p className={ui.hint}>{t('fix.missing.nearby')}</p>}
        {loaded && items.length === 0 && (
          <p className={ui.muted}>{t(q ? 'fix.missing.none' : 'fix.missing.noneNearby')}</p>
        )}
        <ul className={s.list}>
          {items.map((x) => (
            <li key={x.id}>
              <label className={`${s.item} ${isPicked(x.id) ? s.itemPicked : ''}`}>
                <input type="checkbox" checked={isPicked(x.id)} onChange={() => toggle(x)} />
                <Preview
                  className={s.thumb}
                  fileId={x.cover_file_id}
                  category={x.icon_category}
                  version={x.updated_at}
                />
                <span className={s.main}>
                  <span className={s.name}>{x.name}</span>
                  <span className={s.meta}>
                    {t('fix.folder.filesShort', { count: fmtNumber(x.file_count) })}
                    {x.neighbour && ` · ${where(x.neighbour)}`}
                  </span>
                </span>
                {x.neighbour?.similar && <span className={s.similar}>{t('fix.near.similar')}</span>}
              </label>
            </li>
          ))}
        </ul>
        {allNearby && (
          <div className={ui.notice}>
            {t('fix.missing.allHint')}{' '}
            <button type="button" className={s.linkButton} onClick={onRule}>
              {t('fix.toRule')}
            </button>
          </div>
        )}
        <ErrorBox error={error ?? results.error ?? neighbours.error} />
      </div>
    </Modal>
  );
}

type SplitMode = 'name' | 'each' | 'pick';

function TooMuchStep({ d, title, back, onClose, onRule }: StepProps & { onRule: () => void }) {
  const { t, fmtNumber } = useI18n();
  const invalidate = useInvalidateDesigns();
  const preview = useQuery({
    queryKey: ['split-preview', d.id, d.updated_at],
    queryFn: () => api.get<SplitPreview>(`/designs/${d.id}/split-preview`),
  });
  const byName = preview.data?.by_name ?? [];
  const nameUseful = byName.length > 1;
  const [mode, setMode] = useState<SplitMode | null>(null);
  const effective: SplitMode = mode ?? (preview.isSuccess && !nameUseful ? 'pick' : 'name');
  const [checked, setChecked] = useState<number[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const fileById = new Map(d.files.map((f) => [f.id, f]));

  const groups: number[][] =
    effective === 'name'
      ? byName.map((g) => g.file_ids)
      : effective === 'each'
        ? d.files.map((f) => [f.id])
        : checked.length > 0 && checked.length < d.files.length
          ? [d.files.filter((f) => !checked.includes(f.id)).map((f) => f.id), checked]
          : [];
  const valid = groups.length > 1;

  const apply = async () => {
    setBusy(true);
    setError(null);
    try {
      // The first group covers the rest of the design and stays.
      await api.post(`/designs/${d.id}/split`, { groups });
      invalidate();
      onClose();
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  const modes: { m: SplitMode; label: TKey; desc?: string; disabled?: boolean }[] = [
    {
      m: 'name',
      label: 'fix.toomuch.byName',
      desc:
        preview.isSuccess && !nameUseful
          ? t('fix.toomuch.byNameNone')
          : t('fix.toomuch.byNameDesc'),
      disabled: !nameUseful,
    },
    { m: 'each', label: 'fix.toomuch.each' },
    { m: 'pick', label: 'fix.toomuch.pick', desc: t('fix.toomuch.pickDesc') },
  ];

  const shown = groups.slice(0, 12);
  return (
    <Modal
      title={title}
      onClose={onClose}
      wide
      footer={
        <>
          {back}
          <span className={s.grow} />
          <Button onClick={onClose}>{t('common.cancel')}</Button>
          <Button variant="primary" icon="split" disabled={busy || !valid} onClick={apply}>
            {t('fix.toomuch.apply')}
          </Button>
        </>
      }
    >
      <div className={s.stack}>
        <div className={s.modes} role="radiogroup">
          {modes.map(({ m, label, desc, disabled }) => (
            <label key={m} className={`${s.mode} ${disabled ? s.modeDisabled : ''}`}>
              <input
                type="radio"
                name="split-mode"
                checked={effective === m}
                disabled={disabled}
                onChange={() => setMode(m)}
              />
              <span className={s.main}>
                <span className={s.name}>
                  {t(label)}
                  {m === 'name' && nameUseful && <span className={s.meta}> → {byName.length}</span>}
                </span>
                {desc && <span className={s.meta}>{desc}</span>}
              </span>
            </label>
          ))}
        </div>

        {effective === 'pick' ? (
          <ul className={s.list}>
            {d.files.map((f) => (
              <li key={f.id}>
                <label className={`${s.fileRow} ${checked.includes(f.id) ? s.itemPicked : ''}`}>
                  <input
                    type="checkbox"
                    checked={checked.includes(f.id)}
                    onChange={(e) =>
                      setChecked((c) =>
                        e.target.checked ? [...c, f.id] : c.filter((x) => x !== f.id),
                      )
                    }
                  />
                  <span className={s.path}>{f.rel_path}</span>
                </label>
              </li>
            ))}
          </ul>
        ) : (
          <>
            {valid && (
              <p className={s.result}>
                {t('fix.toomuch.result', { count: fmtNumber(groups.length) })}
              </p>
            )}
            <ol className={s.groups}>
              {shown.map((g, i) => (
                <li
                  key={g.join('-')}
                  className={s.group}
                  style={{ borderInlineStartColor: groupColor(i) }}
                >
                  <span className={s.groupLabel}>
                    {i === 0 ? t('fix.toomuch.stays') : t('fix.toomuch.new')}
                  </span>
                  <span className={s.groupFiles}>
                    {g.map((id) => fileById.get(id)?.name ?? id).join(', ')}
                  </span>
                </li>
              ))}
            </ol>
            {groups.length > shown.length && (
              <p className={ui.muted}>
                {t('fix.folder.more', { count: fmtNumber(groups.length - shown.length) })}
              </p>
            )}
          </>
        )}
        {canFixGrouping(d) && (
          <div className={ui.notice}>
            {t('fix.toomuch.collectionHint')}{' '}
            <button type="button" className={s.linkButton} onClick={onRule}>
              {t('fix.toRule')}
            </button>
          </div>
        )}
        <ErrorBox error={error ?? preview.error} />
      </div>
    </Modal>
  );
}

function FolderStep({ d, title, back, onClose }: StepProps) {
  const { t, fmtNumber } = useI18n();
  const navigate = useNavigate();
  const invalidate = useInvalidateDesigns();
  const files = mainLibraryFiles(d);
  const anchor = files[0];
  const libId = anchor?.library_id;
  const segments = commonFolder(files);
  const [depth, setDepth] = useState(segments.length);
  const folder = segments.slice(0, depth).join('/');
  const folders = useQuery({
    queryKey: ['library-folders', libId],
    queryFn: () => api.get<FolderInfo[]>(`/libraries/${libId}/folders`),
    enabled: libId !== undefined,
  });
  const info = folders.data?.find((f) => f.folder === folder);
  const current = info?.effective;
  const [picked, setPicked] = useState<Record<string, Grouping>>({});
  const value: Grouping | undefined = picked[folder] ?? current;
  const diff = useQuery({
    queryKey: ['folder-diff', libId, folder, value, d.updated_at],
    queryFn: () =>
      api.post<FolderDiff>(`/libraries/${libId}/folder-grouping/diff`, {
        folder,
        grouping: value,
      }),
    enabled: libId !== undefined && value !== undefined && segments.length > 0,
    placeholderData: keepPreviousData,
  });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);

  const apply = async (grouping: Grouping | null) => {
    setBusy(true);
    setError(null);
    try {
      const r = await api.put<{ design_id: number | null }>(`/libraries/${libId}/folder-grouping`, {
        folder,
        grouping,
        file_id: anchor.id,
      });
      invalidate();
      onClose();
      if (r.design_id && r.design_id !== d.id)
        navigate(`/designs/${r.design_id}`, { replace: true });
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  const x = diff.data;
  return (
    <Modal
      title={title}
      onClose={onClose}
      wide
      footer={
        <>
          {back}
          <span className={s.grow} />
          {info?.override && (
            <Button variant="ghost" disabled={busy} onClick={() => apply(null)}>
              {t('grouping.inherit')}
            </Button>
          )}
          <Button onClick={onClose}>{t('common.cancel')}</Button>
          <Button
            variant="primary"
            disabled={busy || segments.length === 0 || value === undefined}
            onClick={() => value && apply(value)}
          >
            {t('fix.folder.apply')}
          </Button>
        </>
      }
    >
      <div className={s.stack}>
        {segments.length === 0 ? (
          <div className={ui.notice}>
            {t('fix.folder.root')} <Link to="/libraries">{t('fix.folder.toLibraries')}</Link>
          </div>
        ) : (
          <>
            <div className={s.field}>
              <nav className={s.crumbs} aria-label={t('fix.folder.folder')}>
                <span className={s.crumbRoot}>{anchor.library_name}</span>
                {segments.map((seg, i) => (
                  <Fragment key={i}>
                    <span className={s.sep}>/</span>
                    <button
                      type="button"
                      className={s.crumb}
                      aria-pressed={depth === i + 1}
                      onClick={() => setDepth(i + 1)}
                    >
                      {seg}
                    </button>
                  </Fragment>
                ))}
              </nav>
              <p className={ui.hint}>{t('fix.folder.scope')}</p>
              {depth < segments.length && <p className={ui.hint}>{t('fix.folder.parentHint')}</p>}
            </div>

            <div className={s.field}>
              <span className={s.label}>{t('fix.folder.how')}</span>
              <div className={s.segments} role="radiogroup" aria-label={t('fix.folder.how')}>
                {FOLDER_GROUPINGS.map((g) => (
                  <button
                    key={g}
                    type="button"
                    role="radio"
                    aria-checked={value === g}
                    className={s.segment}
                    onClick={() => setPicked((p) => ({ ...p, [folder]: g }))}
                  >
                    {groupingTitle(t, g)}
                    {current === g && (
                      <span className={s.currentDot} title={t('fix.folder.current')} />
                    )}
                  </button>
                ))}
              </div>
              {value && <p className={ui.hint}>{t(`grouping.${value}.desc` as TKey)}</p>}
            </div>

            {x && (
              <>
                <p className={s.result} aria-live="polite">
                  {x.changed_files === 0
                    ? t('fix.folder.unchanged')
                    : t('fix.folder.changes', { files: fmtNumber(x.changed_files) })}
                </p>
                <div className={`${s.diff} ${diff.isFetching ? s.fetching : ''}`}>
                  <DiffColumn
                    title={t('fix.folder.now', { count: fmtNumber(x.before_total) })}
                    groups={x.before}
                    total={x.before_total}
                    current={d.id}
                  />
                  <Icon name="forward" className={s.arrow} />
                  <DiffColumn
                    title={t('fix.folder.after', { count: fmtNumber(x.after_total) })}
                    groups={x.after}
                    total={x.after_total}
                    current={d.id}
                  />
                </div>
                {x.manual_files > 0 && (
                  <p className={ui.hint}>
                    {t('origin.manualFiles', { count: fmtNumber(x.manual_files) })} –{' '}
                    {t('detail.pinnedHint')}
                  </p>
                )}
              </>
            )}
          </>
        )}
        <ErrorBox error={error ?? folders.error ?? diff.error} />
      </div>
    </Modal>
  );
}

function DiffColumn({
  title,
  groups,
  total,
  current,
}: {
  title: string;
  groups: FolderDiffGroup[];
  total: number;
  current: number;
}) {
  const { t, fmtNumber } = useI18n();
  return (
    <section className={s.column}>
      <h3 className={s.columnTitle}>{title}</h3>
      <ul className={s.diffList}>
        {groups.map((g, i) => (
          <li
            key={`${g.design_id ?? ''}-${g.name}-${i}`}
            className={`${s.diffItem} ${g.changed ? s.changed : s.unchanged} ${
              g.design_id === current ? s.currentDesign : ''
            }`}
          >
            <span className={s.diffHead}>
              <span className={s.name}>{g.name}</span>
              <span className={s.meta}>
                {t('fix.folder.filesShort', { count: fmtNumber(g.files) })}
              </span>
            </span>
            <span className={s.sample}>
              {g.sample.join(', ')}
              {g.files > g.sample.length && ' …'}
            </span>
          </li>
        ))}
      </ul>
      {total > groups.length && (
        <p className={ui.muted}>
          {t('fix.folder.more', { count: fmtNumber(total - groups.length) })}
        </p>
      )}
    </section>
  );
}
