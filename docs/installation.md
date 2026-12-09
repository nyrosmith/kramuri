# Installation and configuration

← [Back to README](../README.md)

## Docker

Every release publishes the image for `linux/amd64` and `linux/arm64` (Raspberry Pi 4/5 with a 64-bit OS) to the GitHub Container Registry: `ghcr.io/nyrosmith/kramuri` with the tags `X.Y.Z`, `X.Y` and `latest`. Pin a version (`:1.1`) if you want to decide yourself when to update.

Run it:

```sh
docker run -d --name kramuri \
  -p 8080:8080 \
  -v kramuri-data:/data \
  -v /srv/nas/laser:/libraries/laser:ro \
  -v /srv/nas/3d:/libraries/3d:ro \
  -e KRAMURI_PASSWORD='a-long-password' \
  ghcr.io/nyrosmith/kramuri:latest
```

Then open <http://localhost:8080> and add the folders `/libraries/laser` and `/libraries/3d` under **Libraries**.

- **Mount external libraries read-only (`:ro`).** Kramuri never writes there; the read-only mount enforces it.
- All data lives in the `/data` volume (see [Backup](backup.md)).
- The image runs as a user with UID 1000; mounted folders must be readable for it.
- For access over the internet, put a reverse proxy with HTTPS in front and set a password.
- Updates: Kramuri shows a notice with the release notes when a new release is out, but cannot replace itself inside a container. Pull the new image (`docker pull ghcr.io/nyrosmith/kramuri:latest`) and recreate the container with the same volumes and options; the data in `/data` is migrated on start.
- Build the image yourself instead: `docker buildx build --platform linux/amd64 -t kramuri --load .` in the repository.

## Debian, Ubuntu, Linux Mint, Raspberry Pi OS

Packages for Debian 12+, Ubuntu 22.04+, Linux Mint 21+ and Raspberry Pi OS (64 bit, bookworm or newer): download `kramuri_<version>_amd64.deb` (PC) or `kramuri_<version>_arm64.deb` (Raspberry Pi 4/5) from the [latest release](https://github.com/nyrosmith/kramuri/releases/latest) and install it:

```sh
sudo apt install ./kramuri_<version>_amd64.deb
```

Kramuri can run in two ways; use one of them:

- **Desktop (default):** a systemd user service that runs as the logged-in user, so libraries in the home folder are readable. It is enabled for all users and starts with every login; start it right away with "Kramuri" from the application menu or `systemctl --user start kramuri`, then open <http://localhost:8080>. Data: `~/.local/share/kramuri` (a `kramuri.toml` in that folder is read as configuration). Not wanted at login: `systemctl --user disable kramuri`.
- **Server / Raspberry Pi:** a system service as the user `kramuri`, running without anyone logged in: `sudo systemctl enable --now kramuri`. Data: `/var/lib/kramuri`, configuration: `/etc/kramuri/kramuri.toml` (for access from the network set `bind = "0.0.0.0:8080"` and a password). The user `kramuri` needs read access to the library folders, e.g. `sudo setfacl -R -m u:kramuri:rX /srv/laser`. While the system service is enabled, the desktop service does not start.

Updates: Kramuri shows a notice with the release notes, the matching package and the install command; installing the new `.deb` restarts running instances. Data is kept, also by `apt remove` and `apt purge`. 32-bit systems (armhf) are not supported.

To build the packages yourself: `scripts/build-deb.sh amd64|arm64` (needs zig, `cargo-zigbuild`, `cargo-deb`) writes `dist/kramuri_<version>_<arch>.deb`; `scripts/smoke-deb.sh <package>` tests one in a fresh container.

## Windows

Download `kramuri-<version>-windows-x64.zip` from the [latest release](https://github.com/nyrosmith/kramuri/releases/latest). It contains the folder `Kramuri` with `kramuri.exe` (web UI embedded, no installation), `kramuri.toml.example` (example configuration) and `README.txt` (short guide). A double click starts Kramuri and opens the browser; data is stored in `data` next to the exe. To update, extract a new ZIP over the existing folder; `data` is not part of the ZIP and stays untouched.

Updates: Kramuri checks GitHub once a day for new releases and shows a notice with the release notes in the sidebar. "Update now" backs up the database, downloads the new package, verifies its SHA-256 checksum, replaces `kramuri.exe` and restarts. The previous program stays as `kramuri.exe.old` until the next start (rename it back if the new version does not start). Updating by hand still works as described above.

To build the ZIP yourself: `scripts/build-windows.sh` cross-builds on Linux (needs `mingw-w64`) and writes `dist/kramuri-<version>-windows-x64.zip`.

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
| `KRAMURI_UPDATE_CHECK` | – (on) | Daily check for new releases on GitHub (`true`/`false`). Unset: switchable under Settings → Updates; set: the setting is locked. |
| `KRAMURI_LOG` | `info` | Log level (`error`, `warn`, `info`, `debug`, or filters such as `kramuri=debug`). Logs go to the console and to `<data dir>/logs` (one file per day, kept 14 days). A diagnostics package with logs and state is available under Settings → Maintenance. |

Command line: `--port`, `--bind`, `--data-dir`, `--preview-dir`, `--upload-dir`, `--config`, `--no-browser` (take precedence over environment variables), `kramuri --help`. Further commands: `kramuri backup <target.db>` (consistent backup while running), `kramuri --version`.

## Memory usage and hardware

Measured with `scripts/measure-memory.sh`: it creates a synthetic library with 1,200 files in nested folders (SVG, LightBurn, STL, 3MF, G-code, FreeCAD, STEP, PNG/JPEG, PDF, TXT), waits until inventory, checksums and previews are done, and reads `VmRSS` from `/proc/<pid>/status` after 20 s idle. Preview jobs run in short-lived child processes and do not count towards idle usage.

Measured with v0.1.0, release build, AMD Ryzen 7 PRO 8840U, Linux, SSD, `KRAMURI_JOB_CONCURRENCY=1`:

| Files | Designs | Initialisation | Idle RSS |
|---|---|---|---|
| 1,200 | 892 | 17 s | 17 MiB |
| 5,000 | 3,785 | 79 s | 26 MiB |

On a Raspberry Pi 4 initialisation takes considerably longer (CPU-bound hashing and rendering); memory usage there has not been measured yet. Previews for STL/3MF without an embedded thumbnail are created only when a browser shows the designs and are not part of the measurement.
