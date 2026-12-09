import { useEffect, useMemo, useRef, useState } from 'react';
import type { CSSProperties } from 'react';
import s from './Settings.module.css';
import { Button, ErrorBox, Field, ui } from '../components/ui';
import { useI18n } from '../i18n';
import type { Lang, TKey } from '../i18n';
import { useInfo, useSession, useSetUserSettings, useUpdate, useUserSettings } from '../lib/hooks';
import { api } from '../api/client';
import { useTheme } from '../theme/ThemeProvider';
import type { ThemeEntry } from '../theme/ThemeProvider';
import { TOKENS, TOKEN_SCHEMA_VERSION } from '../theme/schema';
import type { ThemeFile, TokenName } from '../theme/schema';
import { isValidTokenValue, resolveTokens, validateTheme } from '../theme/loader';
import { parseColor, toHex } from '../theme/color';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { FolderPicker } from '../components/FolderPicker';
import type {
  ApiToken,
  Program,
  ProgramPreset,
  ProgramSettings,
  ProgramSuggestion,
  Storage,
  StorageFolder,
  UpdateStatus,
} from '../api/types';
import { UpdateDialog } from '../components/UpdateDialog';

const SWATCH_TOKENS: TokenName[] = [
  'color-bg',
  'color-surface',
  'color-text',
  'color-accent',
  'color-cat-vector',
];
const EDITABLE = (Object.keys(TOKENS) as TokenName[]).filter(
  (k) => (TOKENS[k] as { editable?: boolean }).editable,
);

function downloadJson(name: string, data: unknown) {
  const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' });
  const a = document.createElement('a');
  a.href = URL.createObjectURL(blob);
  a.download = `${name.replace(/[^\w-]+/g, '-').toLowerCase() || 'theme'}.json`;
  a.click();
  URL.revokeObjectURL(a.href);
}

function ThemeCard({
  label,
  theme,
  active,
  onClick,
}: {
  label: string;
  theme: ThemeFile;
  active: boolean;
  onClick: () => void;
}) {
  const tokens = resolveTokens(theme);
  return (
    <button type="button" className={s.theme} aria-pressed={active} onClick={onClick}>
      <span className={s.swatches} aria-hidden>
        {SWATCH_TOKENS.map((k) => (
          <span key={k} style={{ '--sw': tokens[k] } as CSSProperties} />
        ))}
      </span>
      <span className={s.themeName}>{label}</span>
    </button>
  );
}

