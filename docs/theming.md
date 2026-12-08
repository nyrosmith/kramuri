# Theming

Die Oberfläche von Kramuri ist vollständig über **Design-Tokens** (CSS Custom Properties) gestaltet. Komponenten-CSS enthält keine festen Farben, Abstände, Radien, Schatten oder Schriftwerte – Stylelint verhindert das. Auch der 3D-Viewer liest seine Farben aus den Tokens.

## Theme-Datei

Ein Theme ist eine JSON-Datei:

```json
{
  "name": "Werkstatt Grün",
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

| Feld            | Bedeutung                                                                                    |
| --------------- | -------------------------------------------------------------------------------------------- |
| `name`          | Anzeigename (Pflicht)                                                                        |
| `author`        | optional                                                                                     |
| `schemaVersion` | Version des Token-Schemas, aktuell `1` (Pflicht)                                             |
| `base`          | `light` oder `dark` (Pflicht). Nicht gesetzte Tokens kommen aus diesem mitgelieferten Theme. |
| `tokens`        | Token-Namen **ohne** führendes `--` → CSS-Wert                                               |

Beim Laden wird jede Datei validiert: unbekannte Tokens und ungültige Werte (falscher Typ, `url()`, `;`, `{`, `}` …) werden ignoriert und gemeldet, der Rest des Themes wird trotzdem verwendet.

Die mitgelieferten Themes (`web/src/theme/themes/light.json`, `dark.json`) nutzen dasselbe Format und definieren alle Tokens.

## Themes verwenden und teilen

- **Auswahl:** Einstellungen → Darstellung. Standard ist „System“ (folgt `prefers-color-scheme`). Der Wechsel wirkt sofort, ohne Neuladen.
- **Datei-Themes:** JSON-Dateien im Ordner `themes/` des Datenverzeichnisses werden beim Öffnen der Einstellungen eingelesen. So lassen sich Themes per Datei verteilen.
- **Import/Export:** In den Einstellungen lässt sich eine Theme-Datei importieren (landet in `themes/`) und jedes Theme als JSON exportieren.
- **Editor:** Die wichtigsten Tokens (Farben, Radius, Schrift) lassen sich mit Live-Vorschau anpassen und als neues Theme speichern.
- **Eigenes CSS:** Für Fortgeschrittene gibt es ein Feld für zusätzliches CSS, das nach dem Theme geladen wird und Komponenten überschreiben kann.

## Versionierung

`schemaVersion` wird nur bei inkompatiblen Änderungen (Token umbenannt/entfernt) erhöht. Neue Tokens sind abwärtskompatibel, weil fehlende Tokens aus dem Basis-Theme kommen.

## Kontrast

Die mitgelieferten Themes erfüllen WCAG AA. Ein Test (`web/src/theme/theme.test.ts`) berechnet das Kontrastverhältnis aller relevanten Token-Paare (`CONTRAST_PAIRS` in `schema.ts`): Text 4,5:1, UI-Elemente/Icons 3:1. Für eigene Themes empfiehlt sich derselbe Maßstab.

## Token-Referenz

**Surfaces**

| Token                    | Hell                  | Dunkel                |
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

| Token                 | Hell      | Dunkel    |
| --------------------- | --------- | --------- |
| `--color-text`        | `#1f2430` | `#e6e9ef` |
| `--color-text-muted`  | `#4e5668` | `#a3abbc` |
| `--color-text-subtle` | `#6b7489` | `#858ea3` |

**Accent**

| Token                      | Hell      | Dunkel    |
| -------------------------- | --------- | --------- |
| `--color-accent`           | `#a8500a` | `#f28c28` |
| `--color-accent-hover`     | `#8f4408` | `#f5a04f` |
| `--color-accent-text`      | `#ffffff` | `#1f2430` |
| `--color-accent-soft`      | `#fce9d6` | `#3a2a1a` |
| `--color-accent-soft-text` | `#7a3a06` | `#f9c08a` |
| `--color-focus`            | `#1f7a74` | `#4fb8b0` |
| `--color-selection`        | `#cdeae7` | `#25464a` |

**States**

| Token                       | Hell      | Dunkel    |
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

| Token                      | Hell      | Dunkel    |
| -------------------------- | --------- | --------- |
| `--color-cat-cad`          | `#2f64ad` | `#74a6ea` |
| `--color-cat-mesh`         | `#7449a8` | `#b08ae6` |
| `--color-cat-vector`       | `#b8331f` | `#f2795a` |
| `--color-cat-machine-code` | `#2f7042` | `#6cc47d` |
| `--color-cat-image`        | `#8c6400` | `#e0b04a` |
| `--color-cat-document`     | `#546070` | `#9aa5b4` |
| `--color-cat-other`        | `#6f716c` | `#a3a69f` |

**3D viewer**

| Token                  | Hell      | Dunkel    |
| ---------------------- | --------- | --------- |
| `--color-viewer-bg`    | `#e3e6ec` | `#141820` |
| `--color-viewer-model` | `#e0802a` | `#f28c28` |
| `--color-viewer-grid`  | `#d0d5de` | `#262c3a` |

**Spacing scale**

| Token       | Hell   | Dunkel |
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

| Token           | Hell    | Dunkel  |
| --------------- | ------- | ------- |
| `--radius-sm`   | `4px`   | `4px`   |
| `--radius-md`   | `6px`   | `6px`   |
| `--radius-lg`   | `10px`  | `10px`  |
| `--radius-full` | `999px` | `999px` |

**Shadows**

| Token         | Hell                              | Dunkel                         |
| ------------- | --------------------------------- | ------------------------------ |
| `--shadow-sm` | `0 1px 2px rgb(31 36 48 / 10%)`   | `0 1px 2px rgb(0 0 0 / 40%)`   |
| `--shadow-md` | `0 4px 14px rgb(31 36 48 / 12%)`  | `0 4px 14px rgb(0 0 0 / 45%)`  |
| `--shadow-lg` | `0 16px 44px rgb(31 36 48 / 22%)` | `0 12px 40px rgb(0 0 0 / 60%)` |

**Typography**

| Token                  | Hell                                                                         | Dunkel                                                                       |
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

| Token                | Hell     | Dunkel   |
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

| Token               | Hell    | Dunkel  |
| ------------------- | ------- | ------- |
| `--duration-fast`   | `120ms` | `120ms` |
| `--duration-normal` | `200ms` | `200ms` |
