import { lazy, Suspense, useCallback, useEffect, useRef, useState } from 'react';
import type { RefObject } from 'react';
import { Link, useNavigate, useParams } from 'react-router';
import s from './Detail.module.css';
import { Preview } from '../components/Preview';
import { Button, ErrorBox, Field, ui } from '../components/ui';
import { Confirm } from '../components/Modal';
import { TagInput } from '../components/TagInput';
import { UploadDialog } from '../components/UploadDialog';
import { AddToCollectionDialog } from '../components/AddToCollectionDialog';
import { RelinkDialog } from '../components/RelinkDialog';
import { Lightbox } from '../components/Lightbox';
import { FixGroupingDialog, OriginLine } from '../components/FixGroupingDialog';
const Viewer = lazy(() => import('../three/Viewer').then((m) => ({ default: m.Viewer })));
import { requestThumbnail } from '../three/thumbnail';
import { useI18n } from '../i18n';
import type { TKey } from '../i18n';
import { useDesign, useInfo, useInvalidateDesigns } from '../lib/hooks';
import { metaRows } from '../lib/meta';
import { IMAGE_ACCEPT, isImage, uploadFiles } from '../lib/upload';
import { Icon } from '../components/Icon';
import { useOpenWith } from '../components/OpenWith';
import { Menu } from '../components/Menu';
import type { MenuItem } from '../components/Menu';
import { acknowledgeProblems, explainProblem } from '../lib/problems';
import { api } from '../api/client';
import type { DesignDetail, FileInfo, ProgramMenuEntry } from '../api/types';

/** Types the server serves inline (`/api/files/{id}/view`, see `VIEWABLE_TYPES` in files.rs). */
const VIEWABLE_TYPES = ['pdf'];

const formOf = (d: DesignDetail) => ({
  name: d.name,
  description: d.description,
  source: d.source,
  license: d.license,
});

/** Description, source and license (read view); "Edit" in the header edits them with the name. */
function MetaInfo({ d, onEdit }: { d: DesignDetail; onEdit: () => void }) {
  const { t } = useI18n();
  if (!d.description && !d.source && !d.license) {
    return (
      <div className={s.panelPart}>
        <button type="button" className={s.addLink} onClick={onEdit}>
          <Icon name="plus" size="0.9em" />
          {t('detail.addDescription')}
        </button>
      </div>
    );
  }
  const isUrl = /^https?:\/\//i.test(d.source);
  return (
    <div className={s.panelPart}>
      <h2 className={s.panelTitle}>{t('detail.description')}</h2>
      {d.description && <p className={s.text}>{d.description}</p>}
      {(d.source || d.license) && (
        <dl className={s.dl}>
          {d.source && (
            <>
              <dt>{t('detail.source')}</dt>
              <dd>
                {isUrl ? (
                  <a href={d.source} target="_blank" rel="noreferrer noopener">
                    {d.source}
                  </a>
                ) : (
                  d.source
                )}
              </dd>
            </>
          )}
          {d.license && (
            <>
              <dt>{t('detail.license')}</dt>
              <dd>{d.license}</dd>
            </>
          )}
        </dl>
      )}
    </div>
  );
}

function MetaEdit({
  d,
  close,
  onSaved,
}: {
  d: DesignDetail;
  close: () => void;
  onSaved: () => void;
}) {
  const { t } = useI18n();
  const [form, setForm] = useState(() => formOf(d));
  const [error, setError] = useState<unknown>(null);
  const ref = useRef<HTMLFormElement>(null);

  useEffect(() => {
    ref.current?.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
  }, []);

  const save = async () => {
    const { name, ...rest } = form;
    const v = name.trim();
    // Empty title = back to the name from the files (if there is one).
    const nameChange = v !== d.name && (v || d.default_name) ? { name: v } : {};
    try {
      await api.patch(`/designs/${d.id}`, { ...rest, ...nameChange });
      close();
      onSaved();
    } catch (e) {
      setError(e);
    }
  };

  return (
    <form
      ref={ref}
      className={s.panel}
      onSubmit={(e) => {
        e.preventDefault();
        save();
      }}
      onKeyDown={(e) => e.key === 'Escape' && close()}
    >
      <ErrorBox error={error} />
      <Field
        label={t('detail.name')}
        hint={d.default_name ? t('detail.nameHint', { v: d.default_name }) : undefined}
      >
        <input
          className={ui.input}
          value={form.name}
          autoFocus
          placeholder={d.default_name ?? undefined}
          onChange={(e) => setForm({ ...form, name: e.target.value })}
        />
      </Field>
      <Field label={t('detail.description')}>
        <textarea
          className={ui.input}
          value={form.description}
          onChange={(e) => setForm({ ...form, description: e.target.value })}
        />
      </Field>
      <Field label={t('detail.source')}>
        <input
          className={ui.input}
          value={form.source}
          onChange={(e) => setForm({ ...form, source: e.target.value })}
        />
      </Field>
      <Field label={t('detail.license')}>
        <input
          className={ui.input}
          value={form.license}
          onChange={(e) => setForm({ ...form, license: e.target.value })}
        />
      </Field>
      <div className={ui.row}>
        <Button type="submit" variant="primary">
          {t('detail.save')}
        </Button>
        <Button onClick={close}>{t('detail.cancel')}</Button>
      </div>
    </form>
  );
}

