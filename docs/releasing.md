# Releasing

← [Back to README](../README.md)

Running instances read the GitHub releases for their update notice (see [D31](decisions.md)). The release must therefore follow this format.

## Steps

1. Bump the version in `Cargo.toml`, `Cargo.lock` (kramuri entry), `web/package.json` and `web/package-lock.json`; turn `## [Unreleased]` in `CHANGELOG.md` into `## [X.Y.Z] – <date>`.
2. Commit, tag `vX.Y.Z`, push both.
3. `scripts/build-windows.sh` → `dist/kramuri-X.Y.Z-windows-x64.zip`. The asset name must stay exactly like this, otherwise Windows installations cannot update themselves.
4. `scripts/release-notes.sh X.Y.Z > dist/notes.md` writes the CHANGELOG section as the English part and an empty German part. Fill in the German text.
5. `gh release create vX.Y.Z dist/kramuri-X.Y.Z-windows-x64.zip --title "Kramuri X.Y.Z" --notes-file dist/notes.md`

Do not mark a normal release as pre-release or leave it as a draft: both are ignored by the update check. GitHub computes the SHA-256 `digest` of the uploaded asset itself; Kramuri refuses to install a package without it or with a different checksum.

## Release notes format

```markdown
<!-- lang:en -->
### Added
- …

<!-- lang:de -->
### Neu
- …
```

- One section per language, introduced by a `<!-- lang:xx -->` line (`en`, `de`). The markers are invisible on the GitHub page.
- The UI shows its own language, else English, else the whole body.
- Supported Markdown: headings, bullet and numbered lists, code blocks, paragraphs, `` `code` ``, `**bold**`, `[links](https://…)`. Anything else is shown as plain text.
- Several skipped versions are shown together (newest first), so each release only describes its own changes.
