# Theming

The Kramuri UI is styled entirely through **design tokens** (CSS custom properties). Component CSS contains no hard-coded colors, spacing, radii, shadows or font values – Stylelint enforces this. The 3D viewer also reads its colors from the tokens.

## Theme file

A theme is a JSON file:

```json
{
  "name": "Workshop Green",
  "author": "Alex",
  "schemaVersion": 1,
  "base": "dark",
  "tokens": {
    "color-accent": "#4fb37a",
    "color-accent-hover": "#6cc792",
    "color-accent-text": "#08140d",
    "color-viewer-model": "#4fb37a",
    "radius-md": "4px"
  }
}
```

| Field           | Meaning                                                                                      |
| --------------- | -------------------------------------------------------------------------------------------- |
| `name`          | Display name (required)                                                                      |
| `author`        | optional                                                                                     |
| `schemaVersion` | Version of the token schema, currently `1` (required)                                        |
| `base`          | `light` or `dark` (required). Tokens that are not set come from this bundled theme.          |
| `tokens`        | Token names **without** the leading `--` → CSS value                                         |

Every file is validated on load: unknown tokens and invalid values (wrong type, `url()`, `;`, `{`, `}` …) are ignored and reported; the rest of the theme is still used.

The bundled themes (`web/src/theme/themes/light.json`, `dark.json`) use the same format and define all tokens.

## Using and sharing themes

- **Selection:** Settings → Appearance. The default is "System" (follows `prefers-color-scheme`). Switching takes effect immediately, without a reload.
- **File themes:** JSON files in the `themes/` folder of the data directory are read when the settings are opened. This allows themes to be distributed as files.
- **Import/export:** In the settings, a theme file can be imported (it ends up in `themes/`) and any theme can be exported as JSON.
- **Editor:** The most important tokens (colors, radius, font) can be adjusted with a live preview and saved as a new theme.
- **Custom CSS:** For advanced users there is a field for additional CSS that is loaded after the theme and can override components.

## Versioning

`schemaVersion` is only increased for incompatible changes (token renamed/removed). New tokens are backward compatible because missing tokens come from the base theme.

## Contrast

The bundled themes meet WCAG AA. A test (`web/src/theme/theme.test.ts`) computes the contrast ratio of all relevant token pairs (`CONTRAST_PAIRS` in `schema.ts`): text 4.5:1, UI elements/icons 3:1. The same standard is recommended for custom themes.

## Token reference

**Surfaces**

| Token                    | Light                 | Dark                  |
| ------------------------ | --------------------- | --------------------- |
| `--color-bg`             | `#eef0f4`             | `#181c25`             |
| `--color-surface`        | `#fbfbfd`             | `#1f2430`             |
| `--color-surface-raised` | `#ffffff`             | `#2e3546`             |
| `--color-surface-sunken` | `#e3e6ec`             | `#141820`             |
| `--color-surface-hover`  | `#f1f3f7`             | `#282e3c`             |
| `--color-border`         | `#d5d9e1`             | `#343b4d`             |
| `--color-border-strong`  | `#6b7489`             | `#7a8398`             |
| `--color-overlay`        | `rgb(31 36 48 / 45%)` | `rgb(10 12 18 / 62%)` |
| `--color-backdrop`       | `rgb(31 36 48 / 94%)` | `rgb(10 12 18 / 94%)` |

**Text**

| Token                 | Light     | Dark      |
| --------------------- | --------- | --------- |
| `--color-text`        | `#1f2430` | `#e6e9ef` |
| `--color-text-muted`  | `#4e5668` | `#a3abbc` |
| `--color-text-subtle` | `#6b7489` | `#858ea3` |

**Accent**

| Token                      | Light     | Dark      |
| -------------------------- | --------- | --------- |
| `--color-accent`           | `#a8500a` | `#f28c28` |
| `--color-accent-hover`     | `#8f4408` | `#f5a04f` |
| `--color-accent-text`      | `#ffffff` | `#1f2430` |
| `--color-accent-soft`      | `#fce9d6` | `#3a2a1a` |
| `--color-accent-soft-text` | `#7a3a06` | `#f9c08a` |
| `--color-focus`            | `#1f7a74` | `#4fb8b0` |
| `--color-selection`        | `#cdeae7` | `#25464a` |

**States**

| Token                       | Light     | Dark      |
| --------------------------- | --------- | --------- |
| `--color-danger`            | `#b3261e` | `#f0746a` |
| `--color-danger-text`       | `#ffffff` | `#1a0706` |
| `--color-danger-soft`       | `#f9e1de` | `#3b1b18` |
| `--color-danger-soft-text`  | `#8c1d17` | `#f7a79e` |
| `--color-warning-soft`      | `#f7ecc9` | `#3a2e12` |
| `--color-warning-soft-text` | `#624800` | `#f1d38a` |
| `--color-success`           | `#2c7a3f` | `#67c47a` |
| `--color-favorite`          | `#a86b00` | `#f2b441` |

