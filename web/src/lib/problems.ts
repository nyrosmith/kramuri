import type { TKey } from '../i18n';
import { api } from '../api/client';

type T = (key: TKey, params?: Record<string, string | number>) => string;

export type ProblemKind = 'read' | 'preview';

/** Plain-language explanation of a technical failure reason (the raw one stays visible). */
export function explainProblem(t: T, reason: string): string | null {
  const timeout = /^timeout after (\d+)s/.exec(reason);
  if (timeout) return t('problem.timeout', { s: timeout[1] });
  if (/not supported/i.test(reason)) return t('problem.unsupported');
  if (/permission denied|access is denied|os error (13|5)\b/i.test(reason))
    return t('problem.permission');
  if (/no such file|cannot find|os error 2\b/i.test(reason)) return t('problem.gone');
  if (/too large|exceeds/i.test(reason)) return t('problem.tooLarge');
  return null;
}

/** Marks problems as known (they stop counting), or takes that back. */
export function acknowledgeProblems(
  libraryId: number,
  kind: ProblemKind,
  opts: { fileId?: number; ack?: boolean } = {},
) {
  return api.post(`/libraries/${libraryId}/problems/ack`, {
    kind,
    file_id: opts.fileId ?? null,
    ack: opts.ack ?? true,
  });
}
