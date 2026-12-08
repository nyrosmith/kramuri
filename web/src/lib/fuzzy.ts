// Client-side fuzzy matching for tag autocompletion (the tag list is small).

function fold(s: string): string {
  return s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
}

function levenshtein(a: string, b: string): number {
  const prev = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    let diag = prev[0];
    prev[0] = i;
    for (let j = 1; j <= b.length; j++) {
      const tmp = prev[j];
      prev[j] = Math.min(prev[j] + 1, prev[j - 1] + 1, diag + (a[i - 1] === b[j - 1] ? 0 : 1));
      diag = tmp;
    }
  }
  return prev[b.length];
}

/** Score (lower is better) or null if no match. */
export function fuzzyScore(input: string, candidate: string): number | null {
  const q = fold(input.trim());
  const c = fold(candidate);
  if (!q) return 0;
  if (c === q) return 0;
  if (c.startsWith(q)) return 1;
  if (c.split(/[\s:_-]/).some((w) => w.startsWith(q))) return 2;
  if (c.includes(q)) return 3;
  // Typo tolerance against the candidate's prefix of the same length.
  const allowed = q.length < 4 ? 0 : q.length < 8 ? 1 : 2;
  if (allowed > 0 && levenshtein(q, c.slice(0, q.length)) <= allowed) return 4;
  if (allowed > 0 && levenshtein(q, c) <= allowed) return 4;
  return null;
}

export function fuzzyFilter<T>(input: string, items: T[], key: (t: T) => string, limit = 8): T[] {
  return items
    .map((it) => ({ it, score: fuzzyScore(input, key(it)) }))
    .filter((x): x is { it: T; score: number } => x.score !== null)
    .sort((a, b) => a.score - b.score || key(a.it).localeCompare(key(b.it)))
    .slice(0, limit)
    .map((x) => x.it);
}
