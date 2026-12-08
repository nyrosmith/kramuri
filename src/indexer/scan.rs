//! Library scan: inventory (path, size, mtime, type), change detection, move detection via
//! content hash, missing files and their expiry. Safe to re-run at any time; an
//! interrupted inventory continues where it stopped because rows are upserted by path.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};
use serde::Serialize;
use sqlx::SqliteConnection;
use walkdir::WalkDir;

use crate::db::now;
use crate::design;
use crate::library::grouping::{self, FolderStrategies};
use crate::library::{self, IgnoreMatcher, Library};
use crate::registry::{MAGIC_LEN, registry};
use crate::state::App;

#[derive(Debug, Default, Clone, Serialize)]
pub struct ScanReport {
    pub offline: bool,
    pub new: usize,
    pub changed: usize,
    pub moved: usize,
    pub missing: usize,
    pub restored: usize,
    pub expired: usize,
    /// Scan stopped early (test hook), inventory not complete.
    pub interrupted: bool,
}

#[derive(Debug, Default, Clone)]
pub struct ScanOptions {
    /// Stop after inserting this many new files (simulates an interruption in tests).
    pub stop_after: Option<usize>,
}

#[derive(Debug)]
struct DiskEntry {
    rel: String,
    size: i64,
    mtime: i64,
    file_type: String,
    category: String,
}

struct DbRow {
    id: i64,
    design_id: i64,
    size: i64,
    mtime: i64,
    status: String,
}

const BATCH: usize = 250;

/// A scan stopped by [`crate::indexer::Indexer::cancel_scan`] (library being removed).
#[derive(Debug, thiserror::Error)]
#[error("scan cancelled")]
pub struct Cancelled;

pub async fn scan_library(app: &App, lib_id: i64, opts: &ScanOptions) -> Result<ScanReport> {
    let lib = library::get(&app.db, lib_id).await?;
    let _guard = app
        .indexer
        .lock_scans(format!("scan of library {}", lib.name))
        .await;
    if library::removal_pending(&app.db, lib_id).await? {
        app.indexer.dequeue(lib_id);
        return Ok(ScanReport::default());
    }
    // Re-read: the library may have changed while waiting for the lock.
    let lib = library::get(&app.db, lib_id).await?;
    let running = app.indexer.scan_started(lib_id);
    let start = std::time::Instant::now();
    tracing::info!("scan of {} ({}) started", lib.name, lib.root_path);
    let result = scan_locked(app, &lib, opts, &running).await;
    app.indexer.scan_finished();
    app.indexer.finish_progress(lib_id);
    let secs = start.elapsed().as_secs_f64();
    match &result {
        Err(e) if e.is::<Cancelled>() => {
            tracing::info!("scan of {} cancelled after {secs:.1}s", lib.name);
            return result;
        }
        Err(e) => tracing::error!("scan of {} failed after {secs:.1}s: {e:#}", lib.name),
        Ok(r) => {
            tracing::info!("scan of {} finished in {secs:.1}s", lib.name);
            if !r.offline {
                let mut report = serde_json::to_value(r).unwrap_or_default();
                report["seconds"] = serde_json::json!((secs * 10.0).round() / 10.0);
                sqlx::query("UPDATE library SET last_scan_report = ? WHERE id = ?")
                    .bind(report.to_string())
                    .bind(lib_id)
                    .execute(&app.db)
                    .await?;
            }
        }
    }
    let err = result.as_ref().err().map(|e| format!("{e:#}"));
    sqlx::query("UPDATE library SET last_error = ? WHERE id = ?")
        .bind(err)
        .bind(lib_id)
        .execute(&app.db)
        .await?;
    app.indexer.wake();
    result
}

