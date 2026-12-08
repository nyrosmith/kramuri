import { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react';
import type { ReactNode } from 'react';
import { de } from './de';
import type { Dict } from './de';
import { en } from './en';
import { api } from '../api/client';

export type Lang = 'de' | 'en';
export type TKey = keyof Dict;

const DICTS: Record<Lang, Dict> = { de, en };
const STORAGE_KEY = 'kramuri.lang';

interface I18n {
  lang: Lang;
  setLang: (l: Lang) => void;
  t: (key: TKey, params?: Record<string, string | number>) => string;
  catName: (id: string) => string;
  fmtBytes: (n: number) => string;
  fmtDate: (unixSeconds: number) => string;
  fmtNumber: (n: number, digits?: number) => string;
}

const I18nContext = createContext<I18n | null>(null);

function initialLang(): Lang {
  try {
    const stored = localStorage.getItem(STORAGE_KEY);
    if (stored === 'de' || stored === 'en') return stored;
  } catch {
    // ignore
  }
  return navigator.language.toLowerCase().startsWith('de') ? 'de' : 'en';
}

export function I18nProvider({ children }: { children: ReactNode }) {
  const [lang, setLangState] = useState<Lang>(initialLang);

  useEffect(() => {
    document.documentElement.lang = lang;
  }, [lang]);

  const remember = (l: Lang) => {
    try {
      localStorage.setItem(STORAGE_KEY, l);
    } catch {
      // ignore
    }
  };

  // The language chosen in the settings is stored on the server (all devices).
  useEffect(() => {
    api
      .get<{ lang?: string }>('/settings')
      .then((st) => {
        if (st.lang === 'de' || st.lang === 'en') {
          setLangState(st.lang);
          remember(st.lang);
        }
      })
      .catch(() => {});
  }, []);

  const setLang = useCallback((l: Lang) => {
    setLangState(l);
    remember(l);
    api.put('/settings', { lang: l }).catch(() => {});
  }, []);

  const value = useMemo<I18n>(() => {
    const dict = DICTS[lang];
    const locale = lang === 'de' ? 'de-DE' : 'en-GB';
    const num = (n: number, digits = 0) =>
      n.toLocaleString(locale, { maximumFractionDigits: digits });
    return {
      lang,
      setLang,
      t: (key, params) => {
        let s = dict[key] ?? key;
        if (params) {
          for (const [k, v] of Object.entries(params)) s = s.replaceAll(`{${k}}`, String(v));
        }
        return s;
      },
      catName: (id) => (dict as Record<string, string>)[`cat.${id}`] ?? id,
      fmtBytes: (n) => {
        const units = ['B', 'KB', 'MB', 'GB', 'TB'];
        let i = 0;
        let v = n;
        while (v >= 1024 && i < units.length - 1) {
          v /= 1024;
          i++;
        }
        return `${num(v, i === 0 ? 0 : 1)} ${units[i]}`;
      },
      fmtDate: (s) =>
        new Date(s * 1000).toLocaleString(locale, { dateStyle: 'medium', timeStyle: 'short' }),
      fmtNumber: num,
    };
  }, [lang, setLang]);

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18n {
  const ctx = useContext(I18nContext);
  if (!ctx) throw new Error('useI18n outside I18nProvider');
  return ctx;
}
