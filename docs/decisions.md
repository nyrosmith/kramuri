# Decisions

Concise architecture and detail decisions (context · decision · alternatives).

## D1 – One crate in the repo root
- **Context:** The plan calls for a workspace structure; fixtures live under `tests/fixtures/`.
- **Decision:** Cargo workspace with exactly one package `kramuri` in the root (lib + bin). Frontend under `web/`. Integration tests use the lib directly.
- **Alternatives:** multiple crates (core/server/handlers) – premature, more build overhead.

## D2 – sqlx 0.8 with bundled SQLite
- **Context:** FTS5 + trigram tokenizer (including `remove_diacritics`, from SQLite 3.45) must be available independently of the system SQLite.
- **Decision:** sqlx 0.8 (stable, widely used API; 0.9 is new with a changed query API). `libsqlite3-sys` 0.30 explicitly with feature `bundled`. Queries without compile-time macros (`query_as` at runtime), so no `DATABASE_URL` is needed to build.
- **Alternatives:** rusqlite (no async), sqlx 0.9.

## D3 – Frontend toolchain
- **Decision:** Vite 8, TypeScript 5.9 (TS 7 is the native port; ESLint tooling not yet consistently compatible), Vitest, a small custom i18n instead of i18next (two languages, flat dictionaries).

## D4 – Multi-arch image via cross-compilation
- **Context:** Building Rust under QEMU takes very long for arm64.
- **Decision:** `tonistiigi/xx` in the Dockerfile; Rust is compiled on the build platform for the target. Runtime `debian:bookworm-slim` + `fonts-dejavu-core` (font for `<text>` in SVG previews).
- **Alternatives:** musl/Alpine (smaller, but builds of C dependencies without glibc are fiddlier), distroless (no fonts without a detour).

## D5 – Applying themes at runtime
- **Context:** Themes are JSON, switching without a reload, no hard-coded values in component CSS.
- **Decision:** There is no static token CSS file. At startup and on every switch, `applyTheme` generates a `<style id="kramuri-theme">` with all tokens on `:root`. Complete token map = base theme + overrides. Custom CSS goes in a separate `<style>` afterwards.
- **Enforcement:** Stylelint `color-no-hex`, `color-named`, `function-disallowed-list` (rgb/hsl/…) and `stylelint-declaration-strict-value` for colors, spacing, radii, shadows, fonts, z-index, durations.
- **Alternatives:** generate a CSS file per theme (build step; user themes would still need a runtime path).

## D6 – Offline detection including an empty mount point
- **Context:** An unmounted NAS often shows up as an *empty* but existing folder. Without special handling, all files would be marked as missing.
- **Decision:** A library is offline if the root path is not readable **or** is empty although the index knows existing files. Consequence: if the user really deletes *all* files of a library, it stays "offline" instead of marking files as missing – the safe failure case.
- **Alternatives:** marker file in the library root (the app must not write into external libraries), mount detection via `/proc/mounts` (not portable, unreliable in containers).

## D7 – Grouping: details
- A folder override applies to the folder **and** its subfolders (the deepest override wins). Within a folder with the "Folder = design" strategy, only the direct files form a design.
- New file: belongs to the design of a file in the same library with the same `group_key` (automatically assigned ones preferred), otherwise a new design.
- Merging marks **all** files of the resulting design as manual; splitting marks the detached files as manual and copies the tags to the new design (tags usually describe all parts).
- A strategy change (library or folder) regroups only automatically assigned files. Existing designs are reused (the design with the most files of a group stays), newly created designs inherit the metadata (tags, description, source, license, favorite, collections) of their origin, and emptied designs hand their metadata to the recipients. Automatically assigned names are adjusted, names edited by the user (`name_manual`) are not.
- Files that drop out because of changed ignore patterns leave the index on the next scan (no `missing` grace period: they are not gone, only excluded); designs left without files are deleted with their metadata.
- Move detection: only new files whose size matches a missing file are hashed immediately; all others only in the hashing phase. The search for the missing file spans all libraries.

## D8 – Background work
- One scan at a time (mutex), one worker loop with the order: previews of visible designs → hashing (batches of 16) → remaining previews. Keeps I/O and RAM low on the Pi.
- The watcher (`notify`) triggers a normal, stat-only rescan of the affected library after a debounce (default 2 s); additionally a periodic rescan (default 1 h) and a rescan at startup (resumes interrupted initializations).
- The initialization state can be derived entirely from the DB (`init_phase`, `hash IS NULL`, `preview.status = 'pending'`), so it is resumable without a separate job journal.