async fn scan_locked(
    app: &App,
    lib: &Library,
    opts: &ScanOptions,
    running: &crate::indexer::RunningScan,
) -> Result<ScanReport> {
    let cancelled = || running.cancel.load(std::sync::atomic::Ordering::Relaxed);
    let mut report = ScanReport::default();
    if !library::check_online(&app.db, lib).await {
        library::set_status(&app.db, lib.id, "offline").await?;
        tracing::warn!("library {} ({}) is offline", lib.name, lib.root_path);
        report.offline = true;
        return Ok(report);
    }
    library::set_status(&app.db, lib.id, "online").await?;
    let reloaded;
    let lib = if crate::duplicates::prune_exclusions(app, lib).await? {
        reloaded = library::get(&app.db, lib.id).await?;
        &reloaded
    } else {
        lib
    };
    if lib.init_phase == "registered" {
        library::set_phase(&app.db, lib.id, "inventory").await?;
    }

    let ignores = IgnoreMatcher::new(&lib.ignores())?;
    let root = lib.root();
    let (flag, found) = (running.cancel.clone(), running.found.clone());
    let entries =
        tokio::task::spawn_blocking(move || walk(&root, &ignores, &flag, &found)).await??;
    app.indexer.set_progress(lib.id, 0, entries.len());

    let existing: Vec<(i64, i64, String, i64, i64, String)> = sqlx::query_as(
        "SELECT id, design_id, rel_path, size, mtime, status FROM file WHERE library_id = ?",
    )
    .bind(lib.id)
    .fetch_all(&app.db)
    .await?;
    let mut existing: HashMap<String, DbRow> = existing
        .into_iter()
        .map(|(id, design_id, rel, size, mtime, status)| {
            (
                rel,
                DbRow {
                    id,
                    design_id,
                    size,
                    mtime,
                    status,
                },
            )
        })
        .collect();

    let ts = now();
    let mut touched: HashSet<i64> = HashSet::new();
    let on_disk: HashSet<&str> = entries.iter().map(|e| e.rel.as_str()).collect();
    // (old library, old path, new path) of files recognized as moved into this library.
    let mut moves: Vec<(i64, String, String)> = Vec::new();

    // 0. Files excluded by now (new ignore pattern, system junk) leave the index directly
    //    instead of turning up as missing.
    let ignores = IgnoreMatcher::new(&lib.ignores())?;
    let excluded: Vec<(i64, i64)> = existing
        .iter()
        .filter(|(rel, _)| ignores.is_ignored_path(rel))
        .map(|(_, row)| (row.id, row.design_id))
        .collect();
    if !excluded.is_empty() {
        existing.retain(|rel, _| !ignores.is_ignored_path(rel));
        let ids: Vec<i64> = excluded.iter().map(|e| e.0).collect();
        let mut designs: Vec<i64> = excluded.iter().map(|e| e.1).collect();
        designs.sort_unstable();
        designs.dedup();
        remove_files(app, &ids).await?;
        let mut tx = app.db.begin().await?;
        design::delete_if_empty(&mut tx, &designs).await?;
        design::fix_covers(&mut tx, &designs).await?;
        tx.commit().await?;
        // Re-indexing drops deleted designs from the search, too.
        touched.extend(designs);
        tracing::info!(
            "{}: {} excluded files removed from the index",
            lib.name,
            ids.len()
        );
    }

    let before_paths: Vec<String> = existing.keys().cloned().collect();

    // 1. Files that vanished become missing (before new files, so moves can be detected).
    {
        let mut tx = app.db.begin().await?;
        for (rel, row) in &existing {
            if row.status == "present" && !on_disk.contains(rel.as_str()) {
                sqlx::query("UPDATE file SET status = 'missing', missing_since = ? WHERE id = ?")
                    .bind(ts)
                    .bind(row.id)
                    .execute(&mut *tx)
                    .await?;
                report.missing += 1;
                touched.insert(row.design_id);
            }
        }
        tx.commit().await?;
    }

    // 2. Known files: restored and changed ones. 3. New files.
    let mut strategies = library::folder_strategies(&app.db, lib).await?;
    entries.iter().for_each(|e| strategies.note_file(&e.rel));
    let mut missing_pool: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM file WHERE status = 'missing' AND hash IS NOT NULL",
    )
    .fetch_one(&app.db)
    .await?;
    let mut done = 0usize;
    let mut inserted = 0usize;
    let mut new_cad_doc = false;
    for chunk in entries.chunks(BATCH) {
        if cancelled() {
            return Err(Cancelled.into());
        }
        let mut tx = app.db.begin().await?;
        for e in chunk {
            match existing.remove(&e.rel) {
                Some(row) => {
                    let changed = row.size != e.size || row.mtime != e.mtime;
                    if row.status == "missing" {
                        report.restored += 1;
                        missing_pool -= 1;
                    }
                    if changed {
                        report.changed += 1;
                    }
                    if changed || row.status == "missing" {
                        mark_present(&mut tx, row.id, e, changed).await?;
                        touched.insert(row.design_id);
                    }
                }
                None => {
                    if opts.stop_after.is_some_and(|n| inserted >= n) {
                        tx.commit().await?;
                        report.interrupted = true;
                        finish(app, &touched).await?;
                        return Ok(report);
                    }
                    let outcome = if missing_pool > 0 {
                        try_move(app, &mut tx, lib, &strategies, e).await?
                    } else {
                        Move::No(None)
                    };
                    match outcome {
                        Move::Yes(did, old_lib, old_rel) => {
                            moves.push((old_lib, old_rel, e.rel.clone()));
                            report.moved += 1;
                            missing_pool -= 1;
                            touched.insert(did);
                        }
                        Move::No(hash) => {
                            let did = insert_new(&mut tx, lib, &strategies, e, hash).await?;
                            report.new += 1;
                            new_cad_doc |= e.file_type == "fcstd";
                            touched.insert(did);
                        }
                    }
                    inserted += 1;
                }
            }
            done += 1;
        }
        tx.commit().await?;
        app.indexer.set_progress(lib.id, done, entries.len());
    }

    // 4. Expire files that have been missing for longer than the retention period.
    // Folder renames recognized by the rescan carry their settings along (C2).
    if detect_folder_renames(app, lib, &before_paths, &on_disk, &moves).await? > 0 {
        let lib = library::get(&app.db, lib.id).await?;
        touched.extend(design::regroup_library(app, &lib).await?);
    }

    report.expired = expire_missing(app, &mut touched).await?;

    sqlx::query("UPDATE library SET last_scan_at = ? WHERE id = ?")
        .bind(ts)
        .bind(lib.id)
        .execute(&app.db)
        .await?;
    let phase: String = sqlx::query_scalar("SELECT init_phase FROM library WHERE id = ?")
        .bind(lib.id)
        .fetch_one(&app.db)
        .await?;
    let initializing = phase == "registered" || phase == "inventory";
    let new_work = phase == "ready" && (report.new + report.changed + report.moved) > 0;
    if initializing || new_work {
        library::set_phase(&app.db, lib.id, "hashing").await?;
    }
    finish(app, &touched).await?;
    // A new FreeCAD document may adopt exports (`Doc-Body.stl`) indexed before it.
    if new_cad_doc && !lib.is_managed() {
        let lib = library::get(&app.db, lib.id).await?;
        crate::design::regroup_library(app, &lib).await?;
    } else {
        // Also without changes: tree and auto keys depend on the whole folder tree, and an
        // update may have improved the detection.
        design::regroup_if_stale(app, lib).await?;
    }
    tracing::info!(
        "scanned {}: {} new, {} changed, {} moved, {} missing, {} restored, {} expired",
        lib.name,
        report.new,
        report.changed,
        report.moved,
        report.missing,
        report.restored,
        report.expired
    );
    Ok(report)
}