function Stage({ d, file }: { d: DesignDetail; file: FileInfo | null }) {
  const { t, fmtBytes } = useI18n();
  // Reset per file via the component key.
  const [load3d, setLoad3d] = useState(false);

  if (file?.viewable_3d && (file.client_render || load3d)) {
    return (
      <Suspense fallback={<div className={s.stageInfo}>{t('common.loading')}</div>}>
        <Viewer fileId={file.id} fileType={file.file_type} />
      </Suspense>
    );
  }
  if (file?.viewable_3d) {
    return (
      <div className={s.stageInfo}>
        <Button icon="cube" onClick={() => setLoad3d(true)}>
          {t('detail.load3d', { size: fmtBytes(file.size) })}
        </Button>
      </div>
    );
  }
  const f = file;
  if (f && f.preview_status !== 'ready') {
    const reason =
      f.preview_status === 'pending'
        ? t('detail.previewPending')
        : f.preview_status === 'failed'
          ? t('detail.previewFailed', { reason: f.preview_reason ?? '' })
          : t(`reason.${f.preview_reason ?? 'no_preview'}` as TKey);
    return (
      <div className={s.stageMat}>
        <Preview fileId={null} category={f.category} label={reason} className={s.stageMat} />
      </div>
    );
  }
  return (
    <Preview
      label={!f && d.cover_file_id === null ? t('photo.noPreview') : undefined}
      fileId={f ? f.id : d.cover_file_id}
      category={f ? f.category : d.icon_category}
      className={s.stageMat}
      version={d.updated_at}
      alt={d.name}
    />
  );
}

/** Problem of one file: what it means, and acknowledging it when it does not matter. */
function FileProblem({ f, onChanged }: { f: FileInfo; onChanged: () => void }) {
  const { t } = useI18n();
  const p = f.problem!;
  const plain = explainProblem(t, p.reason);
  const ack = async (value: boolean) => {
    await acknowledgeProblems(f.library_id, p.kind, { fileId: f.id, ack: value });
    onChanged();
  };
  return (
    <div className={`${s.problem} ${p.acknowledged ? s.problemAcked : ''}`}>
      <div className={s.problemText}>
        <strong>
          {t(p.kind === 'read' ? 'detail.problemRead' : 'detail.problemPreview')}
          {p.acknowledged && ` · ${t('problem.acked')}`}
        </strong>
        <span>
          {plain ?? ''}{' '}
          {t(p.kind === 'read' ? 'detail.problemReadImpact' : 'detail.problemPreviewImpact')}
        </span>
        <code className={s.problemReason}>{p.reason}</code>
      </div>
      <Button
        small
        variant="ghost"
        icon={p.acknowledged ? undefined : 'check'}
        title={t('problem.ackHint')}
        onClick={() => ack(!p.acknowledged)}
      >
        {p.acknowledged ? t('problem.unack') : t('problem.ack')}
      </Button>
    </div>
  );
}

/**
 * Gallery on the stage: arrows, file name with position, ←/→ keys and swiping on touch
 * screens (not in the 3D viewer, where dragging rotates the model). Wraps around.
 */