## D9 – Handler jobs in a child process
- **Context:** Per-job timeouts must really release the queue. A running resvg render cannot be aborted in a thread.
- **Decision:** Every job runs as `kramuri __handle <type> <file> <output> <size>` in a child process (same binary) that is killed on timeout. Side effects: memory spikes while decoding stay out of the server heap, and a handler crash does not take the server down. The child process also produces the WebP. `job_subprocess = false` (in-process) only for tests/debugging.
- **Alternatives:** thread + abort flag (resvg offers none), WASM sandbox (later for plugins).

## D10 – WebP encoding via libwebp
- **Context:** `image` can only write WebP losslessly (photos → several 100 KB per preview).
- **Decision:** Crate `webp` (bundled libwebp, BSD-3-Clause), lossy, quality 82, max. 512 px edge. Cross-compilation in the Dockerfile is handled by `xx` (C compiler for the target).
- **Alternatives:** lossless WebP via `image` (pure Rust, but ~10× larger), JPEG (the plan requires WebP, no transparency).

## D11 – Preview status and reasons
- `unsupported` with reason `no_handler` (no handler), `no_thumbnail` (FreeCAD/G-code without an embedded image), `client` (STL/3MF: the browser renders), `no_preview` (STEP). `failed` with an error message (timeout, size limit, broken file).
- Client-side previews are only accepted for types whose handler is `client_renderable`, and never if the server has already produced a preview. A reprocess keeps an existing client preview as long as the server does not provide its own.
- Categories of a design = categories of its existing files; if it has none, those of all its files (otherwise it would vanish from the category navigation). Sorted by importance cad → vector → mesh → machine_code → image → document → other; the first determines the generic icon.

## D12 – Visual direction
- **Context:** A tool for makers; the previews are the content.
- **Decision:** Neutral, cool "workshop" palette with cutting-mat green as the accent (instead of cream/terracotta, which looks generic). The one distinctive element: previews sit on a fine cutting-mat grid (which also shows the transparency of SVG/PNG). Font IBM Plex Sans (OFL, bundled locally via `@fontsource`, no external requests). Categories as color dots, otherwise restrained chrome.
- **Consequence:** Search/facets/grid are one page (`Browse`); favorites and collections are the same page with a fixed context (`base` parameter of the API), so all views have search, filters and categories.

## D13 – Search engine and query model brought forward
- **Context:** The overview (M5) needs a list API; a stopgap would have had to be replaced in M6.
- **Decision:** Query model, parser (server-side only), engine, facets and tag API were built with M5. The frontend only formats (structure → syntax, `web/src/query/format.ts`, same expected values as the Rust test).
- Semantics: multiple `kat:`/`typ:`/`lib:`/`col:` = OR; `tag:a tag:b` = AND, `tag:a,b` = OR, `-` = NOT. `status:fehlend` = at least one missing file. Duplicate = same hash in a *different* design.
- Facets: category, type, library, collection are disjunctive (counted without their own filter), tags and status within the current hits.
- Ranking: the combined tier of several search terms = the worst tier; within the tier BM25 (name > tags > file names > description > content). "Did you mean" appears with < 3 exact hits.
- The fuzzy dictionary contains words from design names, tags and file names (not from the description/extracted text, as in the plan).

## D14 – Upload and import
- Without a target design: every ZIP becomes its own design (name = ZIP name); all other files of an upload form a new design **together** (name from the form or the stem of the first file). With a target design, all files (including ZIPs, unchanged) are added.
- Uploaded files are assigned `manual` so they never move on rescans. File names from the client are reduced to the last path component and sanitized.
- ZIP import: entries are normalized; absolute paths/`..`/drive letters/symlinks → abort. Limits for the number of entries, the declared **and** actually extracted total size, and the compression ratio per entry (default 200:1). Extraction goes into a staging folder; only on success does it become the design folder (all or nothing). `__MACOSX` and hidden files are skipped.
- A design ZIP additionally contains `kramuri-manifest.json` (basis for a later import).
- Deleting: files of the managed library are removed physically (including empty folders). A design can only be deleted if it has no *existing* files in external libraries. When the last file of a design is deleted, the design is deleted too.

