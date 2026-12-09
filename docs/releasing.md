# Releasing

← [Back to README](../README.md)

Releases are built and published by `.github/workflows/release.yml` from a version tag. Running instances read the GitHub releases for their update notice (see [D31](decisions.md) and [D32](decisions.md)), so the release must not be edited by hand.

## Steps

1. Bump the version in `Cargo.toml`, `Cargo.lock` (kramuri entry), `web/package.json` and `web/package-lock.json`.
2. In `CHANGELOG.md` **and** `CHANGELOG.de.md` turn `## [Unreleased]` into `## [X.Y.Z] – <date>`.
3. Merge this via pull request into `main` (direct pushes are blocked).
4. Tag the merge commit on `main` and push the tag:
   ```sh
   git switch main && git pull
   git tag vX.Y.Z && git push origin vX.Y.Z
   ```

The workflow then:

1. checks that the tag matches the versions and that both changelogs have a section for it (`scripts/release-notes.sh`), runs clippy and the tests;
2. builds `kramuri-X.Y.Z-windows-x64.zip`, `kramuri_X.Y.Z_amd64.deb`, `kramuri_X.Y.Z_arm64.deb` and the container image for `linux/amd64` and `linux/arm64`;
3. installs the packages on Debian 12/13 and Ubuntu 22.04/24.04/26.04 (amd64) and Debian 13 (arm64) and checks that Kramuri starts (`scripts/smoke-deb.sh`); starts the amd64 image and checks its version;
4. pushes the image to `ghcr.io/nyrosmith/kramuri` (`X.Y.Z`, `X.Y`, `latest`), then publishes the release with the files and the notes in both languages.

If any step fails, nothing is published: fix it, delete the tag (`git push --delete origin vX.Y.Z`, `git tag -d vX.Y.Z`) and tag again.

The image is pushed right before the release is created; if creating the release fails after that, tagging again overwrites the image tags.

After the very first push, check on the package page (GitHub profile → Packages → kramuri → Package settings) that the visibility is **public** and the repository is linked; the workflow adds the `org.opencontainers.image.source` label for that.

The asset names must stay exactly like this, otherwise the update check does not find the packages. GitHub computes the SHA-256 `digest` of every asset itself; Windows installations refuse to install a package without it or with a different checksum.

## Release notes

`scripts/release-notes.sh X.Y.Z` puts the version's section of `CHANGELOG.md` and of `CHANGELOG.de.md` into one body:

```markdown
<!-- lang:en -->
### Added
- …

<!-- lang:de -->
### Neu
- …
```

- The UI shows its own language, else English, else the whole body. The markers are invisible on the GitHub page.
- Supported Markdown: headings, bullet and numbered lists, code blocks, paragraphs, `` `code` ``, `**bold**`, `[links](https://…)`.
- Several skipped versions are shown together (newest first), so each release only describes its own changes.