function Appearance() {
  const { t, lang, setLang } = useI18n();
  const settings = useUserSettings();
  const saveSettings = useSetUserSettings();
  const { selection, setSelection, themes, active, reloadUserThemes } = useTheme();
  const file = useRef<HTMLInputElement>(null);
  const [problems, setProblems] = useState<string[] | null>(null);
  const [error, setError] = useState<unknown>(null);
  const selected = themes.find((x) => x.id === selection);

  const importFile = async (f: File) => {
    setError(null);
    setProblems(null);
    try {
      const raw = JSON.parse(await f.text());
      const { theme, problems: p } = validateTheme(raw);
      if (!theme) {
        setError(new Error(t('settings.themeInvalid', { problems: p.join(', ') })));
        return;
      }
      const r = await api.post<{ id: string }>('/themes', theme);
      await reloadUserThemes();
      setSelection(`user:${r.id}`);
      if (p.length) setProblems(p);
    } catch (e) {
      setError(e);
    }
  };

  const remove = async (entry: ThemeEntry) => {
    await api.del(`/themes/${entry.id.replace(/^user:/, '')}`);
    if (selection === entry.id) setSelection('system');
    await reloadUserThemes();
  };

  return (
    <section className={s.section}>
      <h2 className={s.sectionTitle}>{t('settings.appearance')}</h2>
      <Field label={t('settings.language')}>
        <select className={ui.input} value={lang} onChange={(e) => setLang(e.target.value as Lang)}>
          <option value="de">Deutsch</option>
          <option value="en">English</option>
        </select>
      </Field>
      <label className={ui.hint}>
        <input
          type="checkbox"
          checked={settings.data?.show_folder_facet === true}
          disabled={!settings.data}
          onChange={(e) => saveSettings({ show_folder_facet: e.target.checked })}
        />{' '}
        {t('settings.showFolderFacet')}
      </label>
      <span className={ui.label}>{t('settings.theme')}</span>
      <div className={s.themes}>
        <ThemeCard
          label={t('settings.themeSystem')}
          theme={active}
          active={selection === 'system'}
          onClick={() => setSelection('system')}
        />
        {themes.map((x) => (
          <ThemeCard
            key={x.id}
            label={x.theme.name}
            theme={x.theme}
            active={selection === x.id}
            onClick={() => setSelection(x.id)}
          />
        ))}
      </div>
      <ErrorBox error={error} />
      {problems && (
        <div className={ui.notice}>
          {t('settings.themeProblems')}
          <ul className={s.problems}>
            {problems.map((p) => (
              <li key={p}>{p}</li>
            ))}
          </ul>
        </div>
      )}
      <div className={ui.row}>
        <Button icon="upload" onClick={() => file.current?.click()}>
          {t('settings.import')}
        </Button>
        <input
          ref={file}
          type="file"
          accept="application/json,.json"
          hidden
          onChange={(e) => {
            const f = e.target.files?.[0];
            if (f) importFile(f);
            e.target.value = '';
          }}
        />
        <Button icon="download" onClick={() => downloadJson(active.name, active)}>
          {t('settings.export')}
        </Button>
        {selected && !selected.builtin && (
          <Button variant="ghost" icon="trash" onClick={() => remove(selected)}>
            {t('settings.deleteTheme')}
          </Button>
        )}
      </div>
    </section>
  );
}

function ThemeEditor() {
  const { t } = useI18n();
  const { active, setPreview, reloadUserThemes, setSelection } = useTheme();
  const [base] = useState<ThemeFile>(active);
  const [values, setValues] = useState<Partial<Record<TokenName, string>>>({});
  const [name, setName] = useState('');
  const [error, setError] = useState<unknown>(null);
  const resolved = useMemo(() => resolveTokens(base), [base]);

  const draft = useMemo<ThemeFile>(
    () => ({
      name: name.trim() || base.name,
      author: undefined,
      schemaVersion: TOKEN_SCHEMA_VERSION,
      base: base.base,
      tokens: { ...base.tokens, ...values },
    }),
    [base, values, name],
  );

  // Live preview while editing; restored when leaving the page.
  useEffect(() => {
    setPreview(Object.keys(values).length ? draft : null);
  }, [draft, values, setPreview]);
  useEffect(() => () => setPreview(null), [setPreview]);

  const save = async () => {
    try {
      const r = await api.post<{ id: string }>('/themes', draft);
      await reloadUserThemes();
      setSelection(`user:${r.id}`);
      setValues({});
      setName('');
    } catch (e) {
      setError(e);
    }
  };

  return (
    <section className={s.section}>
      <h2 className={s.sectionTitle}>{t('settings.editor')}</h2>
      <p className={ui.hint}>{t('settings.editorHint')}</p>
      <div className={s.editor}>
        {EDITABLE.map((k) => {
          const kind = TOKENS[k].kind;
          const current = values[k] ?? resolved[k];
          const valid = isValidTokenValue(kind, current);
          return (
            <label key={k} className={s.token}>
              <span className={s.tokenName}>{k}</span>
              {kind === 'color' ? (
                <input
                  type="color"
                  className={s.colorInput}
                  value={toHex(parseColor(current) ?? { r: 0, g: 0, b: 0, a: 1 })}
                  onChange={(e) => setValues((v) => ({ ...v, [k]: e.target.value }))}
                />
              ) : (
                <input
                  className={`${ui.input} ${s.textInput}`}
                  value={current}
                  aria-invalid={!valid}
                  onChange={(e) => setValues((v) => ({ ...v, [k]: e.target.value }))}
                />
              )}
            </label>
          );
        })}
      </div>
      <ErrorBox error={error} />
      <div className={ui.row}>
        <input
          className={ui.input}
          placeholder={t('settings.themeName')}
          aria-label={t('settings.themeName')}
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <Button
          variant="primary"
          disabled={!name.trim() || !Object.keys(values).length}
          onClick={save}
        >
          {t('settings.saveTheme')}
        </Button>
        <Button
          variant="ghost"
          disabled={!Object.keys(values).length}
          onClick={() => setValues({})}
        >
          {t('common.cancel')}
        </Button>
      </div>
    </section>
  );
}

