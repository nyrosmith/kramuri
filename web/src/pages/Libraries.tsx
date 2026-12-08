import { useEffect, useState } from 'react';
import { Link, useSearchParams } from 'react-router';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import s from './Libraries.module.css';
import { Button, ErrorBox, Field, ui } from '../components/ui';
import { Confirm, Modal } from '../components/Modal';
import { FolderPicker } from '../components/FolderPicker';
import { Icon } from '../components/Icon';
import { useI18n } from '../i18n';
import type { TKey } from '../i18n';
import { useInvalidateDesigns, useLibraries } from '../lib/hooks';
import { acknowledgeProblems, explainProblem } from '../lib/problems';
import type { ProblemKind } from '../lib/problems';
import { api } from '../api/client';
import type {
  FolderInfo,
  FolderTagPreview,
  Grouping,
  GroupingPreviewRequest,
  Library,
} from '../api/types';
import { FOLDER_GROUPINGS, GroupingChooser, groupingTitle } from '../components/GroupingChooser';

const PHASES = ['inventory', 'hashing', 'processing'] as const;

function Progress({ lib }: { lib: Library }) {
  const { t, fmtNumber } = useI18n();
  const current = PHASES.indexOf(lib.init_phase as (typeof PHASES)[number]);
  const values: [number, number][] = [
    lib.inventory.running
      ? [lib.inventory.done, lib.inventory.total]
      : [lib.stats.files, lib.stats.files],
    [lib.stats.hashed, lib.stats.present],
    [lib.stats.previews_done, lib.stats.present],
  ];
  return (
    <div className={s.phases}>
      {PHASES.map((p, i) => {
        const [done, total] = values[i];
        const pct =
          total > 0 ? (done / total) * 100 : lib.init_phase === 'ready' || i < current ? 100 : 0;
        return (
          <div
            key={p}
            className={`${s.phase} ${i === current || (p === 'inventory' && lib.inventory.running) ? s.phaseActive : ''}`}
          >
            <span>
              {i + 1}. {t(`lib.phase.${p}`)}{' '}
              {total > 0 && `${fmtNumber(done)} / ${fmtNumber(total)}`}
            </span>
            <div className={s.bar}>
              <div className={s.fill} style={{ width: `${pct}%` }} />
            </div>
          </div>
        );
      })}
    </div>
  );
}