## D15 – Auth and CSRF
- Password: `KRAMURI_PASSWORD` (env, then not changeable in the UI) or set in the settings (argon2 hash in `instance_setting`). At least 8 characters. Changing the password ends all sessions.
- Session: random 256-bit token in the cookie `kramuri_session` (`HttpOnly`, `SameSite=Strict`), stored in the DB only as a blake3 hash; lifetime configurable (default 30 days). No `Secure` flag, since the app does not know the TLS status behind a reverse proxy (the docs recommend HTTPS at the proxy).
- CSRF: double submit – non-HttpOnly cookie `kramuri_csrf` + header `X-CSRF-Token` on all modifying requests, even without a password (protects an open instance on the LAN from foreign pages).
- Public without a session: `GET /api/info`, `GET /api/session`, `POST /api/login` and the static SPA. Failed login attempts are delayed by ~0.8 s.
- User settings (theme selection, custom CSS, language) are stored server-side in `user_setting`; `localStorage` serves only as a cache against flicker on load.

## D16 – Migrations frozen from v0.1.0
- `migrations/0001_initial.sql` is the schema of v0.1.0 and must never be changed again (sqlx additionally checks checksums of already applied migrations). Changes only as a new, forward-only, non-destructive migration.
- `tests/migrations/v0.1.0.db` + `.json` (created with `cargo run --example gen_migration_db -- tests/migrations/v0.1.0`) contains representative user data; `tests/migrations.rs` migrates every DB found there and compares the snapshot (`src/snapshot.rs`). Add one new DB per release, never change existing ones. If the schema changes, `snapshot::take` must be adapted so that it yields the same data.

## D17 – FreeCAD exports belong to the document
- **Context:** FreeCAD exports as `<document>-<body>.stl` (e.g. `StockBuddy-Body.stl` next to `StockBuddy.FCStd`); the stem rule separated the two.
- **Decision:** With the "By file name" strategy, a file `<name>-Body[number].{stl,step,stp,3mf,obj}` gets the group key of `<name>` if `<name>.FCStd` is in the same folder (case-insensitive). Exact stem matches group as before. If the document only appears after the export, the library is regrouped after the scan (automatic assignments only, metadata moves along). Existing libraries are regrouped once via a data migration (`src/data_migrations.rs`).
- **Alternatives:** a general prefix rule `<name>-*` (also merges unrelated files), no rule (manual work).

## D18 – Folder path in search (addendum A)
- A separate FTS5 column `folders` (unicode61 and trigram) instead of folders in the file name field. The FTS tables are recreated by migration 0002 (derived data, no user data) and rebuilt from the main tables on the next start (`instance_setting.search_rebuild`).
- Ranking: new tier `folder` after `exact`/`partial`/`fuzzy` for designs that match **only** via the folder path; within the tier exact before prefix/partial word before fuzzy.
- Negated search terms (`-word`) exclude only via name/tags/file names/content; folders are excluded with `-ordner:`.
- `ordner:` is a prefix match on whole segments (`ordner:Weih` does not find `Weihnachten`), compared after Unicode normalization and lowercasing – in Rust, since SQLite's `lower()` only folds ASCII. Multiple values = OR, across libraries.
- In the managed library, the folder is the path inside the design folder (without `<design-id>/`).
- The "Folder" facet shows the level below a single selected folder, otherwise the top-level folders (max. 50).

## D19 – Folder tags (addendum B)
- Per library `folder_tags` (default off) and `folder_tag_ignores` (normalized names, defaults include neu/new/downloads/export/temp/tmp/alt/old/archiv/archive/backup/misc/sonstiges). Pure numbers (also with `.`, `-`, `_`, e.g. `2024`, `1.2`) are always skipped; so are names containing `,` or `"` (not allowed in tags). Candidates are all folder segments of the path within the library (managed library: without `<design-id>/`).
- `design_tag.source` = `manual` | `auto_folder`; migration 0003 sets existing ones to `manual`. Manually adding an auto tag makes it `manual`; when merging designs, `manual` wins.
- Tombstones (`design_tag_tombstone`, per design + tag name) are created on **every** manual removal of a tag and when renaming/merging a tag that was automatic on a design (the renamed tag becomes `manual`, the folder name does not come back). Tombstones move along when designs are merged.
- `folder_tags::sync` recomputes the auto tags of affected designs from their current files (after a scan including moves, merge/split/regroup, settings change); manual tags are left untouched.
- "Remove all folder tags" deletes all `auto_folder` assignments of the designs of this library **and turns the feature off** – otherwise they would come back on the next scan. Designs with files in other libraries keep those libraries' folder tags.
- Tags deselected in the preview are written to the ignore list on apply.