async fn finish(app: &App, touched: &HashSet<i64>) -> Result<()> {
    let ids: Vec<i64> = touched.iter().copied().collect();
    crate::folder_tags::sync(app, &ids).await?;
    for chunk in ids.chunks(500) {
        app.search.index_designs(chunk).await?;
    }
    Ok(())
}

async fn mark_present(
    conn: &mut SqliteConnection,
    id: i64,
    e: &DiskEntry,
    changed: bool,
) -> Result<()> {
    if changed {
        sqlx::query(
            "UPDATE file SET status = 'present', missing_since = NULL, size = ?, mtime = ?,
             hash = NULL, error = NULL WHERE id = ?",
        )
        .bind(e.size)
        .bind(e.mtime)
        .bind(id)
        .execute(&mut *conn)
        .await?;
        requeue_preview(conn, id).await?;
    } else {
        sqlx::query("UPDATE file SET status = 'present', missing_since = NULL WHERE id = ?")
            .bind(id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

pub async fn requeue_preview(conn: &mut SqliteConnection, file_id: i64) -> Result<()> {
    sqlx::query(
        "INSERT INTO preview (file_id, status, updated_at) VALUES (?, 'pending', ?)
         ON CONFLICT (file_id) DO UPDATE SET status = 'pending', reason = NULL, updated_at = excluded.updated_at",
    )
    .bind(file_id)
    .bind(now())
    .execute(conn)
    .await?;
    Ok(())
}

enum Move {
    /// Moved: design id, old library and old path of the moved file.
    Yes(i64, i64, String),
    /// Not a move; carries the hash if it was computed along the way.
    No(Option<String>),
}

/// A new file whose content equals exactly one missing file is that file, moved or
/// renamed: the existing row (design, metadata, tags) is kept and pointed to the new path.
/// With several missing files of that content the match is ambiguous and the file is new.
/// Only files with a candidate of equal size *and* mtime are hashed here; everything else is
/// hashed later in the regular hashing phase.
async fn try_move(
    app: &App,
    conn: &mut SqliteConnection,
    lib: &Library,
    strategies: &FolderStrategies,
    e: &DiskEntry,
) -> Result<Move> {
    let candidates_by_stat: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM file WHERE status = 'missing' AND hash IS NOT NULL AND size = ? AND mtime = ?",
    )
    .bind(e.size)
    .bind(e.mtime)
    .fetch_one(&mut *conn)
    .await?;
    if candidates_by_stat == 0 {
        return Ok(Move::No(None));
    }
    let Some(path) = lib.resolve(&e.rel) else {
        return Ok(Move::No(None));
    };
    let hash = match tokio::task::spawn_blocking(move || super::hash::hash_file(&path)).await? {
        Ok(h) => h,
        Err(err) => {
            tracing::warn!("hashing {} failed: {err:#}", e.rel);
            return Ok(Move::No(None));
        }
    };
    app.indexer.count_hashed();
    let candidates: Vec<(i64, i64, i64, String)> = sqlx::query_as(
        "SELECT id, design_id, library_id, rel_path FROM file WHERE status = 'missing' AND hash = ? LIMIT 2",
    )
    .bind(&hash)
    .fetch_all(&mut *conn)
    .await?;
    if candidates.len() != 1 {
        if !candidates.is_empty() {
            tracing::info!("ambiguous move for {}: treated as new file", e.rel);
        }
        return Ok(Move::No(Some(hash)));
    }
    let (file_id, design_id, old_lib_id, old_rel) = candidates[0].clone();
    let gk = key_for(conn, lib, strategies, &e.rel).await?;
    sqlx::query(
        "UPDATE file SET library_id = ?, rel_path = ?, size = ?, mtime = ?, status = 'present',
         missing_since = NULL, group_key = ?, error = NULL WHERE id = ?",
    )
    .bind(lib.id)
    .bind(&e.rel)
    .bind(e.size)
    .bind(e.mtime)
    .bind(&gk.0)
    .bind(file_id)
    .execute(&mut *conn)
    .await?;
    // Automatic design names follow the renamed file (C3).
    let old_lib = library::get(&app.db, old_lib_id).await?;
    let old_strategies = library::folder_strategies(&app.db, &old_lib).await?;
    design::follow_rename(
        conn,
        design_id,
        &super::rename::derived_name(&old_lib, &old_strategies, &old_rel),
        &super::rename::derived_name(lib, strategies, &e.rel),
    )
    .await?;
    tracing::info!("detected move of file {file_id} to {}", e.rel);
    Ok(Move::Yes(design_id, old_lib_id, old_rel))
}

/// Group key and default design name for a file. In the managed library the first path
/// component is the design id; if that design exists, it is returned as third element.
async fn key_for(
    conn: &mut SqliteConnection,
    lib: &Library,
    strategies: &FolderStrategies,
    rel: &str,
) -> Result<(String, String, Option<i64>)> {
    if lib.is_managed() {
        let (key, id) = grouping::managed_group_key(rel);
        if let Some(id) = id {
            let exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM design WHERE id = ?")
                .bind(id)
                .fetch_one(&mut *conn)
                .await?;
            if exists > 0 {
                let (_, file) = grouping::split_rel(rel);
                return Ok((key, grouping::stem(file).to_string(), Some(id)));
            }
        }
    }
    let gk = grouping::group_key(strategies, rel, &lib.name);
    Ok((gk.key, gk.name, None))
}

/// Inserts a new file, assigning it to the design of its group (preferring automatically
/// grouped siblings) or to a new design. Returns the design id.
async fn insert_new(
    conn: &mut SqliteConnection,
    lib: &Library,
    strategies: &FolderStrategies,
    e: &DiskEntry,
    hash: Option<String>,
) -> Result<i64> {
    let (key, name, managed_design) = key_for(conn, lib, strategies, &e.rel).await?;
    let design_id = match managed_design {
        Some(id) => id,
        None => {
            let sibling: Option<i64> = sqlx::query_scalar(
                "SELECT design_id FROM file WHERE library_id = ? AND group_key = ?
                 ORDER BY assignment = 'auto' DESC, id LIMIT 1",
            )
            .bind(lib.id)
            .bind(&key)
            .fetch_optional(&mut *conn)
            .await?;
            match sibling {
                Some(id) => id,
                None => design::create(conn, &name).await?,
            }
        }
    };
    insert_file(
        conn,
        lib.id,
        design_id,
        e.rel.as_str(),
        e.size,
        e.mtime,
        &e.file_type,
        &e.category,
        &key,
        hash.as_deref(),
        "auto",
    )
    .await?;
    Ok(design_id)
}

/// Inserts a file row plus its pending preview. Returns the file id.
#[allow(clippy::too_many_arguments)]
pub async fn insert_file(
    conn: &mut SqliteConnection,
    library_id: i64,
    design_id: i64,
    rel: &str,
    size: i64,
    mtime: i64,
    file_type: &str,
    category: &str,
    group_key: &str,
    hash: Option<&str>,
    assignment: &str,
) -> Result<i64> {
    let id = sqlx::query(
        "INSERT INTO file (design_id, library_id, rel_path, size, mtime, hash, file_type, category,
                           group_key, assignment, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(design_id)
    .bind(library_id)
    .bind(rel)
    .bind(size)
    .bind(mtime)
    .bind(hash)
    .bind(file_type)
    .bind(category)
    .bind(group_key)
    .bind(assignment)
    .bind(now())
    .execute(&mut *conn)
    .await?
    .last_insert_rowid();
    sqlx::query("INSERT INTO preview (file_id, status, updated_at) VALUES (?, 'pending', ?)")
        .bind(id)
        .bind(now())
        .execute(&mut *conn)
        .await?;
    Ok(id)
}

/// Removes index entries of files missing for longer than the retention period.
/// Designs left without files are deleted.
pub async fn expire_missing(app: &App, touched: &mut HashSet<i64>) -> Result<usize> {
    let cutoff = now() - app.cfg.missing_retention().as_secs() as i64;
    let rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT id, design_id FROM file WHERE status = 'missing' AND missing_since <= ?",
    )
    .bind(cutoff)
    .fetch_all(&app.db)
    .await?;
    if rows.is_empty() {
        return Ok(0);
    }
    let file_ids: Vec<i64> = rows.iter().map(|r| r.0).collect();
    let design_ids: Vec<i64> = rows.iter().map(|r| r.1).collect();
    remove_files(app, &file_ids).await?;
    let mut tx = app.db.begin().await?;
    design::delete_if_empty(&mut tx, &design_ids).await?;
    design::fix_covers(&mut tx, &design_ids).await?;
    tx.commit().await?;
    touched.extend(design_ids);
    Ok(rows.len())
}

/// Deletes file rows and their cached previews (never the files themselves).
pub async fn remove_files(app: &App, file_ids: &[i64]) -> Result<()> {
    for chunk in file_ids.chunks(500) {
        let mut tx = app.db.begin().await?;
        for id in chunk {
            let preview: Option<Option<String>> =
                sqlx::query_scalar("SELECT path FROM preview WHERE file_id = ?")
                    .bind(id)
                    .fetch_optional(&mut *tx)
                    .await?;
            if let Some(Some(p)) = preview {
                let _ = std::fs::remove_file(app.preview_dir().join(p));
            }
            sqlx::query("DELETE FROM file WHERE id = ?")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
    }
    crate::duplicates::prune_ignores(&app.db).await
}

fn walk(
    root: &Path,
    ignores: &IgnoreMatcher,
    cancel: &std::sync::atomic::AtomicBool,
    found: &std::sync::atomic::AtomicUsize,
) -> Result<Vec<DiskEntry>> {
    let reg = registry();
    let mut out = Vec::new();
    let rel_of = |p: &Path| -> Option<String> {
        let rel = p.strip_prefix(root).ok()?;
        let parts: Option<Vec<&str>> = rel.components().map(|c| c.as_os_str().to_str()).collect();
        Some(parts?.join("/"))
    };
    let it = WalkDir::new(root)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            match (rel_of(e.path()), e.file_name().to_str()) {
                (Some(rel), Some(name)) => !ignores.is_ignored(&rel, name),
                _ => {
                    tracing::warn!("skipping non-UTF-8 path {}", e.path().display());
                    false
                }
            }
        });
    for entry in it {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(Cancelled.into());
        }
        let e = match entry {
            Ok(e) => e,
            Err(err) => {
                tracing::warn!("walk error: {err}");
                continue;
            }
        };
        if !e.file_type().is_file() {
            continue;
        }
        found.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Some(rel) = rel_of(e.path()) else {
            continue;
        };
        let meta = match e.metadata() {
            Ok(m) => m,
            Err(err) => {
                tracing::warn!("stat {}: {err}", e.path().display());
                continue;
            }
        };
        let head = if reg.needs_magic(e.path()) {
            read_head(e.path())
        } else {
            None
        };
        let ft = reg.detect(e.path(), head.as_deref());
        out.push(DiskEntry {
            rel,
            size: meta.len() as i64,
            mtime: mtime_secs(&meta),
            file_type: ft.id.clone(),
            category: ft.category.clone(),
        });
    }
    Ok(out)
}

