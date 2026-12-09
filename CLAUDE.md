# CLAUDE.md

Guidance for Claude Code when working in this repository.

## Project

Kramuri is a self-hosted file manager for maker files (laser, 3D printing, CAD). One Rust binary (axum, sqlx with bundled SQLite) serves a React web UI that is embedded at build time. Reference hardware is a Raspberry Pi 4 (target: < 100 MB RAM when idle).

- Backend: single crate in the repo root (lib + bin), `src/`. Rust edition 2024, MSRV 1.85.
- Frontend: `web/` (React 19, TypeScript, Vite, react-router, TanStack Query, three.js, CSS Modules). `build.rs` makes sure `web/dist` exists; rust-embed embeds it.
- Design decisions with context and alternatives: `docs/decisions.md` (D1–D36). Read the relevant entry before changing an area; add a new entry for new decisions.
- Other docs: `docs/theming.md`, `docs/manifest.md`, `docs/backup.md`, `docs/format-verification.md`, `docs/releasing.md`. User-facing changes go into `CHANGELOG.md` (English, Keep a Changelog) **and** `CHANGELOG.de.md` (same entries in German); the release notes are generated from both.

## Layout

- `src/library/` scanning, grouping strategies (`auto.rs` = automatic grouping), watcher; `src/indexer/` phases (inventory → checksums → previews); `src/handlers/` one handler per file format (preview + metadata); `src/registry.rs` file types and categories; `src/search/` full-text search, fuzzy matching, filter syntax ↔ query model; `src/api/` HTTP routes; `src/preview/` preview storage.
- Handler jobs run in a child process (`KRAMURI_JOB_SUBPROCESS`) so they can be cancelled and cannot crash the server.
- `examples/`: `gen_fixtures` (synthetic test files), `gen_migration_db`, `inspect` (shows what a handler extracts from a file), `grouping`.
- `tests/fixtures/` holds synthetic fixtures. `tests/fixtures/real/` is gitignored; `tests/real_files.rs` skips missing files.

## Commands

```sh
cd web && npm ci && npm run build && cd ..   # web UI (needed before a release build)
cargo run                                   # server on :8080, data in ./data
cd web && npm run dev                       # frontend with hot reload, proxies to :8080
scripts/run-local.sh [--reset]              # build both, start on 127.0.0.1:8090

cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
cd web && npm run lint && npm run typecheck && npm test

scripts/build-windows.sh                    # dist/kramuri-<version>-windows-x64.zip (needs mingw-w64)
scripts/build-deb.sh amd64|arm64            # dist/kramuri_<version>_<arch>.deb (needs zig, cargo-zigbuild, cargo-deb)
cargo run --example inspect -- <file>       # debug a handler
```

CI (`.github/workflows/ci.yml`, also runs on Forgejo Actions) runs the lints and tests above plus a multi-arch image build without push. Releases come from `.github/workflows/release.yml` on a `vX.Y.Z` tag, including the image on `ghcr.io/nyrosmith/kramuri` (see `docs/releasing.md`).

## Rules

- **User data must survive every update.** Migrations in `migrations/` are forward-only and non-destructive; never edit an existing migration file (sqlx checks checksums, even comment changes break existing databases). `tests/migrations.rs` migrates every database in `tests/migrations/`; never change those databases. If the schema changes, adapt `src/snapshot.rs` so it yields the same data.
- External library folders are read-only: Kramuri never writes there. Only the managed store (`<data dir>/managed`) is written.
- Theming: all colours, spacing, radii, shadows and fonts are CSS custom properties; component CSS has no hard-coded values (enforced by Stylelint). The three.js viewer reads its colours from the tokens. Bundled themes must meet WCAG AA (tested).
- i18n: every UI text in German and English.
- No telemetry. No Docker Compose files.
- Keep it lean: no new heavy dependencies or background services; new libraries must be maintained and MIT/Apache-compatible, and are noted in `docs/decisions.md`.
- Code, identifiers, comments, commit messages, docs in `docs/`, `CHANGELOG.md` and the Windows/Debian package texts in English; `CHANGELOG.de.md` in German.
- Version: `Cargo.toml`, `Cargo.lock` (kramuri entry), `web/package.json`, `web/package-lock.json`, plus entries in both changelogs and a tag `vX.Y.Z`.