function CustomCss() {
  const { t } = useI18n();
  const { customCss, setCustomCss } = useTheme();
  const [draft, setDraft] = useState(customCss);
  return (
    <section className={s.section}>
      <h2 className={s.sectionTitle}>{t('settings.customCss')}</h2>
      <p className={ui.hint}>{t('settings.customCssHint')}</p>
      <textarea
        className={`${ui.input} ${s.code}`}
        spellCheck={false}
        value={draft}
        aria-label={t('settings.customCss')}
        onChange={(e) => setDraft(e.target.value)}
      />
      <div className={ui.row}>
        <Button
          variant="primary"
          disabled={draft === customCss}
          onClick={() => setCustomCss(draft)}
        >
          {t('common.save')}
        </Button>
      </div>
    </section>
  );
}

function Security() {
  const { t } = useI18n();
  const session = useSession();
  const qc = useQueryClient();
  const [current, setCurrent] = useState('');
  const [next, setNext] = useState('');
  const [error, setError] = useState<unknown>(null);
  const [done, setDone] = useState(false);
  const d = session.data;
  if (!d) return null;
  const submit = async (password: string | null) => {
    setError(null);
    setDone(false);
    try {
      await api.put('/password', { current: current || null, password });
      setCurrent('');
      setNext('');
      setDone(true);
      qc.invalidateQueries({ queryKey: ['session'] });
    } catch (e) {
      setError(e);
    }
  };
  return (
    <section className={s.section}>
      <h2 className={s.sectionTitle}>{t('settings.security')}</h2>
      <p className={d.password_set ? ui.muted : ui.notice}>
        {d.password_from_env
          ? t('settings.passwordFromEnv')
          : d.password_set
            ? t('settings.passwordActive')
            : t('settings.passwordNone')}
      </p>
      {!d.password_from_env && (
        <form
          className={ui.row}
          onSubmit={(e) => {
            e.preventDefault();
            submit(next);
          }}
        >
          {d.password_set && (
            <Field label={t('settings.password')}>
              <input
                className={ui.input}
                type="password"
                autoComplete="current-password"
                value={current}
                onChange={(e) => setCurrent(e.target.value)}
              />
            </Field>
          )}
          <Field label={t('settings.passwordNew')}>
            <input
              className={ui.input}
              type="password"
              autoComplete="new-password"
              minLength={8}
              value={next}
              onChange={(e) => setNext(e.target.value)}
            />
          </Field>
          <Button type="submit" variant="primary" disabled={next.length < 8}>
            {t('settings.passwordSet')}
          </Button>
          {d.password_set && (
            <Button variant="ghost" onClick={() => submit(null)} disabled={!current}>
              {t('settings.passwordRemove')}
            </Button>
          )}
        </form>
      )}
      {done && <p className={ui.muted}>{t('detail.saved')}</p>}
      <ErrorBox error={error} />
    </section>
  );
}