## D20 – Renaming and moving (addendum C)
- **C1 events:** Only paired rename events (`Modify(Name(Both))`, with inotify when both paths are in the watched tree) are applied directly: all rows with the old path or prefix are rewritten (also across libraries), without hashing. Unpaired halves and targets in ignored paths are left to the rescan. A file overwritten by the rename loses its index entry. The normal (cheap) rescan follows anyway.
- **C1 rescan:** A new file is only hashed immediately if there is a missing file with the same size **and** mtime; it is still confirmed only with exactly one hash match. Files without candidates are hashed by the normal hashing phase. Consequence: if a file is moved by copying with a new mtime, the rescan does not detect it automatically – that is what manual reassignment (C5, suggestion "same content") is for.
- **C2:** Grouping overrides of the folder and its subfolders as well as path ignore patterns below the folder are carried over. By rescan, a folder counts as renamed if none of its former files remain at the old location and all were found again under exactly one new folder with the same structure (only checkable for folders with an override; ignored folders have no indexed files, their patterns move only via events). Otherwise the setting stays and is reported as "orphaned" (override on a non-existent folder), and can be reassigned or deleted.
- **C3:** `design.name_is_auto`; `name_manual` remains for compatibility and is kept in sync. An automatic name follows only if it still matches the name derived from the **old** path (so for designs with several files the name does not move with an arbitrary file). Designs with names from the upload form or ZIP names are not automatic. Existing designs: data migration `name_is_auto` (name never edited and equal to the name derived from one of its files).
- **C4:** Hash matching looks for missing files in all libraries. Offline source → the file at the target is new; once the source is back, C5 suggests it with the reason "same content".
- **C5:** Candidates = existing files indexed since the disappearance (–60 s), plus all with the same hash; with a search term, all paths containing it. Points: hash 100, name similarity (Levenshtein on the stem or ≥ 4 common leading characters) up to 40, same folder 15 / adjacent 8, same type 10, size ratio up to 10, appeared after the disappearance 5; top 20. Confirming: the missing row keeps its ID (the cover reference stays valid) and takes over the location and content data of the chosen file, whose row is dropped; the preview is regenerated; assignment `manual`. If the chosen file's previous design is empty afterwards, its tags (including origin), favorites, collections and tombstones are taken over and it is deleted.

## D21 – Folder picker instead of typing a path
- `GET /api/fs/dirs?path=` lists only subfolders (no files) of a server path, marks existing library roots and the data directory, with shortcuts (`/libraries`, `~`, `/mnt`, `/media`, `/srv`, `/data`, `/` – where present). Symlinks to folders are shown. Hidden folders only on request, max. 2000 entries.
- Behind normal authentication. Without a password, anyone on the network can see the server's folder structure this way – acceptable, since they can see all indexed files anyway; in the container only the container file system is visible.
- "Add library" starts with the folder picker, then the form (name pre-filled from the folder name); the path stays editable, "Browse …" opens the picker again.

## D22 – Custom preview images
- Photos are normal files of the design in the managed library (like any upload), not a separate image management: they appear in the file list, ZIP and manifest, can be deleted, and rank first anyway as category `image`.
- Upload field `as_cover=true` sets the first uploaded image as the manual cover (even if one was already chosen); it is shown once its preview is ready. UI: "Add photo" tile in the preview strip and drag & drop onto the large preview; PNG/JPEG/WebP only.
- Alternatives: separate design images (own table, not in the export), replacing the preview per file – rejected.

## D23 – LightBurn and DXF handlers
- LightBurn: implemented from the real file of M11 (see `docs/format-verification.md`); `.lbrn` best effort with the same parser.
- DXF: the plan said a DXF preview was "deliberately not in the MVP". After a real DXF was provided, it was added: a small custom ASCII DXF parser (no additional library), geometry → SVG → resvg. The stroke color is a mid-tone that is readable on light and dark preview backgrounds. Alternatives: crate `dxf` (extensive, own object model) – needlessly heavy for preview and dimensions.
- Data migration `reprocess_lightburn_dxf` sets existing `.lbrn`/`.lbrn2`/`.dxf` files to "pending" once so they go through the new handlers.

## D24 – Trim previews to the content
- Technical preview images (everything except PNG/JPEG/WebP files, i.e. photos) are trimmed to the content, with a 6 % margin. Background detection: transparent, solid color or vertical gradient (FreeCAD) – modeled as a gradient between the top and bottom row, tolerance 24 per channel; only if ≥ 85 % of the edge matches, otherwise nothing is cut. The background itself stays (on the dark theme, black laser lines would otherwise be invisible).
- SVG: second render pass, zoomed to the visible content (limited to the canvas), so small motifs on a large canvas stay sharp.
- Browser-rendered STL/3MF previews are trimmed the same way on upload.
- Data migration `reprocess_trimmed_previews` regenerates existing technical previews and discards browser previews (they are re-rendered on next display).

