// Design token schema. The single source of truth for every visual value in the UI.
// Bump TOKEN_SCHEMA_VERSION only for incompatible changes (renamed/removed tokens);
// adding tokens is backwards compatible because missing tokens fall back to the base theme.

export const TOKEN_SCHEMA_VERSION = 1;

export type TokenKind = 'color' | 'length' | 'font' | 'shadow' | 'number' | 'duration';

export interface TokenDef {
  kind: TokenKind;
  group: TokenGroup;
  /** Shown in the simple theme editor. */
  editable?: boolean;
}

export type TokenGroup =
  | 'surface'
  | 'text'
  | 'accent'
  | 'state'
  | 'category'
  | 'viewer'
  | 'space'
  | 'radius'
  | 'shadow'
  | 'font'
  | 'layout'
  | 'motion';

const color = (group: TokenGroup, editable = false): TokenDef => ({
  kind: 'color',
  group,
  editable,
});

export const TOKENS = {
  // Surfaces
  'color-bg': color('surface', true),
  'color-surface': color('surface', true),
  'color-surface-raised': color('surface'),
  'color-surface-sunken': color('surface'),
  'color-surface-hover': color('surface'),
  'color-border': color('surface', true),
  'color-border-strong': color('surface'),
  'color-overlay': color('surface'),
  /** Backdrop of the full-screen image view: nearly opaque, so photos stand out. */
  'color-backdrop': color('surface'),
  // Text
  'color-text': color('text', true),
  'color-text-muted': color('text', true),
  'color-text-subtle': color('text'),
  // Accent
  'color-accent': color('accent', true),
  'color-accent-hover': color('accent'),
  'color-accent-text': color('accent', true),
  'color-accent-soft': color('accent'),
  'color-accent-soft-text': color('accent'),
  'color-focus': color('accent'),
  'color-selection': color('accent'),
  // States
  'color-danger': color('state'),
  'color-danger-text': color('state'),
  'color-danger-soft': color('state'),
  'color-danger-soft-text': color('state'),
  'color-warning-soft': color('state'),
  'color-warning-soft-text': color('state'),
  'color-success': color('state'),
  'color-favorite': color('state', true),
  // Categories (icons and chips)
  'color-cat-cad': color('category'),
  'color-cat-mesh': color('category'),
  'color-cat-vector': color('category'),
  'color-cat-machine-code': color('category'),
  'color-cat-image': color('category'),
  'color-cat-document': color('category'),
  'color-cat-other': color('category'),
  // 3D viewer
  'color-viewer-bg': color('viewer'),
  'color-viewer-model': color('viewer', true),
  'color-viewer-grid': color('viewer'),
  // Spacing scale
  'space-1': { kind: 'length', group: 'space' },
  'space-2': { kind: 'length', group: 'space' },
  'space-3': { kind: 'length', group: 'space' },
  'space-4': { kind: 'length', group: 'space' },
  'space-5': { kind: 'length', group: 'space' },
  'space-6': { kind: 'length', group: 'space' },
  'space-7': { kind: 'length', group: 'space' },
  'space-8': { kind: 'length', group: 'space' },
  // Radii
  'radius-sm': { kind: 'length', group: 'radius' },
  'radius-md': { kind: 'length', group: 'radius', editable: true },
  'radius-lg': { kind: 'length', group: 'radius' },
  'radius-full': { kind: 'length', group: 'radius' },
  // Shadows
  'shadow-sm': { kind: 'shadow', group: 'shadow' },
  'shadow-md': { kind: 'shadow', group: 'shadow' },
  'shadow-lg': { kind: 'shadow', group: 'shadow' },
  // Typography
  'font-sans': { kind: 'font', group: 'font', editable: true },
  'font-mono': { kind: 'font', group: 'font' },
  'font-size-xs': { kind: 'length', group: 'font' },
  'font-size-sm': { kind: 'length', group: 'font' },
  'font-size-md': { kind: 'length', group: 'font' },
  'font-size-lg': { kind: 'length', group: 'font' },
  'font-size-xl': { kind: 'length', group: 'font' },
  'font-size-2xl': { kind: 'length', group: 'font' },
  'font-weight-normal': { kind: 'number', group: 'font' },
  'font-weight-medium': { kind: 'number', group: 'font' },
  'font-weight-bold': { kind: 'number', group: 'font' },
  'line-height-tight': { kind: 'number', group: 'font' },
  'line-height-normal': { kind: 'number', group: 'font' },
  // Layout
  'size-sidebar': { kind: 'length', group: 'layout' },
  'size-header': { kind: 'length', group: 'layout' },
  'size-card-min': { kind: 'length', group: 'layout' },
  'size-content-max': { kind: 'length', group: 'layout' },
  'size-icon': { kind: 'length', group: 'layout' },
  'size-control': { kind: 'length', group: 'layout' },
  'size-border': { kind: 'length', group: 'layout' },
  'z-header': { kind: 'number', group: 'layout' },
  'z-dropdown': { kind: 'number', group: 'layout' },
  'z-overlay': { kind: 'number', group: 'layout' },
  'z-toast': { kind: 'number', group: 'layout' },
  // Motion
  'duration-fast': { kind: 'duration', group: 'motion' },
  'duration-normal': { kind: 'duration', group: 'motion' },
} satisfies Record<string, TokenDef>;

