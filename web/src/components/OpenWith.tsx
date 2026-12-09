import { useEffect, useRef, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import s from './OpenWith.module.css';
import { Button } from './ui';
import { useI18n } from '../i18n';
import { api } from '../api/client';
import type { ProgramMenuEntry } from '../api/types';

export function usePrograms() {
  return useQuery({
    queryKey: ['programs'],
    queryFn: () => api.get<ProgramMenuEntry[]>('/programs'),
    staleTime: 60_000,
  });
}

function extension(name: string) {
  const i = name.lastIndexOf('.');
  return i < 0 ? '' : name.slice(i + 1).toLowerCase();
}

const isMac = () => /Mac/.test(navigator.platform || navigator.userAgent);

/** "Open with" menu for one file: programs that open its type. */
export function OpenWith({
  fileId,
  fileName,
  onError,
}: {
  fileId: number;
  fileName: string;
  onError: (e: unknown) => void;
}) {
  const { t } = useI18n();
  const apps = usePrograms();
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent | KeyboardEvent) => {
      if (
        e instanceof KeyboardEvent ? e.key === 'Escape' : !root.current?.contains(e.target as Node)
      )
        setOpen(false);
    };
    document.addEventListener('mousedown', close);
    document.addEventListener('keydown', close);
    return () => {
      document.removeEventListener('mousedown', close);
      document.removeEventListener('keydown', close);
    };
  }, [open]);
  const ext = extension(fileName);
  const matching = (apps.data ?? []).filter((a) => a.extensions.includes(ext));
  if (matching.length === 0) return null;

  const run = async (a: ProgramMenuEntry) => {
    setOpen(false);
    onError(null);
    try {
      if (a.method === 'launch') {
        await api.post(`/files/${fileId}/open`, { program: a.id });
      } else {
        const { path } = await api.post<{ path: string }>(`/files/${fileId}/link`, { app: a.id });
        const template = (isMac() && a.link_template_mac) || a.link_template || '';
        const url = new URL(path, window.location.origin).href;
        window.location.assign(template.replace('{url}', encodeURIComponent(url)));
      }
    } catch (e) {
      onError(e);
    }
  };

  return (
    <div className={s.root} ref={root}>
      <Button
        small
        icon="external"
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
      >
        {t('openWith.button')}
      </Button>
      {open && (
        <ul className={s.menu} role="menu">
          {matching.map((a) => (
            <li key={a.id} role="none">
              <button type="button" role="menuitem" className={s.item} onClick={() => run(a)}>
                {a.name}
                {a.method === 'link' && <span className={s.hint}>{t('openWith.viaLink')}</span>}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
