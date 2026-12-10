# Changelog

All notable changes. Format based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [1.2.0] – 2026-12-10

### Added
- "Open with" in the file list. Settings → External programs: add a program by choosing its file (.exe, Mac app, program or AppImage); for LightBurn, FreeCAD, Inkscape, OrcaSlicer, Bambu Studio and PrusaSlicer name and file types are filled in, and Kramuri suggests the ones it finds. In a browser on the computer Kramuri runs on, Kramuri starts the program with the file. From another computer, OrcaSlicer and Bambu Studio (3MF only) open the file through their own link.

### Changed
- The duplicates page has two sections: "Fully duplicated designs" (every file also exists elsewhere, so the whole design can go without losing content) and "Identical files in different designs" (designs that share some files but also have their own). A file now appears in only one of them.
- Duplicates: copies in your own folders are "hidden in Kramuri" instead of "removed" (the files stay on disk; the dialog has "Show in folder"); copies in the Kramuri storage are "deleted".
- The search field no longer shows filter syntax as its placeholder; the filters are explained behind the question mark next to it, and an empty result says what is searched.
- Empty favorites and tags pages say how to fill them.
- The "Not right?" link on the design page is visible again, and disabled buttons are grey instead of faded orange.
- Design page: each file has one main button ("Open in OrcaSlicer", "Open" or "Download"), the other actions moved into a "⋯" menu, and the path is shown relative to its library. Description, tags and collections share one compact panel with "Add …" links, the gallery is lower, and "Export manifest" is in the "⋯" menu at the top, so the file list starts higher up.

## [1.1.0] – 2026-12-09

### Added
- Update notice: Kramuri checks GitHub once a day for new releases (Settings → Updates, can be switched off there or with `KRAMURI_UPDATE_CHECK=false`; no data about the installation is sent). A new version appears in the sidebar with its release notes in the UI language.
- Windows: "Update now" backs up the database, downloads the new package, verifies its checksum, replaces `kramuri.exe` and restarts.
- Linux packages for Debian 12+, Ubuntu 22.04+, Linux Mint 21+ and Raspberry Pi OS (64 bit): `kramuri_<version>_amd64.deb` and `_arm64.deb` in the releases. On the desktop Kramuri runs as your own user and starts with every login (application menu entry "Kramuri"); on servers and the Raspberry Pi `sudo systemctl enable --now kramuri` runs it as a system service. The update notice shows the matching package and the install command.
- Container image on the GitHub Container Registry for amd64 and arm64: `docker run … ghcr.io/nyrosmith/kramuri:latest`, no need to build it yourself. In a container the update notice shows the matching `docker pull` command.
- Duplicates page (sidebar "Duplicates"): designs that share identical files, grouped by the designs involved and sorted by duplicated space. Per group: merge the designs, ignore the group (it shows again when the content turns up in yet another design; ignored groups have their own view), or remove one copy – in external libraries Kramuri takes it out of the index and adds an exception to the library (the files stay on disk), in the Kramuri storage it is deleted. Such an exception is dropped again once the file is deleted on disk. The design page links to its duplicates.

### Changed
- Fixing the grouping of a design starts from the problem: "Fix grouping" asks what is wrong – files are missing (merge one or several designs, suggesting designs up to one folder away, similar names first), too much in here (split by file name, each file on its own, or picked files), or the whole folder is wrong (folder rule). The folder rule shows the designs of the folder now and afterwards instead of only counts.
- The design page explains why its files form a design (for example "Project folder “Fox”, Automatic, library default"), so it is clear whether a single fix or a folder rule is the right correction.
- The grouping options in the library settings show what each one does to an example folder and when it fits.
- Files assigned by hand can be handed back to automatic grouping ("Back to automatic").
- Design cards say how many files are duplicated ("2 files duplicated", "Complete copy") instead of just "Duplicate"; the filter is called "With duplicate files" and links to the duplicates page.
- Missing files no longer count as duplicates; ignored duplicates are not flagged on the cards and in the `status:duplicate` filter.
- An ignore pattern starting with `/` now applies only from the library root (as in `.gitignore`): `/old.svg` matches only the file in the root folder, no longer every `old.svg`.

## [1.0.0] – 2026-12-08

