import { TOKENS, TOKEN_NAMES, TOKEN_SCHEMA_VERSION } from './schema';
import type { ThemeBase, ThemeFile, TokenKind, TokenName } from './schema';
import { parseColor } from './color';
import lightTheme from './themes/light.json';
import darkTheme from './themes/dark.json';

export const BUILTIN_THEMES: Record<ThemeBase, ThemeFile> = {
  light: lightTheme as ThemeFile,
  dark: darkTheme as ThemeFile,
};

export type TokenMap = Record<TokenName, string>;

export interface ValidationResult {
  theme: ThemeFile | null;
  /** Human-readable problems; invalid tokens are dropped, not fatal. */
  problems: string[];
}

const LENGTH = /^(0|-?\d*\.?\d+(px|rem|em|%|vh|vw|ch))$/;
const DURATION = /^\d*\.?\d+(ms|s)$/;
const NUMBER = /^-?\d*\.?\d+$/;
// Keeps values free of anything that could break out of a declaration.
const UNSAFE = /[;{}<>\\]|\/\*|url\s*\(|expression\s*\(|@import/i;

function cssSupports(property: string, value: string): boolean | null {
  if (typeof CSS === 'undefined' || typeof CSS.supports !== 'function') return null;
  return CSS.supports(property, value);
}

export function isValidTokenValue(kind: TokenKind, value: unknown): value is string {
  if (typeof value !== 'string' || value.trim() === '' || value.length > 300) return false;
  if (UNSAFE.test(value)) return false;
  const v = value.trim();
  switch (kind) {
    case 'color':
      return cssSupports('color', v) ?? parseColor(v) !== null;
    case 'length':
      return cssSupports('width', v) ?? LENGTH.test(v);
    case 'duration':
      return cssSupports('transition-duration', v) ?? DURATION.test(v);
    case 'number':
      return NUMBER.test(v);
    case 'font':
      return cssSupports('font-family', v) ?? /^[\w\s"',.-]+$/.test(v);
    case 'shadow':
      return cssSupports('box-shadow', v) ?? /^[\w\s.,%()/#-]+$/.test(v);
  }
}

/** Validates an untrusted theme file. Unknown or invalid tokens are dropped and reported. */
export function validateTheme(raw: unknown): ValidationResult {
  const problems: string[] = [];
  if (typeof raw !== 'object' || raw === null) {
    return { theme: null, problems: ['not a JSON object'] };
  }
  const obj = raw as Record<string, unknown>;
  const name = typeof obj.name === 'string' && obj.name.trim() ? obj.name.trim() : null;
  if (!name) problems.push('missing "name"');
  const base = obj.base === 'dark' ? 'dark' : obj.base === 'light' ? 'light' : null;
  if (!base) problems.push('"base" must be "light" or "dark"');
  const schemaVersion = typeof obj.schemaVersion === 'number' ? obj.schemaVersion : null;
  if (schemaVersion === null) problems.push('missing "schemaVersion"');
  else if (schemaVersion > TOKEN_SCHEMA_VERSION)
    problems.push(
      `schemaVersion ${schemaVersion} is newer than supported (${TOKEN_SCHEMA_VERSION})`,
    );
  if (!name || !base || schemaVersion === null) return { theme: null, problems };

  const tokens: Record<string, string> = {};
  const rawTokens = typeof obj.tokens === 'object' && obj.tokens !== null ? obj.tokens : {};
  for (const [key, value] of Object.entries(rawTokens as Record<string, unknown>)) {
    const def = (TOKENS as Record<string, { kind: TokenKind }>)[key];
    if (!def) {
      problems.push(`unknown token "${key}" ignored`);
    } else if (!isValidTokenValue(def.kind, value)) {
      problems.push(`invalid value for "${key}" ignored`);
    } else {
      tokens[key] = value.trim();
    }
  }
  return {
    theme: {
      name,
      author: typeof obj.author === 'string' ? obj.author : undefined,
      schemaVersion,
      base,
      tokens,
    },
    problems,
  };
}

/** Full token map: base theme values overridden by the theme's own tokens. */
export function resolveTokens(theme: ThemeFile): TokenMap {
  const base = BUILTIN_THEMES[theme.base].tokens;
  const out = {} as TokenMap;
  for (const name of TOKEN_NAMES) {
    out[name] = theme.tokens[name] ?? base[name] ?? '';
  }
  return out;
}

export function tokensToCss(tokens: TokenMap, colorScheme: ThemeBase): string {
  const lines = TOKEN_NAMES.map((n) => `  --${n}: ${tokens[n]};`);
  return `:root {\n  color-scheme: ${colorScheme};\n${lines.join('\n')}\n}\n`;
}

function styleElement(id: string): HTMLStyleElement {
  let el = document.getElementById(id) as HTMLStyleElement | null;
  if (!el) {
    el = document.createElement('style');
    el.id = id;
    document.head.appendChild(el);
  }
  return el;
}

/** Applies a theme at runtime (no reload). Custom CSS is appended after the tokens. */
export function applyTheme(theme: ThemeFile, customCss = ''): void {
  styleElement('kramuri-theme').textContent = tokensToCss(resolveTokens(theme), theme.base);
  // Custom CSS goes last so it can override component styles.
  const custom = styleElement('kramuri-custom-css');
  custom.textContent = customCss;
  document.head.appendChild(custom);
}