pub fn mtime_secs(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn read_head(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; MAGIC_LEN];
    let n = f.read(&mut buf).context("read").ok()?;
    buf.truncate(n);
    Some(buf)
}

/// Removes a library from the index. Files on disk are untouched. Designs left without
/// files are deleted with their metadata; designs with files elsewhere are kept.
pub async fn remove_library(app: &App, lib: &Library) -> Result<()> {
    let rows: Vec<(i64, i64)> =
        sqlx::query_as("SELECT id, design_id FROM file WHERE library_id = ?")
            .bind(lib.id)
            .fetch_all(&app.db)
            .await?;
    let file_ids: Vec<i64> = rows.iter().map(|r| r.0).collect();
    let mut design_ids: Vec<i64> = rows.iter().map(|r| r.1).collect();
    design_ids.sort_unstable();
    design_ids.dedup();
    remove_files(app, &file_ids).await?;
    let mut tx = app.db.begin().await?;
    design::delete_if_empty(&mut tx, &design_ids).await?;
    design::fix_covers(&mut tx, &design_ids).await?;
    sqlx::query("DELETE FROM library WHERE id = ?")
        .bind(lib.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    for chunk in design_ids.chunks(500) {
        app.search.index_designs(chunk).await?;
    }
    Ok(())
}

/// A folder with settings (grouping override) counts as renamed when none of its former
/// files is left at the old place and all of them were found again below one new folder
/// with the same relative layout. Then its settings move there. Otherwise they stay at the
/// old path (the UI lists them as settings of a missing folder). Returns transfers made.
async fn detect_folder_renames(
    app: &App,
    lib: &Library,
    before: &[String],
    on_disk: &HashSet<&str>,
    moves: &[(i64, String, String)],
) -> Result<usize> {
    let overrides: Vec<String> = sqlx::query_scalar(
        "SELECT folder FROM library_folder_grouping WHERE library_id = ? AND folder != ''",
    )
    .bind(lib.id)
    .fetch_all(&app.db)
    .await?;
    if overrides.is_empty() || moves.is_empty() {
        return Ok(0);
    }
    let moved: HashMap<&str, &str> = moves
        .iter()
        .filter(|(l, _, _)| *l == lib.id)
        .map(|(_, old, new)| (old.as_str(), new.as_str()))
        .collect();
    let mut transfers = 0;
    for folder in overrides {
        let prefix = format!("{folder}/");
        let former: Vec<&String> = before.iter().filter(|p| p.starts_with(&prefix)).collect();
        if former.is_empty() || former.iter().any(|p| on_disk.contains(p.as_str())) {
            continue;
        }
        let mut target: Option<String> = None;
        let unique = former.iter().all(|old| {
            let suffix = &old[folder.len()..];
            match moved.get(old.as_str()) {
                Some(new) if new.ends_with(suffix) && new.len() > suffix.len() => {
                    let t = &new[..new.len() - suffix.len()];
                    match &target {
                        None => {
                            target = Some(t.to_string());
                            true
                        }
                        Some(existing) => existing == t,
                    }
                }
                _ => false,
            }
        });
        if let (true, Some(to)) = (unique, target) {
            let mut tx = app.db.begin().await?;
            super::rename::transfer_folder_settings(&mut tx, lib.id, &folder, lib.id, &to).await?;
            tx.commit().await?;
            tracing::info!("folder {folder} renamed to {to}: settings moved");
            transfers += 1;
        }
    }
    Ok(transfers)
}
