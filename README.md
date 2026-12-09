<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-horizontal-dark.svg">
    <img src="docs/logo-horizontal.svg" alt="Kramuri" height="64">
  </picture>
</h1>

<p align="center"><b>Your maker files, finally findable.</b><br>
A self-hosted library for laser, 3D printing and CAD files, with previews, tags and fast search.</p>

<p align="center">
  <a href="https://github.com/nyrosmith/kramuri/releases"><img src="https://img.shields.io/github/v/release/nyrosmith/kramuri" alt="Release"></a>
  <a href="https://github.com/nyrosmith/kramuri/actions/workflows/ci.yml"><img src="https://github.com/nyrosmith/kramuri/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <img src="https://img.shields.io/badge/self--hosted-Docker%20%7C%20Windows%20%7C%20Raspberry%20Pi-2f6f4f" alt="Self-hosted: Docker, Windows, Raspberry Pi">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/nyrosmith/kramuri" alt="License: MIT"></a>
</p>

![All designs with previews, tags and filters](docs/screenshots/overview.png)

## What is it?

Over the years, maker files pile up: LightBurn projects on the NAS, STL downloads in a dozen folders, G-code next to 3MF next to FreeCAD models. Finding "that fox ornament from last Christmas" means clicking through folders and opening files one by one. **Kramuri** indexes the folders you already have, *without changing them*, shows a preview of every file, and groups the files that belong together (SVG, LightBurn, photo, G-code…) into one **design**.

**Who is it for?** Hobbyists and small workshops with a laser cutter, a 3D printer or a CAD habit who want one place to browse and search all their files. It runs on your own hardware (a home server, a NAS, a Raspberry Pi 4 or a Windows PC) and never sends anything anywhere.

## Highlights

- **Leaves your folders alone:** existing folders are indexed read-only; uploads go to a separate managed store.
- **Previews for maker formats:** SVG, DXF, LightBurn, STL/3MF (with a 3D viewer), G-code, FreeCAD, STEP, CorelDRAW, Illustrator/EPS and images, plus slicer info such as print time and filament.
- **Designs instead of loose files:** related files are grouped automatically, even across messy folder layouts; merge and split by hand when needed.
- **Search that forgives typos:** full text over names, tags and paths, facets and a filter syntax such as `cat:laser tag:wood -tag:test fox`.
- **Open with:** hand a file to LightBurn, FreeCAD, Inkscape, a slicer or any other program you add; OrcaSlicer and Bambu Studio also from another computer via their own link.
- **Organise:** tags, favourites, collections; renames and moves are detected by content, and a duplicates page finds identical files across designs and whole designs that are complete copies (merge, ignore or remove a copy).
- **Lean:** a single binary with an embedded web UI and SQLite, under 30 MB of RAM when idle (measured with 5,000 files). English and German UI, light and dark theme, custom themes, no telemetry (the only outgoing request is a daily update check against GitHub, which can be switched off).

| Search with filters | Design detail with metadata |
|---|---|
| ![Search filtered by tag](docs/screenshots/search.png) | ![Design detail](docs/screenshots/detail.png) |

## Getting started

The quickest way is Docker. The image (amd64 and arm64, so also for the Raspberry Pi) is on the GitHub Container Registry; mount your folders **read-only**:

```sh
docker run -d --name kramuri -p 8080:8080 \
  -v kramuri-data:/data \
  -v /srv/nas/laser:/libraries/laser:ro \
  -e KRAMURI_PASSWORD='a-long-password' \
  ghcr.io/nyrosmith/kramuri:latest
```

Open <http://localhost:8080>, add `/libraries/laser` under **Libraries**, and Kramuri starts indexing. The library is usable as soon as the inventory is done; previews follow in the background.

**Debian, Ubuntu, Linux Mint, Raspberry Pi OS (64 bit):** download `kramuri_<version>_amd64.deb` (PC) or `_arm64.deb` (Raspberry Pi) from the [latest release](https://github.com/nyrosmith/kramuri/releases/latest) and install it with `sudo apt install ./kramuri_<version>_amd64.deb`. Then start "Kramuri" from the application menu; on a server or Pi without desktop run `sudo systemctl enable --now kramuri` instead.

**Windows:** download `kramuri-<version>-windows-x64.zip` from the [latest release](https://github.com/nyrosmith/kramuri/releases/latest), unpack it and double-click `kramuri.exe`. No installation needed; the browser opens automatically.

All configuration options and hardware notes: see [Installation and configuration](docs/installation.md).

## Documentation

- [Installation and configuration](docs/installation.md): Docker, Windows, environment variables, memory usage
- [User guide](docs/user-guide.md): features in detail, search filter syntax
- [Backup and restore](docs/backup.md) · [Theming](docs/theming.md) · [API for external tools](docs/api.md) · [DesignManifest](docs/manifest.md)
- [Development](docs/development.md): build, tests, design decisions · [Releasing](docs/releasing.md)

## Status

Version 1.0. Your data (tags, collections, assignments) survives updates: database migrations are forward-only and non-destructive. Bug reports and feedback are welcome in [Issues](https://github.com/nyrosmith/kramuri/issues).

## Related projects

Kramuri is part of a small set of tools for makers:

- [shapesmith](https://github.com/nyrosmith/shapesmith): cookie cutters, key tags, signs and laser-cut boxes in the browser, with one-click upload to Kramuri
- [snaptrace](https://github.com/nyrosmith/snaptrace): photograph a part and get a to-scale contour
- [Nyro UI](https://github.com/nyrosmith/freecad-nyroui): a modern, switchable interface for FreeCAD

## License

MIT, see [LICENSE](LICENSE).

The binary bundles SQLite (public domain, via `libsqlite3-sys`), libwebp (BSD-3-Clause, via `libwebp-sys`) and the IBM Plex Sans font (SIL Open Font License 1.1, via `@fontsource/ibm-plex-sans`).