## D25 – Filter UX reworked
- **Problem:** Categories appeared twice (sidebar = navigation, filter column = filter), excluding was only possible through repeated clicking, and active filters were only visible as syntax.
- **Decision:** Categories exclusively as a bar above the results (click = only this one, Ctrl/⌘/Shift = several; counts disjunctive, "All" = hits without a category filter). The sidebar contains only places (All designs, Favorites, Collections, Tags, Missing files, Libraries, Settings). Active filters as chips (removable, "Remove all filters" keeps the search terms); included categories have no chip because the bar shows them. Filter column: collapsible groups (tags open, groups with a selection open), checkbox = include, a separate ⊖ button = exclude, selected values first, tag search from 9 tags, an "all/any" switch from two selected tags (new tags join an active OR group).
- Cards show the file formats (up to 3, in category color) instead of category dots; without search terms the default sort is "Name".
- **Alternatives:** categories in the sidebar with multi-select (less space, but navigation and filtering stay mixed).

## D26 – Windows build and port choice
- **Problem:** Testing on a Windows PC without Docker/toolchain; on other machines 8080 may be taken.
- **Decision:** Cross-build `x86_64-pc-windows-gnu` (mingw) as a single exe with the embedded UI; data and configuration file next to the exe, the browser opens automatically on Windows, errors keep the console window open. Port via `--port`/`KRAMURI_PORT`/`bind`; only the implicit default falls back to up to 20 following ports – an explicitly chosen port fails with a clear message so bookmarks/redirects do not silently point nowhere. The default bind is now `127.0.0.1` (without a password it would otherwise be open on the LAN); Docker still sets `0.0.0.0` itself. `dunce` instead of `canonicalize`, so paths do not end up as `\\?\C:\…` in the UI and DB. Handler subprocesses with `CREATE_NO_WINDOW`.
- **Alternatives:** MSVC build (would need Windows or xwin), installer/service (too heavy for a test), random free port (URL not predictable).

## D27 – Custom titles
- **Decision:** `design.name` remains the displayed name (all readers unchanged); a new column `default_name` holds the name derived from the files and follows renames even when a title is set. An empty title or a title equal to the default resets (`name_is_auto` on again). Search indexes both names in the name column (same ranking). Existing data: default = name of automatic designs, or the derived name of the oldest file.
- **Alternatives:** nullable `custom_name` + `COALESCE` everywhere (cleaner, but every query/sort would need to be adapted).

## D28 – Preview and upload folders can be relocated
- **Context:** Typical test installation: Kramuri on a Windows PC, libraries on the NAS. With large collections (up to 500,000 projects), previews (double-digit GB) and uploads make up the bulk of the data directory.
- **Decision:** `preview_dir`/`upload_dir` (env, TOML, CLI) in addition to `data_dir`; default unchanged in the data directory. Without a configuration value they can also be chosen at runtime in the settings (`instance_setting.storage.*`; configuration takes precedence and locks the field, as with the password); the effective folders live in `App::dirs` instead of the immutable `Config`. Chosen folders must exist, be writable and must not overlap with libraries or each other. A preview whose file is missing is rescheduled on retrieval (catches jobs that are still writing to the old folder during the switch). The database always stays in the data directory: SQLite on network shares is not safe because of unreliable locking, and WAL does not work there at all according to the SQLite docs.
- **Switching without data loss:** Previews – at startup the folder is compared with that of the last start (`instance_setting.preview_dir`); only previews missing in the new folder are regenerated (client renders again by the browser). Uploads – the managed library now uses the same offline detection as external ones (D6): an empty folder with indexed files = offline, instead of marking everything as missing and deleting after the grace period; uploads are then blocked (409), otherwise the folder would become "online" and the files not yet copied would be missing. ZIP import moves from the local temp folder, or copies when the file system differs.
- **Alternatives:** the whole data directory on the NAS (DB risk), automatic copying over at startup (unpredictably long over the network at double-digit GB, without feedback).

## D29 – Automatic grouping and per-folder correction
- **Context:** Purchased/downloaded packs are inconsistent: in the same folder one model lies flat, the next in `Fotos/` + `<model name>/`, a third is a collection. Every folder-wide strategy (file name, folder, folder with subfolders) produces wrong designs there.
- **Decision:** Strategy `auto` (`library/auto.rs`). A folder is a project if its subfolders are explainable – role name (Fotos, Plantillas, Formate, Teile, Maße …, checked word by word) or similar to the folder name –, at most two unexplained ones tolerated (only next to own files or explained subfolders), no collection below (> 2 unexplained subfolders), no empty wrapper folder, a leaf folder that does not look like a motif collection/format set, and at most 2000 files. The topmost project folder below the folder on which `auto` applies becomes a design; the folder itself never (library root, or "contains several designs"). Calibrated on real packs (Puzzles, PACK CARS, card invitations). Correction as a folder setting instead of per file: `whole` (folder = one design) or `auto` on the folder (collection), so it survives rescans and new files. Stored via `subfolders` = 2/3 (older versions read both as `tree`).
- **Alternatives:** more strategies to choose from (users already struggle with three options on real data), correction only via merge/split (freezes files, new files end up wrong again).