export type TokenName = keyof typeof TOKENS;
export const TOKEN_NAMES = Object.keys(TOKENS) as TokenName[];

export type ThemeBase = 'light' | 'dark';

/** Theme file format (JSON). */
export interface ThemeFile {
  name: string;
  author?: string;
  schemaVersion: number;
  base: ThemeBase;
  tokens: Partial<Record<string, string>>;
}

/**
 * Token pairs that must satisfy WCAG AA in the built-in themes:
 * [foreground, background, minimum ratio].
 */
export const CONTRAST_PAIRS: [TokenName, TokenName, number][] = [
  ['color-text', 'color-bg', 4.5],
  ['color-text', 'color-surface', 4.5],
  ['color-text', 'color-surface-raised', 4.5],
  ['color-text', 'color-surface-sunken', 4.5],
  ['color-text', 'color-surface-hover', 4.5],
  ['color-text-muted', 'color-bg', 4.5],
  ['color-text-muted', 'color-surface', 4.5],
  ['color-text-muted', 'color-surface-sunken', 4.5],
  ['color-accent', 'color-surface', 4.5],
  ['color-accent', 'color-bg', 4.5],
  ['color-accent-text', 'color-accent', 4.5],
  ['color-accent-text', 'color-accent-hover', 4.5],
  ['color-accent-soft-text', 'color-accent-soft', 4.5],
  ['color-danger', 'color-surface', 4.5],
  ['color-danger-text', 'color-danger', 4.5],
  ['color-danger-soft-text', 'color-danger-soft', 4.5],
  ['color-warning-soft-text', 'color-warning-soft', 4.5],
  // Non-text UI components (WCAG 1.4.11): 3:1
  ['color-border-strong', 'color-surface', 3],
  ['color-focus', 'color-surface', 3],
  ['color-favorite', 'color-surface', 3],
  ['color-success', 'color-surface', 3],
  ['color-text-subtle', 'color-surface', 3],
  ['color-cat-cad', 'color-surface', 3],
  ['color-cat-mesh', 'color-surface', 3],
  ['color-cat-vector', 'color-surface', 3],
  ['color-cat-machine-code', 'color-surface', 3],
  ['color-cat-image', 'color-surface', 3],
  ['color-cat-document', 'color-surface', 3],
  ['color-cat-other', 'color-surface', 3],
  ['color-cat-cad', 'color-surface-sunken', 3],
  ['color-cat-mesh', 'color-surface-sunken', 3],
  ['color-cat-vector', 'color-surface-sunken', 3],
  ['color-cat-machine-code', 'color-surface-sunken', 3],
  ['color-cat-image', 'color-surface-sunken', 3],
  ['color-cat-document', 'color-surface-sunken', 3],
  ['color-cat-other', 'color-surface-sunken', 3],
];
