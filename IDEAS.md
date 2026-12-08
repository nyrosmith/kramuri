# Ideas and open points

## Ideas (deliberately not built yet)

- Multi-user and OIDC login
- Parameter library, inventory, projects and build logs
- Sidecar files next to the design files; the DesignManifest (`docs/manifest.md`) is meant to become that format and an exchange format
- Structured tags, smart collections (saved searches)
- Semantic or visual search, German stemming
- Previews for PDF and STEP
- Loading plugins at runtime

## Open points

- Real test files with clear redistribution rights for `tests/fixtures/real/` (the current local set is not published).
- LightBurn `.lbrn` (old format) is supported on a best-effort basis and not verified with real files.
- G-code is only checked against synthetic files; PrusaSlicer 3MF is not verified.
- DXF ignores HATCH, DIMENSION and 3D entities.
- The multi-arch Docker image is only built in CI; the Dockerfile has not been built locally.
- Memory usage on a Raspberry Pi 4 has not been measured.
- Some UI (re-assign dialog, folder tag preview) was only typechecked and linted, not clicked through in a browser.
- Screenshots in `docs/screenshots/` show an earlier version of the UI; regenerate with `scripts/screenshots.sh`.
