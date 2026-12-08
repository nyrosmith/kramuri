# Kramuri – Icon und Logo

Motiv: ein Sortierkasten mit vier Fächern – Sechskantmutter (Maker), Druckschichten (3D-Druck), Vektorpfad (CAD/Vektor) und Laserkopf (Laser).

## Farben

| Verwendung | Wert |
|---|---|
| Hintergrund | `#1F2430` |
| Fächer | `#2E3546` |
| Akzent Orange | `#F28C28` |
| Akzent Türkis | `#4FB8B0` |
| Hell | `#E6E9EF` |
| Grau | `#6B7489` |

## Varianten

- `svg/icon.svg` – Hauptvariante ab 48 px
- `svg/icon-small.svg` – vereinfacht für 24–32 px (auch `favicon.svg`)
- `svg/icon-tiny.svg` – vier Farbfelder für 16 px
- `svg/icon-maskable.svg` – vollflächig mit Safe Zone für PWA/Android
- `svg/logo-horizontal.svg` / `logo-horizontal-dark.svg` – Icon mit Schriftzug für helle bzw. dunkle Hintergründe

Die ICO-Dateien enthalten pro Größe die jeweils passende Variante, nicht nur eine skalierte Version.

## Web-App

Inhalt von `web/` in das öffentliche Verzeichnis des Frontends kopieren (bei Vite: `public/`) und im `<head>` einbinden:

```html
<link rel="icon" href="/favicon.ico" sizes="48x48">
<link rel="icon" href="/favicon.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="/apple-touch-icon.png">
<link rel="manifest" href="/site.webmanifest">
<meta name="theme-color" content="#1F2430">
```

## Executable

**Windows:** `desktop/kramuri.ico` per Build-Skript in die `.exe` einbetten, z. B. mit dem Crate `winresource`:

```toml
# Cargo.toml
[target.'cfg(windows)'.build-dependencies]
winresource = "0.1"
```

```rust
// build.rs
fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("packaging/icons/kramuri.ico");
        res.compile().expect("failed to embed Windows icon");
    }
}
```

**Linux:** ELF-Binaries haben kein eingebettetes Icon. Für Desktop-Integration `desktop/png/kramuri-*.png` nach `~/.local/share/icons/hicolor/<Größe>x<Größe>/apps/kramuri.png` installieren und in der `.desktop`-Datei `Icon=kramuri` setzen.

**macOS:** `desktop/kramuri.icns` für ein App-Bundle.

## Schrift

Der Schriftzug ist in Poppins Bold gesetzt und in Pfade umgewandelt; zur Anzeige ist keine Schrift nötig. Poppins steht unter der SIL Open Font License 1.1.
