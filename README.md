<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-horizontal-dark.svg">
    <img src="docs/logo-horizontal.svg" alt="Kramuri" height="64">
  </picture>
</h1>

Kramuri is a self-hosted file manager for maker files: laser (LightBurn, SVG, DXF), 3D printing (STL, 3MF, G-code) and CAD (FreeCAD, STEP). It indexes existing folders without changing them, groups files that belong together into **designs**, generates previews, and makes everything findable through tags, collections, favourites and a typo-tolerant search.

- A single binary with embedded web UI and SQLite; no separate search service
- Small enough for a Raspberry Pi 4 (see memory usage below)
- German and English UI, light and dark theme, custom themes
- No telemetry

Data (tags, collections, assignments) survives updates: migrations are forward-only and non-destructive.

![Overview](docs/screenshots/overview.png)

| Search with filters | Design detail |
|---|---|
| ![Search](docs/screenshots/search.png) | ![Detail](docs/screenshots/detail.png) |

The screenshots show synthetic test files (`scripts/screenshots.sh`) and an earlier version of the UI.

## Features

- **Libraries:** existing folders (read-only) plus a managed store for uploads. Initialisation in phases (inventory → checksums → previews), usable right after the inventory and resumable after a restart. File system watcher plus periodic rescan; reachability check for offline folders (for example an unmounted NAS).
- **Designs:** automatic grouping detects project folders regardless of their layout, splits collections of separate motifs and groups loose files by name; packs split by format (`SVG - 140`, `DXF - 140`) become one design per motif. Alternatives per library or folder: same name stem, folder = design, folder with subfolders = design. Merge and split designs, also across libraries; manual assignments survive rescans.
- **Change detection:** moves and renames via content hash, missing files with a retention period (default 30 days), offline detection, duplicate hints.
- **Previews and metadata:** SVG (rendered without external resources), images, thumbnails from 3MF, G-code, FreeCAD, CorelDRAW, DWG and Illustrator/EPS, Sure Cuts A Lot cut paths, binary and ASCII DXF, STEP headers, slicer info (print time, filament, layer height). STL/3MF are rendered in the browser; 3D viewer for STL/3MF.
- **Search:** full text over names, tags, file names and folder paths with prefix and substring matching (`fuchs` finds `Weihnachtsfuchs_v2.svg`), typo tolerance, "did you mean", facets and a filter syntax: `kat:laser tag:holz -tag:test fav:ja fuchs`.
- **Organisation:** tags (also for multiple designs at once, rename, merge, optional tags from folder names), favourites, collections with custom order, rename and move files.
- **Upload and export:** single and multiple upload, ZIP import as a design, download of single files and whole designs as ZIP, export of the [DesignManifest](docs/manifest.md).
- **Open locally:** "Open" and "Show in folder" for each file when the browser runs on the same machine as Kramuri.
- **Backup:** manual and scheduled backups of the database, download of backups ([details](docs/backup.md)).
- **Theming:** all colours, spacing and fonts as design tokens, theme files, editor with live preview, custom CSS ([docs](docs/theming.md)).
- **API for external tools:** token-based import endpoint (see below).

### Filter syntax

| Key | Meaning | Example |
|---|---|---|
| `kat:` / `cat:` | Category (id or name: `cad`, `3d`, `vektor`, `laser`, `gcode`, `bild`, `dokument`) | `kat:laser` |
| `tag:` | Tag; several `tag:` = AND, comma = OR | `tag:holz tag:acryl,glas` |
| `typ:` / `type:` | File type or extension | `typ:lbrn2`, `typ:stp` |
| `lib:` | Library | `lib:"NAS Laser"` |
| `col:` | Collection | `col:"Weihnachten 2024"` |
| `ordner:` / `folder:` | Folder path within the library (prefix, whole folders) | `ordner:Weihnachten/Sterne` |
| `fav:` | Favourite | `fav:ja`, `fav:nein` |
| `status:` | `fehlend` / `missing`, `duplikat` / `duplicate` | `status:missing` |
| `-` | excludes | `-tag:test`, `-kat:bild` |

## Quick start with Docker

Build the image from the repository (CI builds it for `linux/amd64` and `linux/arm64` but does not push it):

```sh
docker buildx build --platform linux/amd64 -t kramuri:1.0.0 --load .
```

Run it:

```sh
docker run -d --name kramuri \
  -p 8080:8080 \
  -v kramuri-data:/data \
  -v /srv/nas/laser:/libraries/laser:ro \
  -v /srv/nas/3d:/libraries/3d:ro \
  -e KRAMURI_PASSWORD='a-long-password' \
  kramuri:1.0.0
```

Then open <http://localhost:8080> and add the folders `/libraries/laser` and `/libraries/3d` under **Libraries**.

- **Mount external libraries read-only (`:ro`).** Kramuri never writes there; the read-only mount enforces it.
- All data lives in the `/data` volume (see [Backup](docs/backup.md)).
- The image runs as a user with UID 1000; mounted folders must be readable for it.
- For access over the internet, put a reverse proxy with HTTPS in front and set a password.

## Configuration

Configuration via environment variables, optionally also via a TOML file (`KRAMURI_CONFIG=/path/kramuri.toml`, or `kramuri.toml` in the data directory or next to the binary). Environment variables take precedence. TOML keys are the variable names without prefix in lower case (`rescan_interval_secs = 600`).

| Variable | Default | Meaning |
|---|---|---|
| `KRAMURI_DATA_DIR` | `./data` (Windows: `data` next to `kramuri.exe`, image: `/data`) | Data directory: database, previews, uploads, themes |
| `KRAMURI_PREVIEW_DIR` | `<data dir>/previews` | Store previews elsewhere (for example on a NAS); without this variable it can also be changed at runtime under Settings → Storage. After a change, previews missing in the new folder are regenerated. |
| `KRAMURI_UPLOAD_DIR` | `<data dir>/managed` | Store uploads elsewhere; without this variable it can also be changed under Settings → Storage. Copy the old folder's contents over; while the new folder is empty, uploads count as offline (nothing is lost, new uploads are blocked). |
| `KRAMURI_BIND` | `127.0.0.1:8080` (image: `0.0.0.0:8080`) | Address and port. Without an explicit value Kramuri moves to the next free port if 8080 is taken. |
| `KRAMURI_PORT` | – | Set only the port (address stays); counts as explicit, so no fallback |
| `KRAMURI_OPEN_BROWSER` | `true` on Windows, otherwise `false` | Open the browser after start |
| `KRAMURI_PASSWORD` | – | Password; when set it cannot be changed in the UI. Without a password the instance is open (a password can also be set in the settings). |
| `KRAMURI_FEEDBACK_URL` | – | Link to an issue tracker in the UI; empty → hidden |
| `KRAMURI_RESCAN_INTERVAL_SECS` | `3600` | Periodic rescan of all libraries (0 = off) |
| `KRAMURI_WATCH_DEBOUNCE_MS` | `2000` | Delay after file system events before rescanning |
| `KRAMURI_MISSING_RETENTION_DAYS` | `30` | Period after which missing files are removed from the index |
| `KRAMURI_JOB_CONCURRENCY` | `1` | Parallel preview/metadata jobs |
| `KRAMURI_JOB_TIMEOUT_SECS` | `30` | Timeout per job |
| `KRAMURI_JOB_MAX_FILE_SIZE` | `268435456` (256 MiB) | Larger files get no preview |
| `KRAMURI_JOB_SUBPROCESS` | `true` | Run jobs in a separate process (cancellable); disable only for debugging |
| `KRAMURI_PREVIEW_SIZE` | `512` | Edge length of preview images in pixels |
| `KRAMURI_CLIENT_RENDER_MAX_FILE_SIZE` | `52428800` (50 MiB) | STL/3MF up to this size are rendered by the browser automatically |
| `KRAMURI_CLIENT_PREVIEW_MAX_BYTES` | `4194304` | Max. size of a preview uploaded by the browser |
| `KRAMURI_CLIENT_PREVIEW_MAX_DIMENSION` | `1024` | Max. edge length of a browser preview |
| `KRAMURI_UPLOAD_MAX_SIZE` | `1073741824` (1 GiB) | Max. size of an upload |
| `KRAMURI_ZIP_MAX_TOTAL_SIZE` | `2147483648` (2 GiB) | ZIP import: max. total uncompressed size |
| `KRAMURI_ZIP_MAX_ENTRIES` | `10000` | ZIP import: max. number of entries |
| `KRAMURI_ZIP_MAX_RATIO` | `200` | ZIP import: max. compression ratio per entry |
| `KRAMURI_SESSION_DAYS` | `30` | Validity of a login |
| `KRAMURI_LOG` | `info` | Log level (`error`, `warn`, `info`, `debug`, or filters such as `kramuri=debug`). Logs go to the console and to `<data dir>/logs` (one file per day, kept 14 days). A diagnostics package with logs and state is available under Settings → Maintenance. |