**Categories (icons and chips)**

| Token                      | Light     | Dark      |
| -------------------------- | --------- | --------- |
| `--color-cat-cad`          | `#2f64ad` | `#74a6ea` |
| `--color-cat-mesh`         | `#7449a8` | `#b08ae6` |
| `--color-cat-vector`       | `#b8331f` | `#f2795a` |
| `--color-cat-machine-code` | `#2f7042` | `#6cc47d` |
| `--color-cat-image`        | `#8c6400` | `#e0b04a` |
| `--color-cat-document`     | `#546070` | `#9aa5b4` |
| `--color-cat-other`        | `#6f716c` | `#a3a69f` |

**3D viewer**

| Token                  | Light     | Dark      |
| ---------------------- | --------- | --------- |
| `--color-viewer-bg`    | `#e3e6ec` | `#141820` |
| `--color-viewer-model` | `#e0802a` | `#f28c28` |
| `--color-viewer-grid`  | `#d0d5de` | `#262c3a` |

**Spacing scale**

| Token       | Light  | Dark   |
| ----------- | ------ | ------ |
| `--space-1` | `4px`  | `4px`  |
| `--space-2` | `8px`  | `8px`  |
| `--space-3` | `12px` | `12px` |
| `--space-4` | `16px` | `16px` |
| `--space-5` | `24px` | `24px` |
| `--space-6` | `32px` | `32px` |
| `--space-7` | `48px` | `48px` |
| `--space-8` | `64px` | `64px` |

**Radii**

| Token           | Light   | Dark    |
| --------------- | ------- | ------- |
| `--radius-sm`   | `4px`   | `4px`   |
| `--radius-md`   | `6px`   | `6px`   |
| `--radius-lg`   | `10px`  | `10px`  |
| `--radius-full` | `999px` | `999px` |

**Shadows**

| Token         | Light                             | Dark                           |
| ------------- | --------------------------------- | ------------------------------ |
| `--shadow-sm` | `0 1px 2px rgb(31 36 48 / 10%)`   | `0 1px 2px rgb(0 0 0 / 40%)`   |
| `--shadow-md` | `0 4px 14px rgb(31 36 48 / 12%)`  | `0 4px 14px rgb(0 0 0 / 45%)`  |
| `--shadow-lg` | `0 16px 44px rgb(31 36 48 / 22%)` | `0 12px 40px rgb(0 0 0 / 60%)` |

**Typography**

| Token                  | Light                                                                        | Dark                                                                         |
| ---------------------- | ---------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| `--font-sans`          | `"IBM Plex Sans", system-ui, -apple-system, "Segoe UI", Roboto, sans-serif`  | `"IBM Plex Sans", system-ui, -apple-system, "Segoe UI", Roboto, sans-serif`  |
| `--font-mono`          | `ui-monospace, SFMono-Regular, "JetBrains Mono", Menlo, Consolas, monospace` | `ui-monospace, SFMono-Regular, "JetBrains Mono", Menlo, Consolas, monospace` |
| `--font-size-xs`       | `0.75rem`                                                                    | `0.75rem`                                                                    |
| `--font-size-sm`       | `0.8125rem`                                                                  | `0.8125rem`                                                                  |
| `--font-size-md`       | `0.9375rem`                                                                  | `0.9375rem`                                                                  |
| `--font-size-lg`       | `1.125rem`                                                                   | `1.125rem`                                                                   |
| `--font-size-xl`       | `1.375rem`                                                                   | `1.375rem`                                                                   |
| `--font-size-2xl`      | `1.75rem`                                                                    | `1.75rem`                                                                    |
| `--font-weight-normal` | `400`                                                                        | `400`                                                                        |
| `--font-weight-medium` | `500`                                                                        | `500`                                                                        |
| `--font-weight-bold`   | `600`                                                                        | `600`                                                                        |
| `--line-height-tight`  | `1.25`                                                                       | `1.25`                                                                       |
| `--line-height-normal` | `1.5`                                                                        | `1.5`                                                                        |

**Layout**

| Token                | Light    | Dark     |
| -------------------- | -------- | -------- |
| `--size-sidebar`     | `232px`  | `232px`  |
| `--size-header`      | `56px`   | `56px`   |
| `--size-card-min`    | `196px`  | `196px`  |
| `--size-content-max` | `1480px` | `1480px` |
| `--size-icon`        | `18px`   | `18px`   |
| `--size-control`     | `34px`   | `34px`   |
| `--size-border`      | `1px`    | `1px`    |
| `--z-header`         | `10`     | `10`     |
| `--z-dropdown`       | `20`     | `20`     |
| `--z-overlay`        | `30`     | `30`     |
| `--z-toast`          | `40`     | `40`     |

**Motion**

| Token               | Light   | Dark    |
| ------------------- | ------- | ------- |
| `--duration-fast`   | `120ms` | `120ms` |
| `--duration-normal` | `200ms` | `200ms` |