/** Grouping of one folder with the preview cards (from the folder list of a library). */
function FolderGroupingDialog({
  lib,
  folder,
  onSet,
  onClose,
}: {
  lib: Library;
  folder: FolderInfo;
  onSet: (value: Grouping | 'inherit') => Promise<void>;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const [value, setValue] = useState<Grouping>(folder.override ?? folder.effective);
  const [busy, setBusy] = useState(false);
  const apply = async (v: Grouping | 'inherit') => {
    setBusy(true);
    try {
      await onSet(v);
      onClose();
    } finally {
      setBusy(false);
    }
  };
  return (
    <Modal
      title={t('grouping.folderTitle', { folder: folder.folder })}
      onClose={onClose}
      wide
      footer={
        <>
          {folder.override && (
            <Button variant="ghost" disabled={busy} onClick={() => apply('inherit')}>
              {t('grouping.inherit')}
            </Button>
          )}
          <Button onClick={onClose}>{t('common.cancel')}</Button>
          <Button variant="primary" disabled={busy} onClick={() => apply(value)}>
            {t('lib.save')}
          </Button>
        </>
      }
    >
      <GroupingChooser
        request={{ library_id: lib.id, folder: folder.folder }}
        value={value}
        onChange={setValue}
        options={FOLDER_GROUPINGS}
      />
    </Modal>
  );
}

function LibraryDialog({
  lib,
  onClose,
  onReprocess,
  onRemove,
}: {
  lib?: Library;
  onClose: () => void;
  onReprocess: (lib: Library) => Promise<void>;
  onRemove: (lib: Library) => void;
}) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const invalidate = useInvalidateDesigns();
  const [name, setName] = useState(lib?.name ?? '');
  const [path, setPath] = useState(lib?.root_path ?? '');
  const [grouping, setGrouping] = useState<Grouping>(lib?.grouping ?? 'auto');
  const [ignores, setIgnores] = useState((lib?.ignore_patterns ?? ['.*', '.git']).join('\n'));
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  // New libraries start with the folder browser (nobody should type server paths blind),
  // then the form. `picking` is the browser opened later from the form.
  const [step, setStep] = useState<'pick' | 'form'>(lib ? 'form' : 'pick');
  const [picking, setPicking] = useState(false);
  const takePath = (p: string) => {
    setPath(p);
    if (!name.trim()) setName(p.split(/[\\/]/).filter(Boolean).pop() ?? p);
  };
  const folders = useQuery({
    queryKey: ['folders', lib?.id],
    queryFn: () => api.get<FolderInfo[]>(`/libraries/${lib!.id}/folders`),
    enabled: !!lib && lib.kind === 'external',
  });
  const managed = lib?.kind === 'managed';
  const [previewFolder, setPreviewFolder] = useState<FolderInfo | null>(null);
  const [reprocessed, setReprocessed] = useState(false);
  // The preview follows path and ignore list, debounced while typing.
  const [previewRequest, setPreviewRequest] = useState<GroupingPreviewRequest | null>(null);
  useEffect(() => {
    if (managed) return;
    const timer = window.setTimeout(() => {
      setPreviewRequest(
        lib
          ? { library_id: lib.id }
          : path.trim()
            ? { root_path: path.trim(), ignore_patterns: parseLines(ignores) }
            : null,
      );
    }, 500);
    return () => window.clearTimeout(timer);
  }, [lib, managed, path, ignores]);

  const submit = async () => {
    setBusy(true);
    setError(null);
    const body = {
      name: name.trim(),
      root_path: managed ? undefined : path.trim(),
      grouping: managed ? undefined : grouping,
      ignore_patterns: ignores
        .split('\n')
        .map((x) => x.trim())
        .filter(Boolean),
    };
    try {
      if (lib) await api.patch(`/libraries/${lib.id}`, body);
      else await api.post('/libraries', body);
      qc.invalidateQueries({ queryKey: ['libraries'] });
      invalidate();
      onClose();
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  const setFolder = async (folder: string, value: string) => {
    await api.put(`/libraries/${lib!.id}/folder-grouping`, {
      folder,
      grouping: value === 'inherit' ? null : value,
    });
    folders.refetch();
    invalidate();
  };

  if (step === 'pick') {
    return (
      <FolderPicker
        onClose={onClose}
        onPick={(p) => {
          takePath(p);
          setStep('form');
        }}
      />
    );
  }

  return (
    <Modal
      title={lib ? lib.name : t('lib.add')}
      onClose={onClose}
      wide={!managed}
      footer={
        <>
          <Button onClick={onClose}>{t('common.cancel')}</Button>
          <Button
            variant="primary"
            disabled={busy || !name.trim() || (!managed && !path.trim())}
            onClick={submit}
          >
            {lib ? t('lib.save') : t('lib.create')}
          </Button>
        </>
      }
    >
      <ErrorBox error={error} />
      <Field label={t('lib.name')}>
        <input
          className={ui.input}
          value={name}
          autoFocus
          onChange={(e) => setName(e.target.value)}
        />
      </Field>
      {!managed && (
        <>
          <Field label={t('lib.path')} hint={t('lib.pathHint')}>
            <div className={ui.row}>
              <input
                className={ui.input}
                style={{ flex: 1 }}
                value={path}
                placeholder="/libraries/laser"
                spellCheck={false}
                onChange={(e) => setPath(e.target.value)}
              />
              <Button icon="folder" onClick={() => setPicking(true)}>
                {t('lib.browse')}
              </Button>
            </div>
          </Field>
          <Field label={t('lib.grouping')}>
            <GroupingChooser
              request={previewRequest}
              value={grouping}
              onChange={setGrouping}
              autoSelect={!lib}
            />
          </Field>
        </>
      )}
      <Field label={t('lib.ignore')} hint={t('lib.ignoreHint')}>
        <textarea
          className={ui.input}
          value={ignores}
          spellCheck={false}
          onChange={(e) => setIgnores(e.target.value)}
        />
      </Field>
      {picking && (
        <FolderPicker
          initial={path}
          onClose={() => setPicking(false)}
          onPick={(p) => {
            takePath(p);
            setPicking(false);
          }}
        />
      )}
      {lib && <FolderTagsSection lib={lib} />}
      {lib && folders.data?.some((f) => f.orphaned) && (
        <Field label={t('lib.orphaned')}>
          <div className={s.folders}>
            {folders.data
              .filter((f) => f.orphaned)
              .map((f) => (
                <div key={f.folder} className={s.folderRow}>
                  <span className={s.folderName}>{f.folder}</span>
                  <select
                    className={ui.input}
                    aria-label={t('lib.orphanedMove')}
                    value=""
                    onChange={async (e) => {
                      await api.post(`/libraries/${lib.id}/folder-grouping/move`, {
                        from: f.folder,
                        to: e.target.value,
                      });
                      folders.refetch();
                      invalidate();
                    }}
                  >
                    <option value="">{t('lib.orphanedMove')} …</option>
                    {folders.data
                      .filter((x) => !x.orphaned && x.folder !== '')
                      .map((x) => (
                        <option key={x.folder} value={x.folder}>
                          {x.folder}
                        </option>
                      ))}
                  </select>
                  <Button
                    small
                    variant="ghost"
                    icon="trash"
                    aria-label={t('common.delete')}
                    onClick={() => setFolder(f.folder, 'inherit')}
                  />
                </div>
              ))}
          </div>
        </Field>
      )}
      {lib && !managed && (folders.data?.length ?? 0) > 1 && (
        <Field label={t('lib.folders')}>
          <div className={s.folders}>
            {folders
              .data!.filter((f) => f.folder !== '')
              .map((f) => (
                <div key={f.folder} className={s.folderRow}>
                  <span className={s.folderName}>{f.folder}</span>
                  <select
                    className={ui.input}
                    value={f.override ?? 'inherit'}
                    onChange={(e) => setFolder(f.folder, e.target.value)}
                    aria-label={f.folder}
                  >
                    <option value="inherit">
                      {t('lib.folderDefault')} ({groupingTitle(t, f.effective)})
                    </option>
                    {FOLDER_GROUPINGS.map((g) => (
                      <option key={g} value={g}>
                        {groupingTitle(t, g)}
                      </option>
                    ))}
                  </select>
                  <Button small variant="ghost" icon="eye" onClick={() => setPreviewFolder(f)}>
                    {t('grouping.previewFolder')}
                  </Button>
                </div>
              ))}
          </div>
        </Field>
      )}
      {lib && (
        <section className={s.maintenance}>
          <h3 className={s.zoneTitle}>{t('lib.maintenance')}</h3>
          <div className={s.zoneRow}>
            <p className={ui.hint}>{t('lib.reprocessHint')}</p>
            <Button
              small
              icon="image"
              disabled={reprocessed}
              onClick={async () => {
                await onReprocess(lib);
                setReprocessed(true);
              }}
            >
              {reprocessed ? t('problem.queued') : t('lib.reprocess')}
            </Button>
          </div>
          {!managed && (
            <div className={`${s.zoneRow} ${s.danger}`}>
              <p className={ui.hint}>{t('lib.removeHint')}</p>
              <Button small variant="danger" icon="trash" onClick={() => onRemove(lib)}>
                {t('lib.removeEllipsis')}
              </Button>
            </div>
          )}
        </section>
      )}
      {previewFolder && lib && (
        <FolderGroupingDialog
          lib={lib}
          folder={previewFolder}
          onSet={(v) => setFolder(previewFolder.folder, v)}
          onClose={() => setPreviewFolder(null)}
        />
      )}
    </Modal>
  );
}

function parseLines(text: string): string[] {
  return text
    .split('\n')
    .map((x) => x.trim())
    .filter(Boolean);
}

/** Opt-in folder tags: ignore list, live preview, deselecting tags, collective removal. */
function FolderTagsSection({ lib }: { lib: Library }) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const invalidate = useInvalidateDesigns();
  const [enabled, setEnabled] = useState(lib.folder_tags);
  const [ignoresText, setIgnoresText] = useState(lib.folder_tag_ignores.join('\n'));
  const [deselected, setDeselected] = useState<string[]>([]);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const ignores = parseLines(ignoresText);
  const preview = useQuery({
    queryKey: ['folder-tag-preview', lib.id, ignores.join('\n')],
    queryFn: () =>
      api.post<FolderTagPreview[]>(`/libraries/${lib.id}/folder-tags/preview`, { ignores }),
    enabled,
    placeholderData: (prev) => prev,
  });
  const dirty =
    enabled !== lib.folder_tags ||
    deselected.length > 0 ||
    ignores.join('\n') !== lib.folder_tag_ignores.join('\n');

  const apply = async () => {
    try {
      await api.patch(`/libraries/${lib.id}`, {
        folder_tags: enabled,
        folder_tag_ignores: [...ignores, ...deselected],
      });
      setIgnoresText([...ignores, ...deselected].join('\n'));
      setDeselected([]);
      qc.invalidateQueries({ queryKey: ['libraries'] });
      invalidate();
    } catch (e) {
      setError(e);
    }
  };

  return (
    <fieldset className={s.radio}>
      <legend className={ui.label}>{t('lib.folderTags')}</legend>
      <label>
        <input type="checkbox" checked={enabled} onChange={(e) => setEnabled(e.target.checked)} />{' '}
        {t('lib.folderTags')}
      </label>
      <p className={ui.hint}>{t('lib.folderTagsHint')}</p>
      {enabled && (
        <>
          <Field label={t('lib.folderTagIgnores')}>
            <textarea
              className={ui.input}
              value={ignoresText}
              spellCheck={false}
              onChange={(e) => setIgnoresText(e.target.value)}
            />
          </Field>
          <span className={ui.label}>{t('lib.folderTagPreview')}</span>
          {preview.data?.length === 0 && (
            <p className={ui.muted}>{t('lib.folderTagPreviewEmpty')}</p>
          )}
          <div className={s.folders}>
            {preview.data?.map((p) => (
              <label key={p.tag} className={s.folderRow}>
                <input
                  type="checkbox"
                  checked={!deselected.includes(p.tag)}
                  onChange={(e) =>
                    setDeselected((d) =>
                      e.target.checked ? d.filter((x) => x !== p.tag) : [...d, p.tag],
                    )
                  }
                />
                <span className={s.folderName}>{p.tag}</span>
                <span className={ui.muted}>{t('lib.folderTagCount', { count: p.designs })}</span>
              </label>
            ))}
          </div>
        </>
      )}
      <ErrorBox error={error} />
      <div className={ui.row}>
        <Button small variant="primary" disabled={!dirty} onClick={apply}>
          {t('lib.folderTagApply')}
        </Button>
        {lib.auto_tag_count > 0 && (
          <Button small variant="ghost" icon="trash" onClick={() => setConfirmRemove(true)}>
            {t('lib.folderTagsRemove', { count: lib.auto_tag_count })}
          </Button>
        )}
      </div>
      {confirmRemove && (
        <Confirm
          title={t('lib.folderTagsRemove', { count: lib.auto_tag_count })}
          text={t('lib.folderTagsRemoveText', { count: lib.auto_tag_count })}
          confirmLabel={t('common.remove')}
          danger
          onClose={() => setConfirmRemove(false)}
          onConfirm={async () => {
            await api.post(`/libraries/${lib.id}/folder-tags/remove`);
            setEnabled(false);
            setConfirmRemove(false);
            qc.invalidateQueries({ queryKey: ['libraries'] });
            invalidate();
          }}
        />
      )}
    </fieldset>
  );
}

function RemoveDialog({ lib, onClose }: { lib: Library; onClose: () => void }) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const invalidate = useInvalidateDesigns();
  const impact = useQuery({
    queryKey: ['impact', lib.id],
    queryFn: () =>
      api.get<{ designs_deleted: number; designs_kept: number }>(
        `/libraries/${lib.id}/removal-impact`,
      ),
  });
  const [busy, setBusy] = useState(false);
  return (
    <Confirm
      title={t('lib.removeTitle', { name: lib.name })}
      text={
        impact.data
          ? t('lib.removeText', {
              deleted: impact.data.designs_deleted,
              kept: impact.data.designs_kept,
            })
          : t('common.loading')
      }
      confirmLabel={t('lib.remove')}
      danger
      busy={busy || !impact.data}
      onClose={onClose}
      onConfirm={async () => {
        setBusy(true);
        await api.del(`/libraries/${lib.id}`);
        qc.invalidateQueries({ queryKey: ['libraries'] });
        invalidate();
        onClose();
      }}
    />
  );
}