function GalleryControls({
  items,
  currentId,
  shown,
  onSelect,
  onFullscreen,
  paused,
  surface,
}: {
  items: FileInfo[];
  currentId: number | null;
  shown: FileInfo | null;
  onSelect: (id: number) => void;
  onFullscreen: () => void;
  /** The full-screen view handles the keys meanwhile. */
  paused: boolean;
  surface: RefObject<HTMLDivElement | null>;
}) {
  const { t } = useI18n();
  const current = items.findIndex((f) => f.id === currentId);
  const canStep = items.length > 1 || (items.length === 1 && current < 0);
  const step = useCallback(
    (dir: 1 | -1) => {
      if (!canStep) return;
      const next =
        current < 0
          ? dir > 0
            ? 0
            : items.length - 1
          : (current + dir + items.length) % items.length;
      onSelect(items[next].id);
    },
    [canStep, current, items, onSelect],
  );

  useEffect(() => {
    if (paused) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey) return;
      const el = e.target as HTMLElement | null;
      if (el?.closest('input, textarea, select, [contenteditable="true"], [role="dialog"]')) return;
      if (e.key === 'ArrowLeft') step(-1);
      else if (e.key === 'ArrowRight') step(1);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [step, paused]);

  const viewer3d = !!shown?.viewable_3d;
  useEffect(() => {
    const el = surface.current;
    if (!el || viewer3d) return;
    let startX: number | null = null;
    const start = (e: TouchEvent) => {
      startX = e.touches[0].clientX;
    };
    const end = (e: TouchEvent) => {
      if (startX === null) return;
      const dx = e.changedTouches[0].clientX - startX;
      startX = null;
      if (Math.abs(dx) > 40) step(dx < 0 ? 1 : -1);
    };
    el.addEventListener('touchstart', start, { passive: true });
    el.addEventListener('touchend', end);
    return () => {
      el.removeEventListener('touchstart', start);
      el.removeEventListener('touchend', end);
    };
  }, [surface, step, viewer3d]);

  return (
    <>
      {current >= 0 && (
        <button
          type="button"
          className={`${s.galleryNav} ${s.galleryExpand}`}
          aria-label={t('gallery.fullscreen')}
          title={t('gallery.fullscreen')}
          onClick={onFullscreen}
        >
          <Icon name="expand" />
        </button>
      )}
      {items.length > 1 && (
        <>
          <button
            type="button"
            className={`${s.galleryNav} ${s.galleryPrev}`}
            aria-label={t('gallery.prev')}
            title={`${t('gallery.prev')} (←)`}
            onClick={() => step(-1)}
          >
            <Icon name="back" />
          </button>
          <button
            type="button"
            className={`${s.galleryNav} ${s.galleryNext}`}
            aria-label={t('gallery.next')}
            title={`${t('gallery.next')} (→)`}
            onClick={() => step(1)}
          >
            <Icon name="forward" />
          </button>
        </>
      )}
      {shown && (
        <div className={s.galleryCaption} aria-live="polite">
          <span className={s.galleryName}>{shown.name}</span>
          {items.length > 1 && current >= 0 && (
            <span className={s.galleryCount}>
              {current + 1} / {items.length}
            </span>
          )}
        </div>
      )}
    </>
  );
}

/** Original location; click selects it, the button copies it (clipboard needs HTTPS/localhost). */
function FilePath({ path, shown }: { path: string; shown: string }) {
  const { t } = useI18n();
  const [copied, setCopied] = useState(false);
  const canCopy = typeof navigator !== 'undefined' && !!navigator.clipboard;
  return (
    <div className={s.filePath}>
      <code title={path}>{shown}</code>
      {canCopy && (
        <Button
          small
          variant="ghost"
          icon={copied ? 'check' : 'copy'}
          title={t('detail.copyPath')}
          aria-label={t('detail.copyPath')}
          onClick={() =>
            navigator.clipboard.writeText(path).then(() => {
              setCopied(true);
              window.setTimeout(() => setCopied(false), 1500);
            })
          }
        />
      )}
    </div>
  );
}

/**
 * One visible main action per file, everything else in the "⋯" menu. The main action is
 * what usually comes next: relink a missing file, open it in the one matching program,
 * open it with the system default (browser on the Kramuri computer), else download it.
 */