function StorageRow({ f, onChanged }: { f: StorageFolder; onChanged: (s: Storage) => void }) {
  const { t } = useI18n();
  const [picking, setPicking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const set = async (path: string | null) => {
    setBusy(true);
    setError(null);
    try {
      onChanged(await api.put<Storage>(`/storage/${f.kind}`, { path }));
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Field
      label={f.kind === 'previews' ? t('storage.previews') : t('storage.uploads')}
      hint={f.kind === 'previews' ? t('storage.previewsHint') : t('storage.uploadsHint')}
    >
      <div className={ui.row}>
        <code className={s.path}>{f.path}</code>
        {f.locked ? (
          <span className={ui.muted}>{t('storage.locked')}</span>
        ) : (
          <>
            <Button small icon="folder" disabled={busy} onClick={() => setPicking(true)}>
              {t('storage.change')}
            </Button>
            {!f.is_default && (
              <Button small variant="ghost" disabled={busy} onClick={() => set(null)}>
                {t('storage.reset')}
              </Button>
            )}
          </>
        )}
      </div>
      <ErrorBox error={error} />
      {picking && (
        <FolderPicker
          initial={f.path}
          onClose={() => setPicking(false)}
          onPick={(p) => {
            setPicking(false);
            set(p);
          }}
        />
      )}
    </Field>
  );
}

function StorageSection() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const storage = useQuery({ queryKey: ['storage'], queryFn: () => api.get<Storage>('/storage') });
  const scrollTarget = useRef<HTMLElement>(null);
  const loaded = !!storage.data;
  // Linked as `/settings#storage` (Libraries page); the section appears once loaded.
  useEffect(() => {
    if (loaded && window.location.hash === '#storage') {
      scrollTarget.current?.scrollIntoView({ block: 'start' });
    }
  }, [loaded]);
  if (!storage.data) return null;
  const changed = (next: Storage) => {
    qc.setQueryData(['storage'], next);
    qc.invalidateQueries({ queryKey: ['libraries'] });
    qc.invalidateQueries({ queryKey: ['designs'] });
    qc.invalidateQueries({ queryKey: ['design'] });
  };
  return (
    <section id="storage" ref={scrollTarget} className={s.section}>
      <h2 className={s.sectionTitle}>{t('storage.title')}</h2>
      <p className={ui.hint}>{t('storage.hint', { dir: storage.data.data_dir })}</p>
      {storage.data.folders.map((f) => (
        <StorageRow key={f.kind} f={f} onChanged={changed} />
      ))}
    </section>
  );
}

interface BackupOverview {
  settings: { interval_hours: number; keep: number; dir: string | null };
  dir: string;
  default_dir: string;
  backups: { name: string; size: number; created: number; kind: 'auto' | 'manual' }[];
}

const BACKUP_INTERVALS = [0, 6, 24, 168];

/** API tokens let external tools (e.g. shapesmith) send files via `/api/v1/import`. */
function ApiTokens() {
  const { t, fmtDate } = useI18n();
  const qc = useQueryClient();
  const tokens = useQuery({
    queryKey: ['tokens'],
    queryFn: () => api.get<ApiToken[]>('/tokens'),
  });
  const [name, setName] = useState('');
  const [created, setCreated] = useState<{ name: string; token: string } | null>(null);
  const [copied, setCopied] = useState(false);
  const [revoking, setRevoking] = useState<number | null>(null);
  const [error, setError] = useState<unknown>(null);
  const canCopy = typeof navigator !== 'undefined' && !!navigator.clipboard;
  const run = async (fn: () => Promise<unknown>) => {
    setError(null);
    try {
      await fn();
      qc.invalidateQueries({ queryKey: ['tokens'] });
    } catch (e) {
      setError(e);
    }
  };
  const list = tokens.data ?? [];
  return (
    <section className={s.section}>
      <h2 className={s.sectionTitle}>{t('tokens.title')}</h2>
      <p className={ui.hint}>{t('tokens.hint')}</p>
      <form
        className={ui.row}
        onSubmit={(e) => {
          e.preventDefault();
          run(async () => {
            const r = await api.post<{ name: string; token: string }>('/tokens', {
              name: name.trim(),
            });
            setCreated(r);
            setCopied(false);
            setName('');
          });
        }}
      >
        <Field label={t('tokens.name')}>
          <input
            className={ui.input}
            value={name}
            maxLength={100}
            placeholder="shapesmith"
            onChange={(e) => setName(e.target.value)}
          />
        </Field>
        <Button type="submit" icon="plus" disabled={!name.trim()}>
          {t('tokens.create')}
        </Button>
      </form>
      {created && (
        <div className={s.newToken}>
          <p className={ui.notice}>{t('tokens.once', { name: created.name })}</p>
          <div className={ui.row}>
            <input
              className={`${ui.input} ${s.tokenValue}`}
              readOnly
              value={created.token}
              aria-label={t('tokens.token')}
              onFocus={(e) => e.target.select()}
            />
            {canCopy && (
              <Button
                small
                icon={copied ? 'check' : 'copy'}
                onClick={() =>
                  navigator.clipboard.writeText(created.token).then(() => setCopied(true))
                }
              >
                {copied ? t('tokens.copied') : t('tokens.copy')}
              </Button>
            )}
            <Button small variant="ghost" onClick={() => setCreated(null)}>
              {t('tokens.done')}
            </Button>
          </div>
        </div>
      )}
      <ErrorBox error={error} />
      {list.length > 0 ? (
        <ul className={s.backups}>
          {list.map((tok) => (
            <li key={tok.id} className={s.tokenRow}>
              <strong>{tok.name}</strong>
              <span className={ui.muted}>
                {t('tokens.createdAt', { date: fmtDate(tok.created_at) })} ·{' '}
                {tok.last_used_at
                  ? t('tokens.lastUsed', { date: fmtDate(tok.last_used_at) })
                  : t('tokens.neverUsed')}
              </span>
              {revoking === tok.id ? (
                <span className={ui.row}>
                  <Button
                    small
                    variant="danger"
                    onClick={() => {
                      setRevoking(null);
                      run(() => api.del(`/tokens/${tok.id}`));
                    }}
                  >
                    {t('tokens.revokeConfirm')}
                  </Button>
                  <Button small variant="ghost" onClick={() => setRevoking(null)}>
                    {t('common.cancel')}
                  </Button>
                </span>
              ) : (
                <Button small variant="ghost" icon="trash" onClick={() => setRevoking(tok.id)}>
                  {t('tokens.revoke')}
                </Button>
              )}
            </li>
          ))}
        </ul>
      ) : (
        tokens.isSuccess && <p className={ui.muted}>{t('tokens.none')}</p>
      )}
    </section>
  );
}

function BackupSection() {
  const { t, fmtDate, fmtBytes } = useI18n();
  const qc = useQueryClient();
  const data = useQuery({
    queryKey: ['backups'],
    queryFn: () => api.get<BackupOverview>('/backups'),
  });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [picking, setPicking] = useState(false);
  const run = async (fn: () => Promise<BackupOverview>) => {
    setBusy(true);
    setError(null);
    try {
      qc.setQueryData(['backups'], await fn());
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  const o = data.data;
  if (!o) return null;
  const save = (patch: Partial<BackupOverview['settings']>) =>
    run(() => api.put<BackupOverview>('/backups/settings', { ...o.settings, ...patch }));
  const isDefault = o.dir === o.default_dir;
  return (
    <section className={s.section}>
      <h2 className={s.sectionTitle}>{t('backup.title')}</h2>
      <p className={ui.hint}>{t('backup.hint')}</p>
      <div className={ui.row}>
        <Button
          variant="primary"
          icon="download"
          disabled={busy}
          onClick={() => run(() => api.post<BackupOverview>('/backups'))}
        >
          {busy ? t('backup.running') : t('backup.now')}
        </Button>
      </div>
      <ErrorBox error={error} />
      <div className={ui.row}>
        <Field label={t('backup.auto')}>
          <select
            className={ui.input}
            value={o.settings.interval_hours}
            onChange={(e) => save({ interval_hours: Number(e.target.value) })}
          >
            {BACKUP_INTERVALS.map((h) => (
              <option key={h} value={h}>
                {t(`backup.every.${h}` as TKey)}
              </option>
            ))}
          </select>
        </Field>
        {o.settings.interval_hours > 0 && (
          <Field label={t('backup.keep')}>
            <input
              className={ui.input}
              type="number"
              min={1}
              max={1000}
              value={o.settings.keep}
              onChange={(e) => {
                const keep = Number(e.target.value);
                if (keep >= 1) save({ keep });
              }}
            />
          </Field>
        )}
      </div>
      <Field label={t('backup.dir')}>
        <div className={ui.row}>
          <code className={s.path}>{o.dir}</code>
          <Button small icon="folder" disabled={busy} onClick={() => setPicking(true)}>
            {t('storage.change')}
          </Button>
          {!isDefault && (
            <Button small variant="ghost" disabled={busy} onClick={() => save({ dir: null })}>
              {t('storage.reset')}
            </Button>
          )}
        </div>
      </Field>
      {o.backups.length > 0 ? (
        <ul className={s.backups}>
          {o.backups.slice(0, 10).map((b) => (
            <li key={b.name}>
              <span>{fmtDate(b.created)}</span>
              <span className={ui.muted}>
                {b.kind === 'auto' ? t('backup.kindAuto') : t('backup.kindManual')} ·{' '}
                {fmtBytes(b.size)}
              </span>
              <a href={`/api/backups/${encodeURIComponent(b.name)}`} download>
                {t('detail.download')}
              </a>
            </li>
          ))}
        </ul>
      ) : (
        <p className={ui.muted}>{t('backup.none')}</p>
      )}
      <p className={ui.hint}>{t('backup.restore')}</p>
      {picking && (
        <FolderPicker
          initial={o.dir}
          onClose={() => setPicking(false)}
          onPick={(p) => {
            setPicking(false);
            save({ dir: p });
          }}
        />
      )}
    </section>
  );
}

function Maintenance() {
  const { t } = useI18n();
  const [queued, setQueued] = useState<number | null>(null);
  return (
    <section className={s.section}>
      <h2 className={s.sectionTitle}>{t('settings.maintenance')}</h2>
      <div className={ui.row}>
        <Button
          icon="refresh"
          onClick={() =>
            api.post<{ queued: number }>('/reprocess').then((r) => setQueued(r.queued))
          }
        >
          {t('settings.reprocessAll')}
        </Button>
        {queued !== null && (
          <span className={ui.muted}>{t('settings.reprocessQueued', { count: queued })}</span>
        )}
      </div>
      <div className={ui.row}>
        <a href="/api/diagnostics" download>
          <Button icon="download" tabIndex={-1}>
            {t('settings.diagnostics')}
          </Button>
        </a>
      </div>
      <p className={ui.hint}>{t('settings.diagnosticsHint')}</p>
    </section>
  );
}

function UpdatesSection() {
  const { t, fmtDate } = useI18n();
  const qc = useQueryClient();
  const update = useUpdate();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [open, setOpen] = useState(false);
  const run = async (fn: () => Promise<UpdateStatus>) => {
    setBusy(true);
    setError(null);
    try {
      qc.setQueryData(['update'], await fn());
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  const u = update.data;
  if (!u) return null;
  const latest = u.releases[0];
  return (
    <section className={s.section}>
      <h2 className={s.sectionTitle}>{t('update.section')}</h2>
      <label className={ui.hint}>
        <input
          type="checkbox"
          checked={u.enabled}
          disabled={u.locked || busy}
          onChange={(e) =>
            run(() => api.put<UpdateStatus>('/update/settings', { enabled: e.target.checked }))
          }
        />{' '}
        {t('update.auto')}
      </label>
      <p className={ui.hint}>{u.locked ? t('update.locked') : t('update.autoHint')}</p>
      <div className={ui.row}>
        <Button
          icon="refresh"
          disabled={busy || u.checking}
          onClick={() => run(() => api.post<UpdateStatus>('/update/check'))}
        >
          {busy || u.checking ? t('update.checking') : t('update.checkNow')}
        </Button>
        {latest ? (
          <Button variant="primary" onClick={() => setOpen(true)}>
            {t('update.available', { version: latest.version })}
          </Button>
        ) : (
          u.checked_at && !u.error && <span className={ui.muted}>{t('update.upToDate')}</span>
        )}
      </div>
      {u.checked_at && (
        <p className={ui.hint}>{t('update.lastCheck', { date: fmtDate(u.checked_at) })}</p>
      )}
      {u.error && <ErrorBox error={new Error(t('update.checkFailed', { error: u.error }))} />}
      <ErrorBox error={error} />
      {open && <UpdateDialog status={u} onClose={() => setOpen(false)} />}
    </section>
  );
}

interface ProgramDraft {
  programs: Program[];
  links: Record<string, boolean>;
}

function baseName(path: string) {
  return path.split(/[\\/]/).pop() ?? path;
}

/** A new program from a chosen file: name and file types from a known program. */
function programFromPath(path: string, presets: ProgramPreset[]): Program {
  const file = baseName(path);
  const norm = file.toLowerCase().replace(/[^a-z0-9]/g, '');
  const preset = presets.find((p) => norm.includes(p.key));
  return {
    id: '',
    name: preset?.name ?? file.replace(/\.(exe|app|appimage)$/i, ''),
    path,
    args: [],
    extensions: preset?.extensions ?? [],
    preset: preset?.id ?? null,
  };
}

/** Programs for "Open with": added by the user, known ones suggested. */
function ExternalPrograms() {
  const { t } = useI18n();
  const qc = useQueryClient();
  const settings = useQuery({
    queryKey: ['programs', 'settings'],
    queryFn: () => api.get<ProgramSettings>('/programs/settings'),
  });
  const editable = settings.data?.editable === true;
  const suggestions = useQuery({
    queryKey: ['programs', 'suggestions'],
    queryFn: () => api.get<ProgramSuggestion[]>('/programs/suggestions'),
    enabled: editable,
  });
  const [draft, setDraft] = useState<ProgramDraft | null>(null);
  // Index of the program whose path is being chosen; -1 = a new program.
  const [picking, setPicking] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const data = settings.data;
  const scrollTarget = useRef<HTMLElement>(null);
  const loaded = !!data;
  // Linkable as `/settings#programs`; the section appears once loaded.
  useEffect(() => {
    if (loaded && window.location.hash === '#programs') {
      scrollTarget.current?.scrollIntoView({ block: 'start' });
    }
  }, [loaded]);
  if (!data) return null;
  const current: ProgramDraft = draft ?? {
    programs: data.programs,
    links: Object.fromEntries(data.links.map((l) => [l.id, l.enabled])),
  };
  const update = (next: ProgramDraft) => {
    setSaved(false);
    setDraft(next);
  };
  const setProgram = (i: number, v: Partial<Program>) =>
    update({
      ...current,
      programs: current.programs.map((p, j) => (j === i ? { ...p, ...v } : p)),
    });
  const added = new Set(current.programs.map((p) => p.preset ?? p.path));
  const open = (suggestions.data ?? []).filter((x) => !added.has(x.preset) && !added.has(x.path));
  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      qc.setQueryData(
        ['programs', 'settings'],
        await api.put<ProgramSettings>('/programs/settings', current),
      );
      qc.invalidateQueries({ queryKey: ['programs'] });
      setDraft(null);
      setSaved(true);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <section id="programs" ref={scrollTarget} className={s.section}>
      <h2 className={s.sectionTitle}>{t('programs.section')}</h2>
      <p className={ui.hint}>{t('programs.hint')}</p>
      {!editable && <p className={ui.muted}>{t('programs.readOnly')}</p>}
      {current.programs.length === 0 && <p className={ui.muted}>{t('programs.empty')}</p>}
      <ul className={s.apps}>
        {current.programs.map((p, i) => (
          <li key={p.id || `new-${i}`} className={`${s.app} ${s.appCard}`}>
            <div className={ui.row}>
              <input
                className={`${ui.input} ${s.appName}`}
                value={p.name}
                disabled={!editable}
                aria-label={t('programs.name')}
                onChange={(e) => setProgram(i, { name: e.target.value })}
              />
              {editable && (
                <Button
                  small
                  variant="ghost"
                  icon="trash"
                  onClick={() =>
                    update({ ...current, programs: current.programs.filter((_, j) => j !== i) })
                  }
                >
                  {t('programs.remove')}
                </Button>
              )}
            </div>
            <div className={ui.row}>
              <code className={s.path}>{[p.path, ...p.args].join(' ')}</code>
              {editable && (
                <Button small icon="folder" onClick={() => setPicking(i)}>
                  {t('programs.change')}
                </Button>
              )}
            </div>
            <span className={ui.hint}>{t('programs.extensions')}</span>
            <input
              className={`${ui.input} ${s.appExtensions}`}
              value={p.extensions.join(', ')}
              disabled={!editable}
              placeholder={t('programs.extensions')}
              aria-label={`${p.name}: ${t('programs.extensions')}`}
              spellCheck={false}
              onChange={(e) =>
                setProgram(i, { extensions: e.target.value.split(',').map((x) => x.trim()) })
              }
            />
          </li>
        ))}
      </ul>
      {editable && (
        <div className={ui.row}>
          <Button icon="plus" onClick={() => setPicking(-1)}>
            {t('programs.add')}
          </Button>
        </div>
      )}
      {editable && open.length > 0 && (
        <div className={s.app}>
          <span className={ui.hint}>{t('programs.found')}</span>
          <ul className={s.apps}>
            {open.map((x) => (
              <li key={x.path} className={ui.row}>
                <strong>{x.name}</strong>
                <code className={s.path}>{[x.path, ...x.args].join(' ')}</code>
                <Button
                  small
                  icon="plus"
                  onClick={() =>
                    update({
                      ...current,
                      programs: [
                        ...current.programs,
                        {
                          id: '',
                          name: x.name,
                          path: x.path,
                          args: x.args,
                          extensions: x.extensions,
                          preset: x.preset,
                        },
                      ],
                    })
                  }
                >
                  {t('programs.take')}
                </Button>
              </li>
            ))}
          </ul>
        </div>
      )}
      <h3 className={s.subTitle}>{t('programs.links')}</h3>
      <p className={ui.hint}>{t('programs.linksHint')}</p>
      {data.links.map((l) => (
        <label key={l.id} className={ui.hint}>
          <input
            type="checkbox"
            disabled={!editable}
            checked={current.links[l.id] ?? true}
            onChange={(e) =>
              update({ ...current, links: { ...current.links, [l.id]: e.target.checked } })
            }
          />{' '}
          {t('programs.linkItem', { name: l.name, types: l.extensions.join(', ') })}
        </label>
      ))}
      {editable && (
        <div className={ui.row}>
          <Button variant="primary" disabled={busy || !draft} onClick={save}>
            {t('common.save')}
          </Button>
          {saved && <span className={ui.muted}>{t('programs.saved')}</span>}
        </div>
      )}
      <ErrorBox error={error} />
      {picking !== null && (
        <FolderPicker
          mode="program"
          initial={
            picking >= 0 ? current.programs[picking]?.path.replace(/[\\/][^\\/]*$/, '') : undefined
          }
          onClose={() => setPicking(null)}
          onPick={(path) => {
            if (picking >= 0) {
              setProgram(picking, { path, args: [] });
            } else {
              update({
                ...current,
                programs: [...current.programs, programFromPath(path, data.presets)],
              });
            }
            setPicking(null);
          }}
        />
      )}
    </section>
  );
}

function About() {
  const { t } = useI18n();
  const info = useInfo();
  if (!info.data) return null;
  return (
    <section className={s.section}>
      <h2 className={s.sectionTitle}>{t('settings.about')}</h2>
      <p>{t('settings.version', { version: info.data.version, commit: info.data.commit })}</p>
      {info.data.feedback_url && (
        <a href={info.data.feedback_url} target="_blank" rel="noreferrer noopener">
          {t('nav.feedback')}
        </a>
      )}
    </section>
  );
}

export function SettingsPage() {
  const { t } = useI18n();
  return (
    <div className={s.page}>
      <h1 className={s.title}>{t('settings.title')}</h1>
      <Appearance />
      <ThemeEditor />
      <CustomCss />
      <Security />
      <ApiTokens />
      <StorageSection />
      <BackupSection />
      <Maintenance />
      <ExternalPrograms />
      <UpdatesSection />
      <About />
    </div>
  );
}