Command line: `--port`, `--bind`, `--data-dir`, `--preview-dir`, `--upload-dir`, `--config`, `--no-browser` (take precedence over environment variables), `kramuri --help`. Further commands: `kramuri backup <target.db>` (consistent backup while running), `kramuri --version`.

## Windows

`scripts/build-windows.sh` cross-builds on Linux (needs `mingw-w64`) and writes `dist/kramuri-<version>-windows-x64.zip` containing the folder `Kramuri`: `kramuri.exe` (web UI embedded, no installation), `kramuri.toml.beispiel`, `LIESMICH.txt`. A double click starts Kramuri and opens the browser; data is stored in `data` next to the exe. Update by extracting a new ZIP over the existing folder.

## Memory usage

Measured with `scripts/measure-memory.sh`: it creates a synthetic library with 1,200 files in nested folders (SVG, LightBurn, STL, 3MF, G-code, FreeCAD, STEP, PNG/JPEG, PDF, TXT), waits until inventory, checksums and previews are done, and reads `VmRSS` from `/proc/<pid>/status` after 20 s idle. Preview jobs run in short-lived child processes and do not count towards idle usage.

Measured with v0.1.0, release build, AMD Ryzen 7 PRO 8840U, Linux, SSD, `KRAMURI_JOB_CONCURRENCY=1`:

| Files | Designs | Initialisation | Idle RSS |
|---|---|---|---|
| 1,200 | 892 | 17 s | 17 MiB |
| 5,000 | 3,785 | 79 s | 26 MiB |

On a Raspberry Pi 4 initialisation takes considerably longer (CPU-bound hashing and rendering); memory usage there has not been measured yet. Previews for STL/3MF without an embedded thumbnail are created only when a browser shows the designs and are not part of the measurement.

## API for external tools

Other programs can send files to Kramuri. Create a token in the settings under "External tools" (shown only once), then:

```sh
# check the connection
curl -H "Authorization: Bearer $TOKEN" http://localhost:8080/api/v1/ping

# import files
curl -H "Authorization: Bearer $TOKEN" \
  -F app=mytool -F external_id=project-42 -F name="Star" \
  -F tags=cutter -F files=@star.3mf -F cover=@preview.png \
  http://localhost:8080/api/v1/import
# → {"design_id": 17, "created": true, "url": "/designs/17"}
```

- `app` (`[a-z0-9_-]`, max. 32) and `external_id` (max. 128 characters) identify the project in the tool. Sending again replaces the previously imported files in the same design; own changes in Kramuri (title, cover, tags, additional files) are kept.
- `files` (repeatable, required), optionally `name`, `description` (only if still empty), `tags` (repeatable) and `cover` (PNG/JPEG/WebP).
- A token is valid only for `/api/v1` and is required even without a password. CORS is open for `/api/v1` so browser apps (also via `file://`) can send.
- Errors: `401` wrong or revoked token, `409` upload folder not reachable, `413` too large (`KRAMURI_UPLOAD_MAX_SIZE`).

[shapesmith](https://github.com/nyrosmith/shapesmith) uses this API ("An Kramuri senden").

## Development

Requirements: Rust (stable, edition 2024, 1.85+), Node.js 24.

```sh
cd web && npm ci && npm run build && cd ..   # build the web UI (embedded into the binary)
cargo run                                   # server on :8080, data in ./data
# frontend with hot reload (proxies to :8080):
cd web && npm run dev
```

`scripts/run-local.sh [--reset]` builds both and starts on 127.0.0.1:8090.

Tests and lints: `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, `cd web && npm run lint && npm run typecheck && npm test`.

Further documentation (German): [Theming](docs/theming.md), [DesignManifest](docs/manifest.md), [Backup](docs/backup.md), [Format verification](docs/format-verification.md), [Decisions](docs/decisions.md).

## License

MIT, see [LICENSE](LICENSE).

The binary bundles SQLite (public domain, via `libsqlite3-sys`), libwebp (BSD-3-Clause, via `libwebp-sys`) and the IBM Plex Sans font (SIL Open Font License 1.1, via `@fontsource/ibm-plex-sans`).
