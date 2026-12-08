// Thin fetch wrapper. Mutating requests carry the CSRF token from the (non-HttpOnly)
// kramuri_csrf cookie as header (double-submit).

export class ApiError extends Error {
  status: number;
  code: string;
  constructor(status: number, code: string, message: string) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

/** The server did not answer at all (stopped, frozen, or the connection broke). */
export class NetworkError extends Error {
  constructor(cause: unknown) {
    super(cause instanceof Error ? cause.message : String(cause));
    this.name = 'NetworkError';
  }
}

function csrfToken(): string {
  const m = /(?:^|;\s*)kramuri_csrf=([^;]+)/.exec(document.cookie);
  return m ? decodeURIComponent(m[1]) : '';
}

type Listener = () => void;
const unauthorizedListeners = new Set<Listener>();
export function onUnauthorized(l: Listener): () => void {
  unauthorizedListeners.add(l);
  return () => unauthorizedListeners.delete(l);
}

export async function request<T>(
  method: string,
  path: string,
  body?: unknown,
  init?: { raw?: BodyInit; contentType?: string },
): Promise<T> {
  const headers: Record<string, string> = {};
  if (method !== 'GET' && method !== 'HEAD') headers['X-CSRF-Token'] = csrfToken();
  let payload: BodyInit | undefined;
  if (init?.raw !== undefined) {
    payload = init.raw;
    if (init.contentType) headers['Content-Type'] = init.contentType;
  } else if (body !== undefined) {
    payload = JSON.stringify(body);
    headers['Content-Type'] = 'application/json';
  }
  let resp: Response;
  try {
    resp = await fetch(`/api${path}`, {
      method,
      headers,
      body: payload,
      credentials: 'same-origin',
    });
  } catch (e) {
    if (e instanceof DOMException && e.name === 'AbortError') throw e;
    throw new NetworkError(e);
  }
  if (resp.status === 401) unauthorizedListeners.forEach((l) => l());
  if (!resp.ok) {
    let code = 'error';
    let message = resp.statusText;
    try {
      const j = await resp.json();
      code = j.error ?? code;
      message = j.message ?? message;
    } catch {
      // not JSON
    }
    throw new ApiError(resp.status, code, message);
  }
  if (resp.status === 204) return undefined as T;
  const ct = resp.headers.get('content-type') ?? '';
  return (ct.includes('application/json') ? resp.json() : resp.text()) as Promise<T>;
}

export const api = {
  get: <T>(path: string) => request<T>('GET', path),
  post: <T>(path: string, body?: unknown) => request<T>('POST', path, body ?? {}),
  put: <T>(path: string, body?: unknown) => request<T>('PUT', path, body ?? {}),
  patch: <T>(path: string, body: unknown) => request<T>('PATCH', path, body),
  del: <T>(path: string) => request<T>('DELETE', path),
};

/**
 * Unexpected errors of the UI go to the server log, where a tester's report can be
 * matched with the server side. At most a few per page load, without duplicates.
 */
export function reportClientErrors() {
  const seen = new Set<string>();
  const send = (message: string, stack?: string) => {
    if (seen.size >= 10 || seen.has(message)) return;
    seen.add(message);
    request('POST', '/client-error', { message, stack, url: location.pathname }).catch(() => {});
  };
  window.addEventListener('error', (e) => {
    send(e.message || String(e.error), e.error instanceof Error ? e.error.stack : undefined);
  });
  window.addEventListener('unhandledrejection', (e) => {
    const r = e.reason;
    // Unreachable server: nothing to report to.
    if (r instanceof NetworkError) return;
    send(r instanceof Error ? r.message : String(r), r instanceof Error ? r.stack : undefined);
  });
}