/** "12 new, 1 missing" of the last scan, or "no changes". */
function scanSummary(
  t: ReturnType<typeof useI18n>['t'],
  r: NonNullable<Library['last_scan']>,
): string {
  const parts = (['new', 'changed', 'moved', 'missing', 'restored', 'expired'] as const)
    .filter((k) => r[k] > 0)
    .map((k) => t(`lib.scan.${k}` as TKey, { count: r[k] }));
  return parts.length ? parts.join(', ') : t('lib.scan.none');
}

interface Problem {
  file_id: number;
  design_id: number;
  design_name: string;
  rel_path: string;
  kind: ProblemKind;
  reason: string;
  acknowledged: boolean;
}

/** What the error count on a library stands for, with the way out for each file. */
function ProblemsDialog({ lib, onClose }: { lib: Library; onClose: () => void }) {
  const { t } = useI18n();
  const qc = useQueryClient();
  const invalidate = useInvalidateDesigns();
  const problems = useQuery({
    queryKey: ['problems', lib.id],
    queryFn: () => api.get<Problem[]>(`/libraries/${lib.id}/problems`),
  });
  const [queued, setQueued] = useState<number[]>([]);
  const refresh = () => {
    problems.refetch();
    qc.invalidateQueries({ queryKey: ['libraries'] });
    invalidate();
  };
  const retry = async (id: number) => {
    await api.post(`/files/${id}/reprocess`);
    setQueued((q) => [...q, id]);
    invalidate();
  };
  const ack = async (kind: ProblemKind, fileId?: number, value = true) => {
    await acknowledgeProblems(lib.id, kind, { fileId, ack: value });
    refresh();
  };
  const groups = (['read', 'preview'] as const)
    .map((kind) => [kind, problems.data?.filter((p) => p.kind === kind) ?? []] as const)
    .filter(([, list]) => list.length > 0);
  return (
    <Modal title={t('problem.title', { name: lib.name })} onClose={onClose} wide>
      <ErrorBox error={problems.error} />
      {problems.isLoading && <p className={ui.muted}>{t('common.loading')}</p>}
      {problems.data?.length === 0 && <p className={ui.muted}>{t('problem.none')}</p>}
      {groups.map(([kind, list]) => {
        const open = list.filter((p) => !p.acknowledged).length;
        return (
          <section key={kind} className={s.problemGroup}>
            <div className={s.problemGroupHead}>
              <h3 className={s.problemHead}>
                {t(kind === 'read' ? 'problem.read' : 'problem.preview', { count: open })}
              </h3>
              {open > 0 && (
                <Button small icon="check" onClick={() => ack(kind)}>
                  {t('problem.ackAll')}
                </Button>
              )}
            </div>
            <p className={ui.hint}>
              {t(kind === 'read' ? 'problem.readImpact' : 'problem.previewImpact')}
            </p>
            <ul className={s.problems}>
              {list.map((p) => {
                const plain = explainProblem(t, p.reason);
                return (
                  <li
                    key={`${kind}-${p.file_id}`}
                    className={`${s.problem} ${p.acknowledged ? s.problemAcked : ''}`}
                  >
                    <div className={s.problemMain}>
                      <span className={s.folderName}>{p.rel_path}</span>
                      {plain && <span>{plain}</span>}
                      <code className={s.problemReason}>{p.reason}</code>
                    </div>
                    <Link to={`/designs/${p.design_id}`} className={ui.hint} onClick={onClose}>
                      {p.design_name}
                    </Link>
                    <Button
                      small
                      icon="refresh"
                      disabled={queued.includes(p.file_id)}
                      onClick={() => retry(p.file_id)}
                    >
                      {queued.includes(p.file_id) ? t('problem.queued') : t('problem.retry')}
                    </Button>
                    {p.acknowledged ? (
                      <Button small variant="ghost" onClick={() => ack(kind, p.file_id, false)}>
                        {t('problem.unack')}
                      </Button>
                    ) : (
                      <Button
                        small
                        variant="ghost"
                        icon="check"
                        onClick={() => ack(kind, p.file_id)}
                      >
                        {t('problem.ack')}
                      </Button>
                    )}
                  </li>
                );
              })}
            </ul>
          </section>
        );
      })}
    </Modal>
  );
}

