import { useEffect, useRef } from 'react';
import { useInfiniteQuery, useQuery, useQueryClient } from '@tanstack/react-query';
import { api } from '../api/client';
import type {
  Catalog,
  Collection,
  DesignDetail,
  Info,
  Library,
  SearchResponse,
  Session,
  TagCount,
  UpdateStatus,
} from '../api/types';

export const PAGE_SIZE = 60;

/** Per-user UI options stored on the server (`/settings`); theme and language have their
 *  own providers. */
export interface UserSettings {
  /** Folder facet in the filter panel (off by default). */
  show_folder_facet?: boolean;
}

export function useUserSettings() {
  return useQuery({
    queryKey: ['settings'],
    queryFn: () => api.get<UserSettings>('/settings'),
    staleTime: Infinity,
  });
}

export function useSetUserSettings() {
  const qc = useQueryClient();
  return async (patch: UserSettings) => {
    const next = await api.put<UserSettings>('/settings', patch);
    qc.setQueryData(['settings'], next);
  };
}

/** Update check result; refreshed hourly (the server checks GitHub once a day), every
 *  second while a check or an installation runs. */
export function useUpdate() {
  return useQuery({
    queryKey: ['update'],
    queryFn: () => api.get<UpdateStatus>('/update'),
    staleTime: 3600_000,
    refetchInterval: (q) => (q.state.data?.checking ? 1000 : 3600_000),
  });
}

export function useInfo() {
  return useQuery({
    queryKey: ['info'],
    queryFn: () => api.get<Info>('/info'),
    staleTime: Infinity,
  });
}

export function useSession() {
  return useQuery({ queryKey: ['session'], queryFn: () => api.get<Session>('/session') });
}

export function useCatalog() {
  return useQuery({ queryKey: ['catalog'], queryFn: () => api.get<Catalog>('/catalog') });
}

export function useLibraries() {
  return useQuery({
    queryKey: ['libraries'],
    queryFn: () => api.get<Library[]>('/libraries'),
    // Poll while a library is still initializing.
    refetchInterval: (q) =>
      q.state.data?.some(
        (l) =>
          l.init_phase !== 'ready' ||
          l.inventory.running ||
          l.inventory.walking ||
          l.inventory.queued ||
          l.removing,
      )
        ? 2500
        : 30000,
  });
}

/**
 * Keeps counts and result lists current while libraries are being indexed: whenever the
 * indexing state changes (phase, number of designs/files, finished previews), everything
 * that shows designs is reloaded. Mounted once in the layout.
 */
export function useIndexingSync() {
  const libs = useLibraries();
  const qc = useQueryClient();
  const signature = JSON.stringify(
    libs.data?.map((l) => [
      l.id,
      l.status,
      l.init_phase,
      l.inventory.done,
      l.stats.designs,
      l.stats.files,
      l.stats.missing,
      l.stats.previews_done,
    ]) ?? null,
  );
  const previous = useRef<string | null>(null);
  useEffect(() => {
    if (previous.current !== null && previous.current !== signature) {
      qc.invalidateQueries({ queryKey: ['catalog'] });
      qc.invalidateQueries({ queryKey: ['designs'] });
      qc.invalidateQueries({ queryKey: ['design'] });
      qc.invalidateQueries({ queryKey: ['collections'] });
    }
    previous.current = signature;
  }, [signature, qc]);
}

export function useIndexing(): boolean {
  const libs = useLibraries();
  return !!libs.data?.some((l) => l.init_phase !== 'ready' || l.inventory.running);
}

export function useSearch(q: string, sort: string | null, lang: string, base = '') {
  return useInfiniteQuery({
    queryKey: ['designs', q, sort, lang, base],
    initialPageParam: 0,
    queryFn: ({ pageParam }) => {
      const p = new URLSearchParams({
        q,
        offset: String(pageParam),
        limit: String(PAGE_SIZE),
        lang,
      });
      if (sort) p.set('sort', sort);
      if (base) p.set('base', base);
      return api.get<SearchResponse>(`/designs?${p}`);
    },
    getNextPageParam: (last) =>
      last.offset + last.items.length < last.total ? last.offset + last.items.length : undefined,
    placeholderData: (prev) => prev,
  });
}

export function useDesign(id: number) {
  const indexing = useIndexing();
  return useQuery({
    queryKey: ['design', id],
    queryFn: () => api.get<DesignDetail>(`/designs/${id}`),
    refetchInterval: (q) =>
      indexing || q.state.data?.files.some((f) => f.preview_status === 'pending') ? 3000 : false,
  });
}

export function useTags() {
  return useQuery({ queryKey: ['tags'], queryFn: () => api.get<TagCount[]>('/tags') });
}

export function useCollections() {
  return useQuery({
    queryKey: ['collections'],
    queryFn: () => api.get<Collection[]>('/collections'),
  });
}

/** Invalidates everything that shows designs (after edits). */
export function useInvalidateDesigns() {
  const qc = useQueryClient();
  return () => {
    qc.invalidateQueries({ queryKey: ['designs'] });
    qc.invalidateQueries({ queryKey: ['design'] });
    qc.invalidateQueries({ queryKey: ['catalog'] });
    qc.invalidateQueries({ queryKey: ['tags'] });
    qc.invalidateQueries({ queryKey: ['collections'] });
  };
}