### Added
- Released under the MIT license.
- API for external tools: create and revoke API tokens in the settings under "External tools". With a token, other programs can send files with name, tags, description and cover image via `POST /api/v1/import`; sending the same project again updates the design, and your own changes (title, cover, tags, additional files) are kept. First user: shapesmith ("An Kramuri senden").

## [0.4.0] – 2026-10-05

### Added
- Grouping "Automatic" (default for new libraries): detects project folders regardless of their layout – flat (`Bicycle/`) or with subfolders such as `Fotos/`, `Autocad_Plantillas/`, `Instructions/` or a subfolder of the same name – as one design each. Collections (`Disney/` with several figures, folders full of separate motifs) are split, loose files are grouped by file name, empty wrapper folders (`Pack/Pack/`) are skipped. Existing libraries keep their setting.
- "Fix grouping" in a design: pick a folder by path and decide whether it is one design ("Whole folder = one design", now also in the folder list of a library) or contains several; with preview, and it also applies to new files from then on.
- Automatic grouping detects packs split by format (`Graphics/{GRAPHICS AI, GRAPHICS CDR, GRAPHICS DXF …}`, `DXF - 140`, `SVG - 140`): motifs with the same name or number across all format folders become one design each instead of one huge design. Material thicknesses in the file name (`3mm`, `3,175mm`) don't count as a difference. Part and layer folders inside a project stay part of the project.
- macOS leftovers (`.DS_Store`, also copied as `(1).DS_Store`) are ignored in all libraries. Files excluded by a new ignore pattern disappear from the index on the next scan instead of showing up as "missing".
- Windows package: the folder in the ZIP is always called "Kramuri" (only the ZIP name carries the version). To update, extract the new ZIP over the existing folder; `data`, your own `kramuri.toml` and shortcuts are kept. Upgrading from 0.3.0 and older: move `data` from the old versioned folder into "Kramuri" once.
- Library overview: Kramuri's own store (previously "Uploads") appears as a slim row below the libraries – "Kramuri store – uploaded files and photos" with count, size and a link to its location; a state is shown only when something is wrong.
- "Merge …" in a design: search for another design (designs from the parent folder are suggested) and pull it into this one.

## [0.3.0] – 2026-09-29