type Tone = 'ok' | 'busy' | 'warn' | 'danger' | 'stale';

const TONE_CLASS: Record<Tone, string> = {
  stale: s.toneStale,
  ok: '',
  busy: s.toneBusy,
  warn: s.toneWarn,
  danger: s.toneDanger,
};

const PILL_CLASS: Record<Tone, string> = {
  stale: s.pillStale,
  ok: s.pillOk,
  busy: s.pillBusy,
  // The problems tile and the edge carry the warning; the library itself is up to date.
  warn: s.pillOk,
  danger: s.pillDanger,
};

/** What the library is doing right now, in one line, and the color of its edge. */
function libraryState(
  lib: Library,
  t: ReturnType<typeof useI18n>['t'],
  fmtNumber: (n: number) => string,
): { tone: Tone; text: string; busy: boolean } {
  const problems = lib.stats.previews_failed + lib.stats.file_errors;
  if (lib.removing) return { tone: 'busy', text: t('lib.removing'), busy: true };
  if (lib.status === 'offline') return { tone: 'danger', text: t('lib.offlineShort'), busy: false };
  if (lib.inventory.walking)
    return {
      tone: 'busy',
      text: t('lib.walking', { count: fmtNumber(lib.inventory.found) }),
      busy: true,
    };
  if (lib.inventory.running) return { tone: 'busy', text: t('lib.phase.inventory'), busy: true };
  if (lib.inventory.queued)
    return {
      tone: 'busy',
      text: lib.waiting_for ? t('lib.waitingFor', { name: lib.waiting_for }) : t('lib.queued'),
      busy: true,
    };
  if (lib.init_phase !== 'ready')
    return { tone: 'busy', text: t(`lib.phase.${lib.init_phase}` as TKey), busy: true };
  if (lib.stats.previews_pending > 0)
    return {
      tone: 'busy',
      text: t('lib.previewsPending', { count: fmtNumber(lib.stats.previews_pending) }),
      busy: true,
    };
  return { tone: problems > 0 ? 'warn' : 'ok', text: t('lib.upToDate'), busy: false };
}