function FileActions({
  f,
  localActions,
  programs,
  runProgram,
  openFile,
  canSetCover,
  setCover,
  onChanged,
  onDelete,
  onRelink,
}: {
  f: FileInfo;
  localActions: boolean;
  programs: ProgramMenuEntry[];
  runProgram: (p: ProgramMenuEntry) => void;
  openFile: (reveal: boolean) => void;
  canSetCover: boolean;
  setCover: () => void;
  onChanged: () => void;
  onDelete: (f: FileInfo) => void;
  onRelink: (f: FileInfo) => void;
}) {
  const { t } = useI18n();
  const usable = f.downloadable && f.status !== 'missing';
  const canOpen = localActions && usable && !['unknown', 'zip'].includes(f.file_type);
  const download = `/api/files/${f.id}/download`;
  const program = usable && programs.length === 1 ? programs[0] : null;
  const main: 'relink' | 'program' | 'open' | 'download' | null =
    f.status === 'missing'
      ? 'relink'
      : program
        ? 'program'
        : canOpen
          ? 'open'
          : f.downloadable
            ? 'download'
            : null;

  const items: MenuItem[] = [];
  if (canOpen && main !== 'open')
    items.push({
      key: 'open',
      icon: 'external',
      label: t('detail.open'),
      onSelect: () => openFile(false),
    });
  if (usable)
    for (const p of programs)
      if (p !== program)
        items.push({
          key: `p-${p.id}`,
          icon: 'external',
          label: t('openWith.program', { name: p.name }),
          hint: p.method === 'link' ? t('openWith.viaLink') : undefined,
          onSelect: () => runProgram(p),
        });
  if (localActions && usable)
    items.push({
      key: 'reveal',
      icon: 'folder',
      label: t('detail.reveal'),
      onSelect: () => openFile(true),
    });
  if (usable && VIEWABLE_TYPES.includes(f.file_type))
    items.push({
      key: 'view',
      icon: 'eye',
      label: t('detail.view'),
      href: `/api/files/${f.id}/view`,
      newTab: true,
    });
  if (f.downloadable && main !== 'download')
    items.push({
      key: 'download',
      icon: 'download',
      label: t('detail.download'),
      href: download,
      download: true,
    });
  if (canSetCover)
    items.push({ key: 'cover', icon: 'image', label: t('detail.setCover'), onSelect: setCover });
  items.push({
    key: 'reprocess',
    icon: 'refresh',
    label: t('detail.reprocess'),
    onSelect: () => api.post(`/files/${f.id}/reprocess`).then(onChanged),
  });
  if (f.library_kind === 'managed')
    items.push({
      key: 'delete',
      icon: 'trash',
      label: t('detail.deleteFile'),
      onSelect: () => onDelete(f),
    });

  return (
    <>
      {main === 'relink' && (
        <Button small variant="primary" icon="link" onClick={() => onRelink(f)}>
          {t('relink.action')}
        </Button>
      )}
      {main === 'program' && (
        <Button
          small
          icon="external"
          title={program!.method === 'link' ? t('openWith.viaLink') : undefined}
          onClick={() => runProgram(program!)}
        >
          {t('openWith.program', { name: program!.name })}
        </Button>
      )}
      {main === 'open' && (
        <Button small icon="external" onClick={() => openFile(false)}>
          {t('detail.open')}
        </Button>
      )}
      {main === 'download' && (
        <a href={download} download>
          <Button small icon="download" tabIndex={-1}>
            {t('detail.download')}
          </Button>
        </a>
      )}
      <Menu small label={t('detail.moreActions')} items={items} />
    </>
  );
}

