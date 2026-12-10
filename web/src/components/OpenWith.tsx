import { useQuery } from '@tanstack/react-query';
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

/** Programs from "External programs" that open this file, and how to start one. */
export function useOpenWith(fileId: number, fileName: string, onError: (e: unknown) => void) {
  const apps = usePrograms();
  const ext = extension(fileName);
  const matching = (apps.data ?? []).filter((a) => a.extensions.includes(ext));
  const run = async (a: ProgramMenuEntry) => {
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
  return { matching, run };
}