/** "vor 5 Min." / "5 min ago" for the last scan; the full date is the tooltip. */
function relativeTime(ts: number, lang: string, now: number): string {
  const secs = ts - now / 1000;
  const rtf = new Intl.RelativeTimeFormat(lang, { numeric: 'auto', style: 'short' });
  const abs = Math.abs(secs);
  if (abs < 60) return rtf.format(Math.round(secs), 'second');
  if (abs < 3600) return rtf.format(Math.round(secs / 60), 'minute');
  if (abs < 86400) return rtf.format(Math.round(secs / 3600), 'hour');
  return rtf.format(Math.round(secs / 86400), 'day');
}

/** Current time, refreshed every `ms`, so relative times ("5 min ago") keep moving even
 *  when the data does not change. */
function useNow(ms: number): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), ms);
    return () => window.clearInterval(id);
  }, [ms]);
  return now;
}

function LibraryCard({
  lib,
  stale,
  onScan,
  onEdit,
  onProblems,
}: {
  lib: Library;
  /** The server does not answer: what is shown is the last known state. */
  stale: boolean;
  onScan: () => void;
  onEdit: () => void;
  onProblems: () => void;
}) {
  const { t, lang, fmtDate, fmtNumber } = useI18n();
  const now = useNow(30_000);
  const managed = lib.kind === 'managed';
  const problems = lib.stats.previews_failed + lib.stats.file_errors;
  const state = stale
    ? { tone: 'stale' as const, text: t('lib.noConnection'), busy: false }
    : libraryState(lib, t, fmtNumber);
  const showPhases = !lib.removing && (lib.init_phase !== 'ready' || lib.inventory.running);
  const summary = lib.last_scan ? scanSummary(t, lib.last_scan) : null;
  const changed = !!lib.last_scan && summary !== t('lib.scan.none');
  return (
    <article className={`${s.lib} ${TONE_CLASS[state.tone]}`}>
      <header className={s.libHead}>
        <h2 className={s.libName}>{lib.name}</h2>
        <span className={`${s.pill} ${PILL_CLASS[state.tone]}`}>
          {state.busy ? (
            <Icon name="refresh" size="0.9em" className={s.spin} />
          ) : (
            <span className={s.dot} aria-hidden />
          )}
          {state.text}
        </span>
      </header>
      <div className={s.path} title={lib.root_path}>
        {lib.root_path}
      </div>

      <dl className={s.stats}>
        <div className={s.stat}>
          <dt>{t('lib.statDesigns')}</dt>
          <dd className={s.statValue}>{fmtNumber(lib.stats.designs)}</dd>
        </div>
        <div className={s.stat}>
          <dt>{t('lib.statFiles')}</dt>
          <dd className={s.statValue}>{fmtNumber(lib.stats.files)}</dd>
        </div>
        {problems > 0 && (
          <button type="button" className={`${s.stat} ${s.statAlert}`} onClick={onProblems}>
            <dt>{t('lib.statProblems')}</dt>
            <dd className={s.statValue}>{fmtNumber(problems)}</dd>
            <span className={s.statNote}>{t('problem.show')}</span>
          </button>
        )}
        {lib.stats.missing > 0 && (
          <Link to="/missing" className={`${s.stat} ${s.statAlert}`}>
            <dt>{t('lib.statMissing')}</dt>
            <dd className={s.statValue}>{fmtNumber(lib.stats.missing)}</dd>
            <span className={s.statNote}>{t('lib.showMissing')}</span>
          </Link>
        )}
        {!managed && (
          <div
            className={`${s.stat} ${s.statWide}`}
            title={t(`grouping.${lib.grouping}.desc` as TKey)}
          >
            <dt>{t('lib.grouping')}</dt>
            <dd className={s.statText}>
              {groupingTitle(t, lib.grouping)}
              {lib.folder_overrides > 0 && (
                <span className={s.statNote}>
                  {t('lib.folderOverrides', { count: lib.folder_overrides })}
                </span>
              )}
            </dd>
          </div>
        )}
      </dl>

      {showPhases && <Progress lib={lib} />}
      {lib.last_error && (
        <div className={ui.error}>{t('lib.error', { error: lib.last_error })}</div>
      )}

      <footer className={s.libFoot}>
        {lib.last_scan_at ? (
          <span
            className={s.lastScan}
            title={[
              fmtDate(lib.last_scan_at),
              lib.last_scan && t('lib.scanTook', { s: lib.last_scan.seconds }),
            ]
              .filter(Boolean)
              .join(' – ')}
          >
            {t('lib.scannedAgo', { when: relativeTime(lib.last_scan_at, lang, now) })}
            {changed && `: ${summary}`}
          </span>
        ) : (
          <span />
        )}
        {!lib.removing && (
          <div className={s.actions}>
            <Button small icon="refresh" onClick={onScan}>
              {t('lib.scan')}
            </Button>
            <Button small icon="edit" onClick={onEdit}>
              {t('lib.edit')}
            </Button>
          </div>
        )}
      </footer>
    </article>
  );
}

