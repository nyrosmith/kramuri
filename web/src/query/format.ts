// Formats the query structure back into the search syntax. Mirrors `search::query::format`
// on the server; the server is the only parser. Facet clicks modify the structure returned
// by the server and navigate to the formatted string.

import type { Query } from '../api/types';

export type Lang = 'de' | 'en';

export function emptyQuery(): Query {
  return {
    text: [],
    not_text: [],
    categories: [],
    not_categories: [],
    tags: [],
    not_tags: [],
    types: [],
    not_types: [],
    libraries: [],
    not_libraries: [],
    collections: [],
    not_collections: [],
    folders: [],
    not_folders: [],
    favorite: null,
    missing: null,
    duplicates: null,
    sort: 'relevance',
  };
}

function quote(v: string): string {
  return v === '' || /[\s,":]/.test(v) ? `"${v.replace(/"/g, '')}"` : v;
}

function quoteText(t: string): string {
  return /[\s"]/.test(t) || t.includes(':') || t.startsWith('-') ? `"${t.replace(/"/g, '')}"` : t;
}

export function formatQuery(q: Query, lang: Lang): string {
  const k =
    lang === 'de'
      ? {
          cat: 'kat',
          typ: 'typ',
          yes: 'ja',
          no: 'nein',
          missing: 'fehlend',
          dup: 'duplikat',
          folder: 'ordner',
        }
      : {
          cat: 'cat',
          typ: 'type',
          yes: 'yes',
          no: 'no',
          missing: 'missing',
          dup: 'duplicate',
          folder: 'folder',
        };
  const parts: string[] = [];
  q.categories.forEach((c) => parts.push(`${k.cat}:${c}`));
  q.not_categories.forEach((c) => parts.push(`-${k.cat}:${c}`));
  q.tags.forEach((g) => parts.push(`tag:${g.map(quote).join(',')}`));
  q.not_tags.forEach((t) => parts.push(`-tag:${quote(t)}`));
  q.types.forEach((t) => parts.push(`${k.typ}:${t}`));
  q.not_types.forEach((t) => parts.push(`-${k.typ}:${t}`));
  q.libraries.forEach((l) => parts.push(`lib:${quote(l)}`));
  q.not_libraries.forEach((l) => parts.push(`-lib:${quote(l)}`));
  q.collections.forEach((c) => parts.push(`col:${quote(c)}`));
  q.not_collections.forEach((c) => parts.push(`-col:${quote(c)}`));
  q.folders.forEach((f) => parts.push(`${k.folder}:${quote(f)}`));
  q.not_folders.forEach((f) => parts.push(`-${k.folder}:${quote(f)}`));
  if (q.favorite !== null) parts.push(`fav:${q.favorite ? k.yes : k.no}`);
  if (q.missing !== null) parts.push(`${q.missing ? '' : '-'}status:${k.missing}`);
  if (q.duplicates !== null) parts.push(`${q.duplicates ? '' : '-'}status:${k.dup}`);
  q.text.forEach((t) => parts.push(quoteText(t)));
  q.not_text.forEach((t) => parts.push(`-${quoteText(t)}`));
  return parts.join(' ');
}

type ListKey =
  | 'categories'
  | 'not_categories'
  | 'types'
  | 'not_types'
  | 'libraries'
  | 'not_libraries'
  | 'collections'
  | 'not_collections'
  | 'folders'
  | 'not_folders'
  | 'not_tags';

/** Cycles a value in an include/exclude pair: off → include → exclude → off. */
export function cycleValue(q: Query, include: ListKey, exclude: ListKey, value: string): Query {
  const next = structuredClone(q);
  const inc = next[include] as string[];
  const exc = next[exclude] as string[];
  if (inc.includes(value)) {
    next[include] = inc.filter((v) => v !== value) as never;
    next[exclude] = [...exc, value] as never;
  } else if (exc.includes(value)) {
    next[exclude] = exc.filter((v) => v !== value) as never;
  } else {
    next[include] = [...inc, value] as never;
  }
  return next;
}

export function tagState(q: Query, tag: string): 'include' | 'exclude' | 'off' {
  if (q.not_tags.includes(tag)) return 'exclude';
  if (q.tags.some((g) => g.includes(tag))) return 'include';
  return 'off';
}

/** Tags: off → AND-include → exclude → off. */
export function cycleTag(q: Query, tag: string): Query {
  const next = structuredClone(q);
  const state = tagState(q, tag);
  if (state === 'include') {
    next.tags = next.tags.map((g) => g.filter((t) => t !== tag)).filter((g) => g.length > 0);
    next.not_tags.push(tag);
  } else if (state === 'exclude') {
    next.not_tags = next.not_tags.filter((t) => t !== tag);
  } else {
    next.tags.push([tag]);
  }
  return next;
}

/** Merges all included tags into one OR group, or splits an OR group back into ANDs. */
export function toggleTagMode(q: Query): Query {
  const next = structuredClone(q);
  const all = next.tags.flat();
  next.tags = next.tags.length > 1 ? [all] : all.map((t) => [t]);
  return next;
}

export type ListPair =
  | ['categories', 'not_categories']
  | ['types', 'not_types']
  | ['libraries', 'not_libraries']
  | ['collections', 'not_collections']
  | ['folders', 'not_folders'];

export type ValueState = 'include' | 'exclude' | 'off';

export function listState(q: Query, [inc, exc]: ListPair, v: string): ValueState {
  return q[inc].includes(v) ? 'include' : q[exc].includes(v) ? 'exclude' : 'off';
}

/** Checkbox: include ↔ off (an excluded value becomes included). */
export function toggleInclude(q: Query, [inc, exc]: ListPair, v: string): Query {
  const next = structuredClone(q);
  next[exc] = next[exc].filter((x) => x !== v);
  next[inc] = next[inc].includes(v) ? next[inc].filter((x) => x !== v) : [...next[inc], v];
  return next;
}

/** Exclude button: exclude ↔ off (an included value becomes excluded). */
export function toggleExclude(q: Query, [inc, exc]: ListPair, v: string): Query {
  const next = structuredClone(q);
  next[inc] = next[inc].filter((x) => x !== v);
  next[exc] = next[exc].includes(v) ? next[exc].filter((x) => x !== v) : [...next[exc], v];
  return next;
}

export function toggleTagInclude(q: Query, tag: string): Query {
  const next = structuredClone(q);
  next.not_tags = next.not_tags.filter((t) => t !== tag);
  if (tagState(q, tag) === 'include') {
    next.tags = next.tags.map((g) => g.filter((t) => t !== tag)).filter((g) => g.length > 0);
  } else if (next.tags.length === 1 && next.tags[0].length > 1) {
    // An OR group is active: new tags join it.
    next.tags = [[...next.tags[0], tag]];
  } else {
    next.tags.push([tag]);
  }
  return next;
}

export function toggleTagExclude(q: Query, tag: string): Query {
  const next = structuredClone(q);
  next.tags = next.tags.map((g) => g.filter((t) => t !== tag)).filter((g) => g.length > 0);
  next.not_tags = next.not_tags.includes(tag)
    ? next.not_tags.filter((t) => t !== tag)
    : [...next.not_tags, tag];
  return next;
}

/** "any" when all included tags form one OR group. */
export function tagMode(q: Query): 'all' | 'any' {
  return q.tags.length === 1 && q.tags[0].length > 1 ? 'any' : 'all';
}

export function setTagMode(q: Query, mode: 'all' | 'any'): Query {
  const next = structuredClone(q);
  const all = next.tags.flat();
  next.tags = mode === 'any' ? (all.length ? [all] : []) : all.map((t) => [t]);
  return next;
}

/** Removes every filter but keeps the search words. */
export function clearFilters(q: Query): Query {
  return { ...emptyQuery(), text: q.text, not_text: q.not_text, sort: q.sort };
}

export function hasFilters(q: Query): boolean {
  return formatQuery(clearFilters(q), 'en') !== formatQuery(q, 'en');
}