### Added
- Library overview: cards side by side in a grid; one status per library ("Up to date", "Scanning …", "Waiting", "Offline") instead of separate "Online" and state; "scanned … ago" updates while the page is open. The card only has "Scan" and "Edit"; "Regenerate previews" and "Remove library" are in the edit dialog.
- Live reachability: every 2 minutes Kramuri checks, without scanning, whether the library folder is reachable (for example an unmounted NAS); when it comes back, it is scanned.
- "Open" and "Show in folder" for every file when the browser runs on the same machine as Kramuri (the system's program, or Explorer/Finder/file manager with the file selected). Only for known file types, never for unknown ones (possibly executables).
- Backup under Settings → Backup: "Back up now", automatic backups (off by default; every 6 hours, daily, weekly) with configurable count and location, download of backups.
- Previews for DWG (embedded AutoCAD preview, dark AutoCAD background removed and doubled pixel-exactly), Illustrator/EPS (XMP preview) and binary DXF files.
- Missing files can be "removed from Kramuri" right away (one by one or all) instead of waiting for the retention period; nothing is deleted on disk. The confirmation lists designs that disappear completely.
- Acknowledge problems: mark unimportant problems (for example a missing preview for a rare format variant) as known, per file or in bulk; they no longer count, stay visible and come back if the file fails differently. Problems are also shown in the design (note in the header, explanation at the file).
- Files of a design in a fixed order: construction files first (laser/vector, CAD, 3D, machine code), then images, then documents and everything else; naturally sorted within each group (`2.jpg` before `10.jpg`). Also applies to the gallery and the preview strip.
- CorelDRAW (`.cdr`) with an embedded preview, Illustrator (`.ai`) and DWG are recognised as construction files (previously "zip", "PDF" or unknown); existing files are converted on update.
- Library overview redesigned: key figures (designs, files, grouping, problems, missing files) as tiles, a coloured border for the state (running, problems, offline), a status line with the current activity ("Scanning … 1,240 files found", "Waiting for scan of …", pending previews) and the last scan as relative time with its result ("5 min ago: 12 new, 1 missing"). Problems are clickable: a list of the affected files with explanation, classification and "Reprocess".
- Logging for troubleshooting: log files in `<data dir>/logs` (daily, 14 days), crashes with stack trace, scan start/end with duration, waits for running scans, server errors and slow requests; web UI errors end up in the server log. Diagnostics package (ZIP with logs and state) under Settings → Maintenance.
- Sure Cuts A Lot (`.scut`): rendered preview of the cut paths, dimensions and mat size. Silhouette Studio (`.studio`), Graphtec (`.GSD`) and EPS are recognised as file types of their own (without preview). Already indexed files are converted on update.
- Grouping preview when adding a library and per folder: for each option the number of designs, the largest designs and warnings (huge design, motif collection as one design, scattered files), with a recommendation that is preselected for new libraries. Nothing is written.
- The folder filter in the filter column is hidden by default; it can be enabled under Settings → Appearance (it stays visible while a folder filter is active).
- New icon and logo (sorting box): favicon, web app manifest, Apple touch icon, program icon of `kramuri.exe`, logo in the sidebar, login and README. Source files under `packaging/icons/`.
- Default themes matched to the icon colours: navy greys instead of green-grey, orange as accent (darkened in the light theme for sufficient contrast), turquoise for focus.
- Gallery on the detail page: browse images with arrow buttons, the ←/→ keys or swiping (wraps around), file name and position ("3 / 12") in the image, the active thumbnail scrolls along.
- Full-screen view: click the image or the full-screen button; photos in original resolution (the preview appears immediately, the original fades in), browse with arrows/←/→/swiping, Esc closes. New theme token `color-backdrop`.
- Number of collections in the sidebar and overview; number of designs per collection also on the collection page and in the "Add to collection" dialog.
- Previews and uploads can live outside the data directory, for example on a NAS – switchable at runtime under Settings → Storage or fixed via `KRAMURI_PREVIEW_DIR`, `KRAMURI_UPLOAD_DIR`, `--preview-dir`, `--upload-dir`; the database stays local. After a change, missing previews are regenerated; an upload folder that is still empty counts as offline instead of marking uploads as missing.
- Grouping "Folder with subfolders as design": the topmost folder with files of its own forms one design together with its subfolders (for example `Anleitung/`); empty intermediate folders don't count. Selectable per library or folder.
- PDFs can be opened in the browser's PDF viewer from the detail page via "View" (new tab), without downloading.
- The detail page shows the full location of every file (click to select, with a copy button).
- SVG previews: hairlines (for example cut contours from CorelDRAW) are made visible. Existing SVG previews are regenerated on update.

### Fixed
- Libraries page: if the server doesn't respond, the cards are marked as stale ("No connection", as of …) instead of still showing "Up to date".
- "Back" on the detail page leads to the start page for designs opened directly (link, bookmark) instead of doing nothing.
- Preview contrast: transparent previews (for example PNG with dark lines, SVG, DXF) get a background matching their content – dark lines on white, light content on dark blue – instead of disappearing on a dark background in the dark theme. Thin lines of large images survive downscaling. Existing previews are regenerated on update. Numbers in the category bar are easier to read.
- Removing a library waited for a running scan (for example of a NAS folder) and ended in the browser with "NetworkError". It now runs in the background ("Removing …"), cancels a scan of that library and resumes after a restart. Longer changes (grouping, relinking, upload folder) run to completion even if the browser loses the connection.
- Windows: a click into the console window (selection mode) could pause the server; selection mode is disabled.
- Understandable message when the server doesn't respond.
- Category bar: badges wrap instead of scrolling horizontally; the scrollbar appeared right below the badges on hover.
- Windows: libraries on network shares were stored and displayed as `\\?\UNC\nas\share`, which Explorer and file dialogs don't accept; now `\\nas\share` (existing libraries are converted on update).

### Migrations
- 0006 (`grouping_subfolders`/`subfolders`), 0007 (`last_scan_report`), 0008 (`problem_ack`) – additive only. One-time data migration: regenerate SVG previews, convert UNC paths of libraries.

## [0.2.0] – 2026-09-29

### Added
- FreeCAD exports (`Document-Body.stl`, `.step`, `.3mf`, `.obj`) are assigned to the design of their `Document.FCStd`; existing libraries are regrouped once on update.
- Folder paths are searchable (including partial words and typos); matches only in the folder path rank below matches in names, tags and file names. New filter `ordner:`/`folder:` and a folder facet with drill-down.
- Folder names as tags (opt-in per library) with an ignore list and a preview before applying; automatically assigned tags are marked, tags removed by the user don't come back, and all of them can be removed at once.
- Rename/move: rename events of the watcher are applied without rehashing, also for whole folders; the rescan only hashes candidates with the same size and modification time. Folder settings move along (orphaned settings can be reassigned). Automatic design names follow renames until the name is edited. Files can be found again across library boundaries.
- Relink: missing files can be assigned to an existing file on the detail page and in the new "Missing files" view – with suggestions ranked by plausibility; designs are merged including their metadata.
- Folders for new libraries are picked in a folder browser instead of typing the path.
- `scripts/run-local.sh` starts a local test instance (port 8090).
- Photos (for example of the finished piece) can be uploaded on the detail page via "Add photo" or by dragging them onto the preview; they become the cover image.
- Clearer filters: categories as a bar above the results (instead of twice in the sidebar and the filter column), active filters as removable chips, collapsible filter groups with a checkbox to include and a separate button to exclude, tag search and a visible "all/any" switch. Cards show the file formats instead of coloured dots. The sidebar only lists places, including "Missing files".
- LightBurn projects (`.lbrn2`, `.lbrn` best effort): embedded preview, layers with power/speed, notes (searchable). Verified with a real file.
- Windows: `scripts/build-windows.sh` builds a ZIP with `kramuri.exe` (a double click starts it and opens the browser, data next to the exe), an example configuration and a guide. Folder browser with drives and Windows paths.
- Port selectable via `--port`/`KRAMURI_PORT`; if the default port 8080 is taken, the next free one is used. New options `--bind`, `--data-dir`, `--config`, `--no-browser`, `--help`.
- Custom titles for designs: the name derived from the files stays searchable, is shown below the title and keeps following renames; clearing the title or "Restore" shows it again.
- DXF drawings get a rendered preview, dimensions, unit, layers and texts (searchable).
- Previews from CAD, slicer and laser files as well as SVGs are cropped to their content: the part fills the preview and is centred (photos stay unchanged). Existing previews are regenerated on update.
- 3MF (verified with Bambu Studio files): the preview shows the part render instead of a possibly small designer photo; description, license and designer are displayed cleanly and are searchable.

### Changed
- The default address without configuration is `127.0.0.1:8080` (local only); the Docker image stays at `0.0.0.0:8080`.

### Migrations
- 0002 (new search index, built on start), 0003 (tag origin, tombstones, folder tag settings), 0004 (`name_is_auto`), 0005 (`default_name`) – additive only, no user data is lost. One-time data migrations: regroup FreeCAD exports, derive `name_is_auto` and `default_name`, reprocess existing LightBurn/DXF files.

## [0.1.0] – 2026-09-27

First feedback release.

### Added
- Libraries: existing folders (read-only) and a managed upload store; initialisation in phases, resumable, with progress display; watcher plus periodic rescan; offline detection.
- Designs: grouping by file name stem or folder (per library and subfolder), merge/split also across libraries, manual assignments are kept.
- Move detection via blake3 hash, missing files with a retention period, duplicate hints.
- Previews and metadata for SVG, PNG/JPEG/WebP, STL, 3MF, STEP, G-code (preliminary), FreeCAD (preliminary); STL/3MF previews rendered in the browser; 3D viewer.
- Search: FTS5 with diacritics removal, prefix and partial-word search, typo tolerance, "Did you mean …?", facets, filter syntax, sorting.
- Tags, favourites, collections with custom order.
- Upload, ZIP import (with zip-slip/zip-bomb protection), download of single files and whole designs, export of DesignManifest v1.
- Optional password, CSRF protection, German/English, light/dark, custom themes with editor, custom CSS.
- `kramuri backup` for consistent database backups.
- Multi-arch Dockerfile (linux/amd64, linux/arm64).

### Verification
- FreeCAD and STL handlers verified with real files. G-code and 3MF handlers are preliminary (synthetic test files only).

### Known limitations
- LightBurn files without preview and metadata (handler follows after checking real files).
- Docker image only built in CI, not yet tested on a Raspberry Pi.
- No preview for DXF, PDF, STEP.