/**
 * Kramuri's own storage (uploads, photos added to designs): not a library the user added,
 * so a slim row below the cards. Its state only shows when something is wrong.
 */
function ManagedRow({
  lib,
  stale,
  onProblems,
}: {
  lib: Library;
  stale: boolean;
  onProblems: () => void;
}) {
  const { t, fmtNumber, fmtBytes } = useI18n();
  const problems = lib.stats.previews_failed + lib.stats.file_errors;
  const state = stale
    ? { tone: 'stale' as const, text: t('lib.noConnection'), busy: false }
    : libraryState(lib, t, fmtNumber);
  const showState = state.tone !== 'ok' && state.tone !== 'warn';
  return (
    <section className={`${s.managed} ${showState ? TONE_CLASS[state.tone] : ''}`}>
      <Icon name="upload" className={s.managedIcon} />
      <div className={s.managedMain}>
        <h2 className={s.managedName}>
          {t('lib.managedShort')}
          <span className={s.managedDesc}>{t('lib.managedDesc')}</span>
        </h2>
        <p className={s.managedFacts}>
          <span>{t('lib.managedFiles', { count: fmtNumber(lib.stats.files) })}</span>
          <span>{fmtBytes(lib.stats.bytes)}</span>
          <span className={s.managedPath} title={lib.root_path}>
            {lib.root_path}
          </span>
        </p>
      </div>
      {showState && (
        <span className={`${s.pill} ${PILL_CLASS[state.tone]}`}>
          {state.busy ? (
            <Icon name="refresh" size="0.9em" className={s.spin} />
          ) : (
            <span className={s.dot} aria-hidden />
          )}
          {state.text}
        </span>
      )}
      {problems > 0 && (
        <Button small variant="ghost" icon="warn" onClick={onProblems}>
          {t('lib.managedProblems', { count: fmtNumber(problems) })}
        </Button>
      )}
      {lib.stats.missing > 0 && (
        <Link to="/missing" className={s.managedLink}>
          {t('lib.managedMissing', { count: fmtNumber(lib.stats.missing) })}
        </Link>
      )}
      <Link to="/settings#storage" className={s.managedLink}>
        {t('lib.managedChange')}
      </Link>
    </section>
  );
}