function FileRow({
  d,
  f,
  checked,
  onCheck,
  onChanged,
  onDelete,
  onRelink,
}: {
  d: DesignDetail;
  f: FileInfo;
  checked: boolean;
  onCheck: (v: boolean) => void;
  onChanged: () => void;
  onDelete: (f: FileInfo) => void;
  onRelink: (f: FileInfo) => void;
}) {
  const { t, fmtBytes, fmtDate, fmtNumber } = useI18n();
  const rows = metaRows(f, t, fmtNumber);
  const localActions = useInfo().data?.local_actions === true;
  const [openError, setOpenError] = useState<unknown>(null);
  const openFile = async (reveal: boolean) => {
    setOpenError(null);
    try {
      await api.post(`/files/${f.id}/open`, { reveal });
    } catch (e) {
      setOpenError(e);
    }
  };
  const { matching, run } = useOpenWith(f.id, f.name, setOpenError);
  const isCover = d.cover_file_id === f.id;
  const setCover = async (id: number | null) => {
    await api.patch(`/designs/${d.id}`, { cover_file_id: id });
    onChanged();
  };
  return (
    <li id={`file-${f.id}`} className={`${s.file} ${f.status === 'missing' ? s.fileMissing : ''}`}>
      <input
        type="checkbox"
        className={s.check}
        checked={checked}
        aria-label={f.name}
        onChange={(e) => onCheck(e.target.checked)}
      />
      <Preview
        fileId={f.preview_status === 'ready' ? f.id : null}
        category={f.category}
        className={s.fileThumb}
        version={f.mtime}
      />
      <div className={s.fileMain}>
        <span className={s.fileName}>{f.name}</span>
        <div className={s.fileSub}>
          <span className={s.chip}>{f.type_label}</span>
          {isCover && <span className={`${s.chip} ${s.coverChip}`}>{t('detail.isCover')}</span>}
          {f.status === 'missing' && f.missing_since && (
            <span className={`${s.chip} ${s.warnChip}`}>
              {t('detail.missing', { date: fmtDate(f.missing_since) })}
            </span>
          )}
          {!f.library_online && (
            <span className={`${s.chip} ${s.warnChip}`}>{t('detail.offline')}</span>
          )}
          {f.assignment === 'manual' && (
            <span className={s.chip} title={t('detail.pinnedHint')}>
              {t('detail.pinned')}
            </span>
          )}
          <span>{fmtBytes(f.size)}</span>
          <span>{f.library_kind === 'managed' ? t('lib.managedShort') : f.library_name}</span>
        </div>
        <FilePath path={f.path} shown={f.rel_path} />
        {rows.length > 0 && (
          <dl className={s.dl}>
            {rows.map(([k, v]) => (
              <div key={k} style={{ display: 'contents' }}>
                <dt>{k}</dt>
                <dd>{v}</dd>
              </div>
            ))}
          </dl>
        )}
        {f.duplicates.length > 0 && (
          <div className={s.dupes}>
            {t('detail.duplicateOf')}:{' '}
            {f.duplicates.map((x) => (
              <Link
                key={x.file_id}
                to={`/designs/${x.design_id}`}
                title={`${x.library_name}: ${x.rel_path}`}
              >
                {x.design_name}
              </Link>
            ))}
          </div>
        )}
        {f.problem && <FileProblem f={f} onChanged={onChanged} />}
        <ErrorBox error={openError} />
      </div>
      <div className={s.fileActions}>
        <FileActions
          f={f}
          localActions={localActions}
          programs={matching}
          runProgram={run}
          openFile={openFile}
          canSetCover={f.preview_status === 'ready' && !isCover}
          setCover={() => setCover(f.id)}
          onChanged={onChanged}
          onDelete={onDelete}
          onRelink={onRelink}
        />
      </div>
    </li>
  );
}

/** Points to the duplicates page when files of this design also exist elsewhere. */
function DuplicatesHint({ d }: { d: DesignDetail }) {
  const { t } = useI18n();
  const count = d.files.filter((f) => f.duplicates.length > 0 && !f.duplicates_ignored).length;
  if (count === 0) return null;
  return (
    <p className={s.dupesHint}>
      <Icon name="copy" />
      <span>
        {count === 1 ? t('detail.duplicatesHintOne') : t('detail.duplicatesHint', { count })}{' '}
        <Link to={`/duplicates?design=${d.id}`}>{t('detail.duplicatesLink')}</Link>
      </span>
    </p>
  );
}

