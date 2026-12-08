# Backup and restore

## What to back up

Everything lives in the data directory (`KRAMURI_DATA_DIR`, `/data` in the container):

| Path | Contents | Back up? |
|---|---|---|
| `kramuri.db` (+ `-wal`, `-shm`) | Database: designs, tags, collections, favorites, metadata, assignments, settings | **yes** – the most important part |
| `managed/` | Uploaded and imported files | **yes** |
| `themes/` | Custom theme files | yes |
| `kramuri.toml` | Configuration (if used) | yes |
| `previews/` | Preview cache | no – regenerated when needed |
| `tmp/` | Temporary files | no |

Back up external libraries as you did before; Kramuri does not modify them.

## Backup in the UI

Under **Settings → Backup**:

- **Back up now** immediately creates a copy of the database (`kramuri-YYYYMMDD-HHMMSS-manual.db`, time in UTC).
- **Automatic backup**: off (default), every 6 hours, daily or weekly. Of the automatic backups (`…-auto.db`) the last N are kept and older ones are deleted; manual backups are never deleted automatically.
- **Location**: default `<data directory>/backups`, can be changed – a different drive or the NAS makes sense.
- Backups can also be downloaded there.

Only the database is backed up (same as `kramuri backup` below); `managed/` and `themes/` must additionally go into your own backup.

## Backing up the database while running

The database runs in WAL mode. Simply copying the `.db` file while the server is running can produce an inconsistent backup. A consistent backup is made like this:

```sh
# in the container
docker exec kramuri kramuri backup /data/backup-$(date +%F).db
# without a container
KRAMURI_DATA_DIR=/path/to/data kramuri backup /path/backup.db
```

`kramuri backup` uses `VACUUM INTO` and produces a compact, self-consistent copy while the server keeps running. Alternatively, on the host with the SQLite CLI: `sqlite3 kramuri.db ".backup backup.db"`.

Then back up `managed/`, `themes/` and the backup file with your usual tool (restic, borg, rsync …). If the backup file is in the data directory, delete old copies regularly.

Alternative without a command: stop the container, copy the whole data directory, start the container.

## Restoring

1. Stop Kramuri.
2. Empty or recreate the data directory.
3. Put the backup file in place as `kramuri.db` (do not leave old `kramuri.db-wal`/`-shm` files next to it) and copy `managed/` and `themes/` back.
4. Start Kramuri. Missing previews are regenerated in the background; external libraries are scanned on startup.

A backup from an older version can be opened with a newer version – migrations run automatically on startup and only go forward. The reverse (a newer backup in an older version) is not supported.

If external libraries are at different paths after the restore, adjust the path under **Libraries → Edit**. Files are found again by their relative path; moved files are found by their content hash.