export function LibrariesPage() {
  const { t, lang, fmtNumber } = useI18n();
  const libs = useLibraries();
  const [params, setParams] = useSearchParams();
  const [edit, setEdit] = useState<Library | 'new' | null>(() =>
    params.get('add') ? 'new' : null,
  );
  const [remove, setRemove] = useState<Library | null>(null);
  const [problemsOf, setProblemsOf] = useState<Library | null>(null);
  const qc = useQueryClient();

  useEffect(() => {
    if (params.get('add')) setParams({}, { replace: true });
  }, [params, setParams]);

  const action = async (path: string) => {
    await api.post(path);
    qc.invalidateQueries({ queryKey: ['libraries'] });
  };
  const external = libs.data?.filter((l) => l.kind !== 'managed');
  const managed = libs.data?.find((l) => l.kind === 'managed');

  return (
    <div className={s.page}>
      <div className={s.head}>
        <h1 className={s.title}>
          {t('lib.title')}
          {external && (
            <span className={s.titleSummary}>
              {t('lib.summary', {
                count: external.length,
                files: fmtNumber(external.reduce((n, l) => n + l.stats.files, 0)),
              })}
            </span>
          )}
        </h1>
        <Button variant="primary" icon="plus" onClick={() => setEdit('new')}>
          {t('lib.add')}
        </Button>
      </div>
      <ErrorBox error={libs.error} />
      {libs.isError && libs.data && (
        <p className={ui.hint}>
          {t('lib.staleSince', { time: new Date(libs.dataUpdatedAt).toLocaleTimeString(lang) })}
        </p>
      )}
      <div className={s.list}>
        {external?.map((lib) => (
          <LibraryCard
            key={lib.id}
            lib={lib}
            stale={libs.isError}
            onScan={() => action(`/libraries/${lib.id}/scan`)}
            onEdit={() => setEdit(lib)}
            onProblems={() => setProblemsOf(lib)}
          />
        ))}
      </div>
      {managed && (
        <ManagedRow lib={managed} stale={libs.isError} onProblems={() => setProblemsOf(managed)} />
      )}
      {edit && (
        <LibraryDialog
          lib={edit === 'new' ? undefined : edit}
          onClose={() => setEdit(null)}
          onReprocess={(l) => action(`/libraries/${l.id}/reprocess`)}
          onRemove={(l) => {
            setEdit(null);
            setRemove(l);
          }}
        />
      )}
      {remove && <RemoveDialog lib={remove} onClose={() => setRemove(null)} />}
      {problemsOf && <ProblemsDialog lib={problemsOf} onClose={() => setProblemsOf(null)} />}
    </div>
  );
}
