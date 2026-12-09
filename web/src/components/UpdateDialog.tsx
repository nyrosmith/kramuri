import { useEffect, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import s from './UpdateDialog.module.css';
import { Modal } from './Modal';
import { Button, ErrorBox, ui } from './ui';
import { Markdown } from '../lib/markdown';
import { useI18n } from '../i18n';
import type { Lang } from '../i18n';
import { api } from '../api/client';
import type { ReleaseNotes, UpdateStatus } from '../api/types';
import { useUpdate } from '../lib/hooks';

/** Notes in the UI language, else English, else the whole release body. */
export function pickNotes(notes: ReleaseNotes, lang: Lang): string {
  return notes[lang] ?? notes.en ?? notes.raw;
}

const DISMISSED_KEY = 'kramuri.update.dismissed';
/** Give up waiting for the restarted server after this long. */
const RESTART_TIMEOUT_MS = 180_000;

function dismissedVersion(): string | null {
  try {
    return localStorage.getItem(DISMISSED_KEY);
  } catch {
    return null;
  }
}

/** Sidebar notice "Version X is available" until it is dismissed for that version. */
export function UpdateNotice() {
  const { t } = useI18n();
  const update = useUpdate();
  const [dismissed, setDismissed] = useState(dismissedVersion);
  const [open, setOpen] = useState(false);
  const latest = update.data?.releases[0];
  if (!update.data || !latest) return null;
  const hidden = dismissed === latest.version && !open;
  return (
    <>
      {!hidden && (
        <div className={s.notice}>
          <span className={s.noticeText}>{t('update.available', { version: latest.version })}</span>
          <div className={s.noticeActions}>
            <Button small variant="primary" onClick={() => setOpen(true)}>
              {t('update.details')}
            </Button>
            <Button
              small
              variant="ghost"
              icon="close"
              aria-label={t('update.dismiss')}
              title={t('update.dismiss')}
              onClick={() => {
                try {
                  localStorage.setItem(DISMISSED_KEY, latest.version);
                } catch {
                  // private mode: dismissed for this page only
                }
                setDismissed(latest.version);
              }}
            />
          </div>
        </div>
      )}
      {open && <UpdateDialog status={update.data} onClose={() => setOpen(false)} />}
    </>
  );
}

type Phase = 'idle' | 'confirm' | 'installing' | 'timeout';

export function UpdateDialog({ status, onClose }: { status: UpdateStatus; onClose: () => void }) {
  const { t, lang } = useI18n();
  const qc = useQueryClient();
  const [phase, setPhase] = useState<Phase>(status.installing ? 'installing' : 'idle');
  const [error, setError] = useState<unknown>(null);
  const latest = status.releases[0];
  const target = latest?.version;

  // While installing: watch the old server for a failure, then wait for the new version.
  useEffect(() => {
    if (phase !== 'installing' || !target) return;
    const started = Date.now();
    let stop = false;
    const tick = async () => {
      if (stop) return;
      try {
        const s = await api.get<UpdateStatus>('/update');
        if (s.current === target) {
          window.location.reload();
          return;
        }
        if (!s.installing && s.install_error) {
          qc.setQueryData(['update'], s);
          setError(new Error(s.install_error));
          setPhase('idle');
          return;
        }
      } catch {
        // Server is restarting.
      }
      if (Date.now() - started > RESTART_TIMEOUT_MS) {
        setPhase('timeout');
        return;
      }
      window.setTimeout(tick, 1500);
    };
    const id = window.setTimeout(tick, 1500);
    return () => {
      stop = true;
      window.clearTimeout(id);
    };
  }, [phase, target, qc]);

  if (!latest) return null;
  const busy = phase === 'installing';
  const canInstall =
    status.install_mode === 'windows' && latest.windows_asset?.sha256 != null && !busy;

  const install = async () => {
    setError(null);
    try {
      qc.setQueryData(['update'], await api.post<UpdateStatus>('/update/install'));
      setPhase('installing');
    } catch (e) {
      setError(e);
      setPhase('idle');
    }
  };

  const footer =
    phase === 'confirm' ? (
      <>
        <Button onClick={() => setPhase('idle')}>{t('common.cancel')}</Button>
        <Button variant="primary" onClick={install}>
          {t('update.installConfirm')}
        </Button>
      </>
    ) : (
      <>
        <a href={latest.html_url} target="_blank" rel="noopener noreferrer">
          {t('update.onGithub')}
        </a>
        <Button onClick={onClose} disabled={busy}>
          {t('common.close')}
        </Button>
        {canInstall && (
          <Button variant="primary" icon="download" onClick={() => setPhase('confirm')}>
            {t('update.install')}
          </Button>
        )}
      </>
    );

  return (
    <Modal
      wide
      title={t('update.title', { version: latest.version })}
      onClose={busy ? () => {} : onClose}
      footer={footer}
    >
      <p className={ui.muted}>
        {t('update.current', { current: status.current, latest: latest.version })}
      </p>
      {phase === 'confirm' && <p className={s.callout}>{t('update.confirmText')}</p>}
      {phase === 'installing' && (
        <p className={s.callout} role="status">
          {t('update.installing')}
        </p>
      )}
      {phase === 'timeout' && <p className={s.callout}>{t('update.timeout')}</p>}
      <ErrorBox error={error} />
      {status.install_mode === 'windows' && !latest.windows_asset?.sha256 && (
        <p className={ui.hint}>{t('update.noPackage')}</p>
      )}
      {status.install_mode === 'docker' && (
        <div className={s.howto}>
          <p>{t('update.dockerHint')}</p>
          <pre>
            <code>{`docker pull ghcr.io/nyrosmith/kramuri:${latest.version}`}</code>
          </pre>
          <p className={ui.hint}>{t('update.dockerRecreate')}</p>
        </div>
      )}
      {status.install_mode === 'deb' && (
        <div className={s.howto}>
          {latest.deb_asset ? (
            <>
              <p>{t('update.debHint')}</p>
              <p>
                <a href={latest.deb_asset.url} download>
                  {latest.deb_asset.name}
                </a>
              </p>
              <pre>
                <code>{`sudo apt install ./${latest.deb_asset.name}`}</code>
              </pre>
              <p className={ui.hint}>{t('update.debRestart')}</p>
            </>
          ) : (
            <p className={ui.hint}>{t('update.manualHint')}</p>
          )}
        </div>
      )}
      {status.install_mode === 'manual' && <p className={ui.hint}>{t('update.manualHint')}</p>}
      <div className={s.releases}>
        {status.releases.map((r, i) => {
          const body = (
            <Markdown className={s.notes} text={pickNotes(r.notes, lang) || t('update.noNotes')} />
          );
          const head = (
            <>
              <span className={s.version}>{r.name ?? `v${r.version}`}</span>
              {r.published_at && (
                <span className={ui.muted}>
                  {new Date(r.published_at).toLocaleDateString(lang)}
                </span>
              )}
            </>
          );
          return i === 0 ? (
            <section key={r.version} className={s.release}>
              <div className={s.releaseHead}>{head}</div>
              {body}
            </section>
          ) : (
            <details key={r.version} className={s.release}>
              <summary className={s.releaseHead}>{head}</summary>
              {body}
            </details>
          );
        })}
      </div>
    </Modal>
  );
}