export function DetailPage() {
  const { id } = useParams();
  const designId = Number(id);
  const { t } = useI18n();
  const navigate = useNavigate();
  const design = useDesign(designId);
  const invalidate = useInvalidateDesigns();
  const [selectedFile, setSelectedFile] = useState<number | null>(null);
  const [fullscreen, setFullscreen] = useState(false);
  const [checked, setChecked] = useState<number[]>([]);
  const [editing, setEditing] = useState(false);
  const [dialog, setDialog] = useState<'upload' | 'collection' | 'delete' | 'fix' | null>(null);
  const [deleteFile, setDeleteFile] = useState<FileInfo | null>(null);
  const [relinkFile, setRelinkFile] = useState<FileInfo | null>(null);
  const [dragging, setDragging] = useState(false);
  const [uploading, setUploading] = useState(false);
  const photoInput = useRef<HTMLInputElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const activeThumb = useRef<HTMLButtonElement | null>(null);
  useEffect(() => {
    activeThumb.current?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }, [selectedFile]);
  const [error, setError] = useState<unknown>(null);
  const d = design.data;

  // Render missing 3D previews in the browser.
  useEffect(() => {
    d?.files
      .filter(
        (f) =>
          f.client_render && f.preview_status === 'unsupported' && f.preview_reason === 'client',
      )
      .forEach((f) => requestThumbnail(f.id, f.file_type, invalidate));
  }, [d, invalidate]);

  if (design.isLoading) return <div className={s.page}>{t('common.loading')}</div>;
  if (!d) {
    return (
      <div className={s.page}>
        <ErrorBox error={design.error ?? t('detail.notFound')} />
      </div>
    );
  }

  const file = d.files.find((f) => f.id === selectedFile) ?? null;
  const stripFiles = d.files.filter((f) => f.preview_status === 'ready' || f.viewable_3d);
  const currentId = selectedFile ?? d.cover_file_id;
  const currentIndex = stripFiles.findIndex((f) => f.id === currentId);
  const zoomable = currentIndex >= 0 && !stripFiles[currentIndex].viewable_3d;
  const allMissing = d.files.every((f) => f.status === 'missing');
  const openProblems = d.files.filter((f) => f.problem && !f.problem.acknowledged);
  const act = async (fn: () => Promise<unknown>) => {
    try {
      setError(null);
      await fn();
      invalidate();
    } catch (e) {
      setError(e);
    }
  };

  /** Photos of the finished piece: uploaded into the design, the first becomes the cover. */
  const addPhotos = async (files: File[]) => {
    const images = files.filter(isImage);
    if (images.length === 0) {
      if (files.length) setError(new Error(t('photo.onlyImages')));
      return;
    }
    setUploading(true);
    setError(null);
    try {
      await uploadFiles({ files: images, designId: d.id, asCover: true });
      setSelectedFile(null);
      invalidate();
    } catch (e) {
      setError(e);
    } finally {
      setUploading(false);
    }
  };

  const resetName = () => act(() => api.patch(`/designs/${d.id}`, { name: '' }));
  const customName = !!d.default_name && d.default_name !== d.name;

  const split = (each: boolean) =>
    act(async () => {
      await api.post(`/designs/${d.id}/split`, { file_ids: checked, each });
      setChecked([]);
    });
  const checkedPinned = d.files.filter(
    (f) => checked.includes(f.id) && f.assignment === 'manual' && f.library_kind === 'external',
  );
  const unpin = () =>
    act(async () => {
      const r = await api.post<{ design_id: number | null }>(`/designs/${d.id}/unpin`, {
        file_ids: checkedPinned.map((f) => f.id),
      });
      setChecked([]);
      if (r.design_id && r.design_id !== d.id)
        navigate(`/designs/${r.design_id}`, { replace: true });
    });

  return (
    <div className={s.page}>
      <div className={s.head}>
        <Button
          variant="ghost"
          icon="back"
          // Opened directly (link, bookmark): there is nothing to go back to in Kramuri.
          onClick={() => (window.history.state?.idx > 0 ? navigate(-1) : navigate('/'))}
        >
          {t('detail.back')}
        </Button>
        <div className={s.title}>
          <h1 className={s.name}>{d.name}</h1>
          <OriginLine d={d} onFix={() => setDialog('fix')} />
          {openProblems.length > 0 && (
            <a className={s.problemChip} href={`#file-${openProblems[0].id}`}>
              <Icon name="warn" size="0.9em" />
              {t(openProblems.length === 1 ? 'problem.inDesign' : 'problem.inDesignMany', {
                count: openProblems.length,
              })}
            </a>
          )}
          {customName && (
            <p className={s.defaultName}>
              {t('detail.defaultName', { v: d.default_name! })}{' '}
              <button type="button" className={s.linkButton} onClick={resetName}>
                {t('detail.resetName')}
              </button>
            </p>
          )}
        </div>
        <Button icon="edit" aria-pressed={editing} onClick={() => setEditing(!editing)}>
          {t('detail.edit')}
        </Button>
        <Button
          icon="star"
          className={d.favorite ? s.fav : undefined}
          aria-pressed={d.favorite}
          aria-label={d.favorite ? t('card.unfavorite') : t('card.favorite')}
          onClick={() =>
            act(() =>
              d.favorite
                ? api.del(`/designs/${d.id}/favorite`)
                : api.put(`/designs/${d.id}/favorite`),
            )
          }
        />
        <a href={`/api/designs/${d.id}/download`} download>
          <Button icon="download" tabIndex={-1}>
            {t('detail.downloadZip')}
          </Button>
        </a>
        <Menu
          label={t('detail.moreActions')}
          items={[
            {
              key: 'manifest',
              icon: 'download',
              label: t('detail.exportManifest'),
              hint: t('detail.exportManifestHint'),
              href: `/api/designs/${d.id}/manifest`,
              download: true,
            },
          ]}
        />
      </div>

      <ErrorBox error={error} />
      {allMissing && (
        <div className={ui.notice}>
          {t('detail.allMissing')} <Link to="/missing">{t('missing.link')}</Link>
        </div>
      )}

      <div className={s.top}>
        <div className={s.stage}>
          <div
            ref={stageRef}
            className={`${s.stageMain} ${dragging ? s.dropping : ''} ${zoomable ? s.zoomable : ''}`}
            onClick={(e) => {
              if (zoomable && !(e.target as HTMLElement).closest('button')) setFullscreen(true);
            }}
            onDragOver={(e) => {
              if (!e.dataTransfer.types.includes('Files')) return;
              e.preventDefault();
              setDragging(true);
            }}
            onDragLeave={() => setDragging(false)}
            onDrop={(e) => {
              e.preventDefault();
              setDragging(false);
              addPhotos(Array.from(e.dataTransfer.files));
            }}
          >
            <Stage key={file?.id ?? 'cover'} d={d} file={file} />
            <GalleryControls
              items={stripFiles}
              currentId={currentId}
              shown={d.files.find((f) => f.id === currentId) ?? null}
              onSelect={setSelectedFile}
              onFullscreen={() => setFullscreen(true)}
              paused={fullscreen}
              surface={stageRef}
            />
            {(dragging || uploading) && (
              <div className={s.dropHint}>{uploading ? t('photo.uploading') : t('photo.drop')}</div>
            )}
          </div>
          {
            <div className={s.strip} role="group" aria-label={t('detail.preview')}>
              {stripFiles.map((f) => (
                <button
                  key={f.id}
                  type="button"
                  className={s.stripItem}
                  aria-pressed={currentId === f.id}
                  ref={currentId === f.id ? activeThumb : undefined}
                  title={f.name}
                  onClick={() => setSelectedFile(f.id)}
                >
                  <Preview
                    fileId={f.preview_status === 'ready' ? f.id : null}
                    category={f.category}
                    className={s.stripThumb}
                  />
                </button>
              ))}
              <button
                type="button"
                className={`${s.stripItem} ${s.addPhoto}`}
                title={t('photo.addHint')}
                disabled={uploading}
                onClick={() => photoInput.current?.click()}
              >
                <Icon name="image" size="1.5em" />
                <span>{t('photo.add')}</span>
              </button>
              <input
                ref={photoInput}
                type="file"
                accept={IMAGE_ACCEPT}
                multiple
                hidden
                onChange={(e) => {
                  addPhotos(Array.from(e.target.files ?? []));
                  e.target.value = '';
                }}
              />
            </div>
          }
        </div>
        <div className={s.side}>
          {editing && <MetaEdit d={d} close={() => setEditing(false)} onSaved={invalidate} />}
          <section className={s.panel}>
            {!editing && <MetaInfo d={d} onEdit={() => setEditing(true)} />}
            <div className={s.panelPart}>
              <h2 className={s.panelTitle}>{t('detail.tags')}</h2>
              <TagInput
                value={d.tags}
                autoTags={d.auto_tags}
                onAdd={(tag) =>
                  act(() => api.post('/designs/tags', { design_ids: [d.id], add: [tag] }))
                }
                onRemove={(tag) =>
                  act(() => api.post('/designs/tags', { design_ids: [d.id], remove: [tag] }))
                }
              />
            </div>
            <div className={s.panelPart}>
              <h2 className={s.panelTitle}>{t('detail.collections')}</h2>
              <div className={ui.row}>
                {d.collections.map((c) => (
                  <Link key={c.id} className={s.collection} to={`/collections/${c.id}`}>
                    {c.name}
                  </Link>
                ))}
                <button type="button" className={s.addLink} onClick={() => setDialog('collection')}>
                  <Icon name="plus" size="0.9em" />
                  {t('col.addTo')}
                </button>
              </div>
            </div>
          </section>
          {d.manual_cover_file_id !== null && (
            <Button
              small
              variant="ghost"
              onClick={() => act(() => api.patch(`/designs/${d.id}`, { cover_file_id: null }))}
            >
              {t('detail.resetCover')}
            </Button>
          )}
        </div>
      </div>

      <section className={s.files}>
        <div className={s.filesHead}>
          <h2 className={s.filesTitle}>
            {t('detail.files')} ({d.files.length})
          </h2>
          {checked.length > 0 && checked.length < d.files.length && (
            <Button icon="split" onClick={() => split(false)}>
              {t('detail.split')} ({checked.length})
            </Button>
          )}
          {checked.length > 1 && (
            <Button icon="split" onClick={() => split(true)}>
              {t('detail.splitEach')}
            </Button>
          )}
          {checkedPinned.length > 0 && (
            <Button icon="refresh" onClick={unpin}>
              {t('detail.unpin', { count: checkedPinned.length })}
            </Button>
          )}
          <Button icon="upload" onClick={() => setDialog('upload')}>
            {t('detail.addFiles')}
          </Button>
          <Button variant="ghost" icon="folder" onClick={() => setDialog('fix')}>
            {t('fix.button')}
          </Button>
          {allMissing ||
          d.files.every((f) => f.library_kind === 'managed' || f.status === 'missing') ? (
            <Button variant="ghost" icon="trash" onClick={() => setDialog('delete')}>
              {t('detail.delete')}
            </Button>
          ) : null}
        </div>
        <DuplicatesHint d={d} />
        <ul className={s.fileList}>
          {d.files.map((f) => (
            <FileRow
              key={f.id}
              d={d}
              f={f}
              checked={checked.includes(f.id)}
              onCheck={(v) => setChecked((c) => (v ? [...c, f.id] : c.filter((x) => x !== f.id)))}
              onChanged={invalidate}
              onDelete={setDeleteFile}
              onRelink={setRelinkFile}
            />
          ))}
        </ul>
      </section>

      {fullscreen && currentIndex >= 0 && (
        <Lightbox
          items={stripFiles}
          index={currentIndex}
          version={d.updated_at}
          onIndex={(i) => setSelectedFile(stripFiles[i].id)}
          onClose={() => setFullscreen(false)}
        />
      )}
      {dialog === 'upload' && <UploadDialog designId={d.id} onClose={() => setDialog(null)} />}
      {dialog === 'fix' && <FixGroupingDialog d={d} onClose={() => setDialog(null)} />}
      {dialog === 'collection' && (
        <AddToCollectionDialog designIds={[d.id]} onClose={() => setDialog(null)} />
      )}
      {dialog === 'delete' && (
        <Confirm
          title={t('detail.delete')}
          text={t('detail.deleteConfirm', { name: d.name })}
          confirmLabel={t('common.delete')}
          danger
          onClose={() => setDialog(null)}
          onConfirm={() =>
            act(async () => {
              await api.del(`/designs/${d.id}`);
              setDialog(null);
              navigate('/');
            })
          }
        />
      )}
      {relinkFile && (
        <RelinkDialog
          fileId={relinkFile.id}
          name={relinkFile.name}
          onClose={() => setRelinkFile(null)}
        />
      )}
      {deleteFile && (
        <Confirm
          title={t('detail.deleteFile')}
          text={t('detail.deleteFileConfirm', { name: deleteFile.name })}
          confirmLabel={t('common.delete')}
          danger
          onClose={() => setDeleteFile(null)}
          onConfirm={() =>
            act(async () => {
              await api.del(`/files/${deleteFile.id}`);
              setDeleteFile(null);
              if (d.files.length === 1) navigate('/');
            })
          }
        />
      )}
    </div>
  );
}