## D30 – API for external tools
- **Context:** Other tools (first shapesmith, a pure browser app, also via `file://`) should send files to Kramuri. The existing API depends on the session cookie and CSRF and is therefore usable only by Kramuri's own UI.
- **Decision:** A separate router `/api/v1` with `GET /ping` and `POST /import`, authentication only via `Authorization: Bearer <API token>`. Tokens are created and revoked in the settings (shown only once, stored in the DB only as a blake3 hash). A token is **always** required, even on an instance without a password, and is valid only for `/api/v1` – not for the rest of the API. Changing the password does not revoke tokens.
- **CORS:** Only for `/api/v1`, `Access-Control-Allow-Origin: *` without credentials. This is safe because no cookies are evaluated there: a foreign page gets nowhere without a token. `Access-Control-Allow-Private-Network: true` for Chrome (public page → localhost/LAN). The CORS layer sits outside the token check so that error responses are readable too. Limits: a tool page served via https cannot reach a Kramuri instance on the LAN over plain http (mixed content); only `http://localhost` works.
- **Import:** A project from a tool is `(app, external_id)` (`design_source`). Sending again replaces the files of the last import (`import_file`) in the same design – in one transaction so the design is not deleted as empty in between. What the user changed stays: files added by the user, a manually chosen cover (replaced only if it is empty or was an old import file), a custom title (the name follows only while it matches the default name; the default name always follows), a filled-in description, tags (only added; ones removed by the user do not come back because of the tombstones). Imported tags are `manual` because `design_tag.source` is restricted by a CHECK to `manual`/`auto_folder`. Merging takes the link along; a deleted design is recreated on the next send.
- **Alternatives:** bearer token for the whole API as well (larger attack surface, CSRF exceptions everywhere), re-send always as a new design (duplicates on every iteration), matching by file names/hash instead of project ID (breaks on every change).

