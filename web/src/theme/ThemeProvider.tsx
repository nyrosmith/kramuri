import { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react';
import type { ReactNode } from 'react';
import type { ThemeFile } from './schema';
import { BUILTIN_THEMES, applyTheme, validateTheme } from './loader';
import { api } from '../api/client';

/** 'system' follows prefers-color-scheme; other values are theme ids. */
export type ThemeSelection = 'system' | 'light' | 'dark' | string;

export interface ThemeEntry {
  id: string;
  theme: ThemeFile;
  builtin: boolean;
  /** Validation notes for user themes (ignored tokens etc.). */
  problems?: string[];
}

interface ServerTheme {
  id: string;
  theme?: unknown;
  error?: string;
}

/** Loads theme files from the data directory and validates them like built-ins. */
export async function fetchUserThemes(): Promise<ThemeEntry[]> {
  const list = await api.get<ServerTheme[]>('/themes');
  const out: ThemeEntry[] = [];
  for (const t of list) {
    if (!t.theme) continue;
    const { theme, problems } = validateTheme(t.theme);
    if (theme) out.push({ id: `user:${t.id}`, theme, builtin: false, problems });
  }
  return out;
}

interface ThemeContextValue {
  selection: ThemeSelection;
  setSelection: (s: ThemeSelection) => void;
  themes: ThemeEntry[];
  reloadUserThemes: () => Promise<void>;
  active: ThemeFile;
  customCss: string;
  setCustomCss: (css: string) => void;
  /** Temporarily overrides the active theme (live preview in the editor). */
  setPreview: (theme: ThemeFile | null) => void;
}

const ThemeContext = createContext<ThemeContextValue | null>(null);

const STORAGE_KEY = 'kramuri.theme';
const CSS_STORAGE_KEY = 'kramuri.customCss';

const BUILTIN_ENTRIES: ThemeEntry[] = [
  { id: 'light', theme: BUILTIN_THEMES.light, builtin: true },
  { id: 'dark', theme: BUILTIN_THEMES.dark, builtin: true },
];

function prefersDark(): boolean {
  return window.matchMedia?.('(prefers-color-scheme: dark)').matches ?? false;
}

function readStorage(key: string, fallback: string): string {
  try {
    return localStorage.getItem(key) ?? fallback;
  } catch {
    return fallback;
  }
}

function writeStorage(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Storage unavailable (private mode); the setting just won't persist locally.
  }
}

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [selection, setSelectionState] = useState<ThemeSelection>(() =>
    readStorage(STORAGE_KEY, 'system'),
  );
  const [customCss, setCustomCssState] = useState(() => readStorage(CSS_STORAGE_KEY, ''));
  const [userThemes, setUserThemes] = useState<ThemeEntry[]>([]);
  const [systemDark, setSystemDark] = useState(prefersDark);
  const [preview, setPreview] = useState<ThemeFile | null>(null);

  useEffect(() => {
    const mq = window.matchMedia?.('(prefers-color-scheme: dark)');
    if (!mq) return;
    const onChange = () => setSystemDark(mq.matches);
    mq.addEventListener('change', onChange);
    return () => mq.removeEventListener('change', onChange);
  }, []);

  const themes = useMemo(() => [...BUILTIN_ENTRIES, ...userThemes], [userThemes]);

  const active = useMemo(() => {
    if (preview) return preview;
    if (selection === 'system') return systemDark ? BUILTIN_THEMES.dark : BUILTIN_THEMES.light;
    return (
      themes.find((t) => t.id === selection)?.theme ??
      (systemDark ? BUILTIN_THEMES.dark : BUILTIN_THEMES.light)
    );
  }, [preview, selection, systemDark, themes]);

  useEffect(() => {
    applyTheme(active, customCss);
  }, [active, customCss]);

  const reloadUserThemes = useCallback(async () => {
    try {
      setUserThemes(await fetchUserThemes());
    } catch {
      // Not signed in yet or offline: built-in themes only.
    }
  }, []);

  // Server settings win over the local cache (which only avoids a flash on load).
  useEffect(() => {
    fetchUserThemes()
      .then(setUserThemes)
      .catch(() => {});
    api
      .get<{ theme?: string; custom_css?: string }>('/settings')
      .then((st) => {
        if (typeof st.theme === 'string') {
          setSelectionState(st.theme);
          writeStorage(STORAGE_KEY, st.theme);
        }
        if (typeof st.custom_css === 'string') {
          setCustomCssState(st.custom_css);
          writeStorage(CSS_STORAGE_KEY, st.custom_css);
        }
      })
      .catch(() => {});
  }, []);

  const setSelection = useCallback((s: ThemeSelection) => {
    setSelectionState(s);
    writeStorage(STORAGE_KEY, s);
    api.put('/settings', { theme: s }).catch(() => {});
  }, []);

  const setCustomCss = useCallback((css: string) => {
    setCustomCssState(css);
    writeStorage(CSS_STORAGE_KEY, css);
    api.put('/settings', { custom_css: css }).catch(() => {});
  }, []);

  const value = useMemo(
    () => ({
      selection,
      setSelection,
      themes,
      reloadUserThemes,
      active,
      customCss,
      setCustomCss,
      setPreview,
    }),
    [selection, setSelection, themes, reloadUserThemes, active, customCss, setCustomCss],
  );

  return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>;
}

export function useTheme(): ThemeContextValue {
  const ctx = useContext(ThemeContext);
  if (!ctx) throw new Error('useTheme outside ThemeProvider');
  return ctx;
}

/** Reads a token's current computed value (e.g. for three.js colors). */
export function readToken(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(`--${name}`).trim();
}