## D31 – Update check and self-update via GitHub Releases
- **Context:** Users (mostly the Windows package) do not notice new versions; updating meant extracting a ZIP by hand.
- **Decision:** One anonymous `GET` per day to `api.github.com/repos/nyrosmith/kramuri/releases` (`src/update.rs`), on by default, switchable in the settings or locked with `KRAMURI_UPDATE_CHECK`. Nothing about the instance is sent besides the request itself (IP, `User-Agent: kramuri/<version>`), so this is not telemetry; the README says so. Drafts, pre-releases and tags other than `vX.Y.Z` are ignored. The result is cached in `instance_setting` (`update.last`), so the notice survives restarts.
- **Release notes per language:** the release body has `<!-- lang:en -->` / `<!-- lang:de -->` sections (`docs/releasing.md`); the UI picks its language, else English, else the whole body. Rendered by a minimal Markdown renderer into React elements (no HTML from GitHub reaches the DOM).
- **Self-update only for the Windows package:** download `kramuri-<version>-windows-x64.zip`, verify its SHA-256 against the `digest` GitHub publishes for release assets (no digest = no self-update), back up the database, write `kramuri.exe.new`, rename the running exe to `kramuri.exe.old` (Windows allows renaming a running program), rename the new one into place, shut down gracefully and start the new exe with the same arguments in a new console. `.old` stays as a manual fallback until the next start. Only `kramuri.exe`, `README.txt` and `kramuri.toml.example` are taken from the package. Docker (`KRAMURI_CONTAINER=1` in the image) and other installations get the notice with instructions; the image is built locally, so it cannot replace itself.
- **Libraries:** `ureq` 3 (blocking HTTP client, run in `spawn_blocking`; much smaller than reqwest/hyper's client stack) with `rustls` + bundled `webpki-roots` (works in the slim image and on Windows without system certificates). Crypto provider `ring` instead of the default aws-lc-rs, which needs cmake/nasm for the mingw cross-build; ring lacks post-quantum key exchange (deprecated in rustls 0.23.48), irrelevant for fetching public data. `sha2` for the checksum. All MIT/Apache/ISC.
- **Alternatives:** check in the browser (no backend dependency, but the download needs the backend anyway), signed releases with minisign (stronger than a digest from the same source, more release work – possible later), self-update for Linux binaries (no such release assets yet), opt-in check (fewer people would learn about fixes).

## D32 – Debian packages and releases from a tag
- **Context:** Linux users (desktop PCs with Ubuntu/Mint, Raspberry Pi) had only Docker. Releases were built locally and uploaded by hand; German release notes had to be added on GitHub.
- **Binary:** `cargo-zigbuild` against glibc 2.35 for `x86_64` and `aarch64` on one runner: runs on Ubuntu 22.04 / Mint 21 / Debian 12 / Raspberry Pi OS bookworm and newer, whatever the build machine has. Zig is only the C compiler and linker for the existing C parts (SQLite, libwebp, ring). Not musl (D4: C dependencies fiddlier, slower allocator). No armhf (32-bit Pi OS).
- **Package (`cargo-deb`, `packaging/debian/`):** two systemd units, because on Ubuntu/Mint home folders are `750`, so a service user cannot read libraries there. Desktop: a user unit, enabled globally (`systemctl --global enable`), data in `~/.local/share/kramuri`, start menu entry that starts it and opens the browser. Server/Pi: a system unit as user `kramuri` (`/var/lib/kramuri`, `/etc/kramuri/kramuri.toml` as conffile), not enabled automatically – both would compete for port 8080; while it is enabled the user unit does not start (`ConditionPathExists`). Hardening without `ProtectSystem=strict`, because preview/upload/backup folders can be moved anywhere (NAS). Upgrades restart running instances; data is never deleted, not even on purge. Dependencies fixed (`libc6 (>= 2.35)`, `fonts-dejavu-core` for SVG text) because `dpkg-shlibdeps` does not work for the cross-built binary.
- **Updates:** `KRAMURI_PACKAGE=deb` in both units → update notice with the package for the machine's architecture and `sudo apt install ./…deb`. No self-update: the files belong to dpkg and need root.
- **Release:** `release.yml` on a `vX.Y.Z` tag builds the Windows ZIP and both `.deb`, installs them on Debian 12/13 and Ubuntu 22.04/24.04/26.04 (amd64) and Debian 13 (arm64, native runner), then publishes directly. German notes come from `CHANGELOG.de.md`, maintained alongside `CHANGELOG.md`; `scripts/release-notes.sh` fails without both sections, so nothing has to be edited on GitHub.
- **Alternatives:** an own APT repository (updates via `apt upgrade`, but needs a signing key and hosting – possible later), building in an old distribution container instead of zig (slower, QEMU or cross-gcc for arm64), Snap/Flatpak (sandbox conflicts with reading arbitrary library folders), draft releases with notes completed on GitHub (manual step).

## D33 – Problem-first grouping correction
- **Context:** The prominent correction ("Fix grouping") set a folder rule that also applies to subfolders and new files, while split and merge – the right tool for single mistakes in mixed folders – were easy to miss. Strategy descriptions and counts did not show what a rule does to the actual folder, and the design page did not say why its files were grouped.
- **Decision:** One dialog that asks what is wrong: files missing → merge (several designs at once; suggestions from `GET /designs/{id}/neighbours`: designs at most one folder away – same folder, subfolders, parent, siblings – with similar names first; similar names further away only via search, too many false hits), too much → split (`groups` in `POST /designs/{id}/split`; suggestion "by file name" from `GET /designs/{id}/split-preview`, using the format-split item name across subfolders), folder wrong → folder rule with before/after of the folder's designs (`POST /libraries/{id}/folder-grouping/diff`, computed with the same group keys as regrouping; the "after" design is the one holding most of the files, as regrouping prefers). Each choice states its scope. The design page shows its origin, derived from the stored `group_key` of its most common automatic key plus the strategy/override for that folder – no schema change. Manual assignments can be released (`POST /designs/{id}/unpin`, then regroup).
- **Alternatives:** a "likely" badge on one of the choices (guessing adds noise), split by name as a special mode of the split endpoint (generic groups cover all modes), computing the origin from fresh group keys (needs every file of the library per page view).

## D34 – Duplicates page
- **Context:** Duplicates (same blake3 hash in different designs) were only a card badge, a search filter and per-file links. There was no overview, no action and no way to dismiss an intended copy; missing files kept counting.
- **Decision:** `/duplicates` lists one entry per *set of designs* that share content (hashes grouped by their design set), sorted by duplicated bytes, at most 200 entries. Users act on designs, so this beats one row per hash. Actions: merge (existing `/designs/merge`, the user picks the design that stays), ignore, remove a copy. Only present files count everywhere; the shared SQL condition is `active_duplicate_sql!` (`src/duplicates.rs`).
- **Ignore:** `duplicate_ignore(hash, designs)` stores how many designs held the content when it was ignored; it stays ignored while the count is not higher, so a copy in yet another design shows it again. Keyed by hash, not by design ids, so merges and renames do not resurrect it. Ignores of content no longer in the index are dropped when files leave the index or after hashing (not while files wait for their hash: a changed file may still have the old content).
- **Two sections:** a design whose every present file exists in other designs (per view: open or ignored content) is a *complete copy* and gets its own entry ("copies"): the copy first, then every design holding its content; it is left out if another complete copy holds all its content (equal sets: the lower id leads). The shared-files entries leave complete copies out, so a content only appears once. Users read "complete copy" inside a file group as a property of the file; the split makes "this whole design can go" the first decision and keeps the file groups to designs that also have files of their own.
- **Remove a copy:** external libraries are read-only, so the shared files of that design get an exact ignore pattern (glob characters escaped, root-anchored) and leave the index; undo by deleting the pattern in the library settings. `duplicate_exclusion` remembers these patterns; a scan of the online library takes a pattern out again once its file is gone from disk, so a new file at that path is not ignored silently. Managed files are deleted. Refused unless every content stays present in another file. To express a file in the root folder, a leading `/` now anchors a pattern (as in `.gitignore`); before, it was stripped and `/a.svg` matched every `a.svg`.
- **Alternatives:** a per-hash list (many rows for one copied project), hiding designs via a new design flag (a second exclusion mechanism next to ignore patterns), deleting external files (breaks the read-only rule), ignore by design pair (breaks on merges and new designs).

## D35 – Container image on ghcr.io
- **Context:** Docker users had to build the image from the repository (D31: "the image is built locally"), which needs the source, buildx and several minutes, and updates meant `git pull` plus a rebuild.
- **Decision:** `release.yml` builds the multi-arch image (amd64, arm64) with the other release artifacts, starts the amd64 image and checks its version, and pushes it to `ghcr.io/nyrosmith/kramuri` (`X.Y.Z`, `X.Y`, `latest`) in the publish job right before the release is created. The build goes through the Actions cache, so the push does not compile again. GitHub Packages is free for public images; login uses the workflow token (`packages: write`), no extra secret. The update notice in containers now says `docker pull` instead of rebuilding. `ci.yml` keeps building without pushing (also runs on Forgejo).
- **Alternatives:** Docker Hub (extra account and token, pull rate limits), pushing from `ci.yml` on every `main` commit (untested intermediate states as `latest`), a separate image workflow after the release (an update notice could point to an image that does not exist yet).

## D36 – Open with external programs
- **Context:** Users want to hand a file straight to LightBurn, FreeCAD, Inkscape or a slicer. A web page cannot start local programs; only programs that register their own link scheme can be reached from the browser.
- **Decision:** The user adds the programs: a program file chosen in the server file picker (program mode: executables, AppImages, `.app` bundles; only for a browser on the server's machine) plus name and file types, filled in for known programs (presets: LightBurn, FreeCAD, Inkscape, OrcaSlicer, Bambu Studio, PrusaSlicer, recognised from the file name). Kramuri starts `path args file` (`open -a` for an app bundle) when the browser runs on the server's machine (`is_local`). Stored in `instance_setting` `external_programs`; changeable only locally, because a path entered there is a program Kramuri runs. The file type must be in the program's list (some programs run macros handed to them).
- **Detection only suggests** ("Found on this computer"), it never starts anything on its own: Linux desktop entries (incl. flatpak/snap exports), executable `*.AppImage` in the usual folders, `PATH`; Windows `*.exe` up to three levels below Program Files and `%LOCALAPPDATA%\Programs`; macOS `*.app` in `/Applications`. Programs can lie anywhere (especially AppImages), so detecting and using them silently was unreliable; a wrong guess is now visible and correctable.
- **Other computers:** program links that download the file from Kramuri – `orcaslicer://open?file=<url>` (any model format, any host) and `bambustudio://open?file=<url>` (`bambustudioopen://` on macOS; only 3MF, file name from the URL), each can be switched off. The URL is a ticket (`/api/fetch/{ticket}/{name}`, 15 minutes, in memory) because the program has no session cookie.
- **Not used:** PrusaSlicer's link (downloads only from printables.com/thingiverse.com, checked in its source), the LightBurn REST API (only while LightBurn runs, pairing only on localhost, still "Labs"; a later addition for "insert into the open project"), registering URL schemes for AppImages ourselves, purely automatic detection.
