//! Renames and moves reported by the filesystem watcher (old and new path known): index
//! rows are rewritten directly, without hashing — for single files and for whole folders.
//! Folder settings (grouping overrides, folder ignore patterns) move along, automatic
//! design names follow (C3), folder tags are re-synced.

use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;
use sqlx::SqliteConnection;

use crate::design;
use crate::library::grouping::{self, FolderStrategies, group_key};
use crate::library::{self, IgnoreMatcher, Library};
use crate::state::App;

/// Name a file would give its design at `rel` (the automatic design name).
pub fn derived_name(lib: &Library, strategies: &FolderStrategies, rel: &str) -> String {
    if lib.is_managed() {
        grouping::stem(grouping::split_rel(rel).1).to_string()
    } else {
        group_key(strategies, rel, &lib.name).name
    }
}

pub fn group_key_for(lib: &Library, strategies: &FolderStrategies, rel: &str) -> String {
    if lib.is_managed() {
        grouping::managed_group_key(rel).0
    } else {
        group_key(strategies, rel, &lib.name).key
    }
}

fn under(path: &str, prefix: &str) -> Option<String> {
    if path == prefix {
        Some(String::new())
    } else {
        path.strip_prefix(prefix)
            .filter(|rest| rest.starts_with('/'))
            .map(str::to_string)
    }
}

/// Moves folder-bound settings from `from_lib:from` to `to_lib:to`: grouping overrides of
/// the folder and its subfolders, and path ignore patterns below it.
pub async fn transfer_folder_settings(
    conn: &mut SqliteConnection,
    from_lib: i64,
    from: &str,
    to_lib: i64,
    to: &str,
) -> Result<usize> {
    let mut moved = 0;
    let overrides: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT folder, grouping, subfolders FROM library_folder_grouping WHERE library_id = ?",
    )
    .bind(from_lib)
    .fetch_all(&mut *conn)
    .await?;
    for (folder, g, sub) in overrides {
        let Some(rest) = under(&folder, from) else {
            continue;
        };
        sqlx::query("DELETE FROM library_folder_grouping WHERE library_id = ? AND folder = ?")
            .bind(from_lib)
            .bind(&folder)
            .execute(&mut *conn)
            .await?;
        sqlx::query("INSERT OR REPLACE INTO library_folder_grouping (library_id, folder, grouping, subfolders) VALUES (?, ?, ?, ?)")
            .bind(to_lib)
            .bind(format!("{to}{rest}"))
            .bind(g)
            .bind(sub)
            .execute(&mut *conn)
            .await?;
        moved += 1;
    }
    // Path patterns like `archiv/**` below the folder.
    let load = |id: i64| {
        sqlx::query_scalar::<_, String>("SELECT ignore_patterns FROM library WHERE id = ?").bind(id)
    };
    let from_patterns: Vec<String> =
        serde_json::from_str(&load(from_lib).fetch_one(&mut *conn).await?).unwrap_or_default();
    let mut keep = Vec::new();
    let mut moving = Vec::new();
    for p in from_patterns {
        let bare = p.trim_start_matches('/');
        match (bare.contains('/'), under(bare, from)) {
            (true, Some(rest)) => moving.push(format!("{to}{rest}")),
            _ => keep.push(p),
        }
    }
    if !moving.is_empty() {
        moved += moving.len();
        let mut target: Vec<String> = if from_lib == to_lib {
            keep
        } else {
            sqlx::query("UPDATE library SET ignore_patterns = ? WHERE id = ?")
                .bind(serde_json::to_string(&keep)?)
                .bind(from_lib)
                .execute(&mut *conn)
                .await?;
            serde_json::from_str(&load(to_lib).fetch_one(&mut *conn).await?).unwrap_or_default()
        };
        target.extend(moving);
        sqlx::query("UPDATE library SET ignore_patterns = ? WHERE id = ?")
            .bind(serde_json::to_string(&target)?)
            .bind(to_lib)
            .execute(&mut *conn)
            .await?;
    }
    Ok(moved)
}

fn rel_in(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let parts: Option<Vec<&str>> = rel.components().map(|c| c.as_os_str().to_str()).collect();
    let s = parts?.join("/");
    (!s.is_empty()).then_some(s)
}

/// The library (online, deepest root) containing `path`, with the relative path.
fn locate(libs: &[Library], path: &Path) -> Option<(Library, String)> {
    libs.iter()
        .filter(|l| l.is_online())
        .filter_map(|l| rel_in(&l.root(), path).map(|r| (l.clone(), r)))
        .max_by_key(|(l, _)| l.root_path.len())
}

/// Applies a rename/move event. Returns the number of index rows rewritten, or `None` if
/// the event does not concern indexed files (then the regular rescan takes care).
pub async fn apply_rename(app: &App, from: &Path, to: &Path) -> Result<Option<usize>> {
    let libs = library::list(&app.db).await?;
    let (Some((lf, rel_from)), Some((lt, rel_to))) = (locate(&libs, from), locate(&libs, to))
    else {
        return Ok(None);
    };
    // Renamed into an ignored place: behaves like a deletion, left to the rescan.
    let ignores = IgnoreMatcher::new(&lt.ignores())?;
    let mut acc = String::new();
    for seg in rel_to.split('/') {
        if !acc.is_empty() {
            acc.push('/');
        }
        acc.push_str(seg);
        if ignores.is_ignored(&acc, seg) {
            return Ok(None);
        }
    }

    let _guard = app.indexer.lock_scans("apply rename").await;
    let rows: Vec<(i64, i64, String)> = sqlx::query_as(
        "SELECT id, design_id, rel_path FROM file WHERE library_id = ?
         AND (rel_path = ?2 OR substr(rel_path, 1, length(?2) + 1) = ?2 || '/')",
    )
    .bind(lf.id)
    .bind(&rel_from)
    .fetch_all(&app.db)
    .await?;
    if rows.is_empty() {
        return Ok(None);
    }
    let is_folder = !rows.iter().any(|(_, _, r)| *r == rel_from);
    let before = library::folder_strategies(&app.db, &lf).await?;

    let mut tx = app.db.begin().await?;
    if is_folder {
        transfer_folder_settings(&mut tx, lf.id, &rel_from, lt.id, &rel_to).await?;
    }
    tx.commit().await?;
    let lt = library::get(&app.db, lt.id).await?;
    let mut after = library::folder_strategies(&app.db, &lt).await?;
    for (_, _, rel) in &rows {
        after.note_file(&format!("{rel_to}{}", &rel[rel_from.len()..]));
    }

    let mut tx = app.db.begin().await?;
    let mut replaced: Vec<(i64, i64)> = Vec::new();
    let mut designs: HashMap<i64, ()> = HashMap::new();
    for (id, design_id, rel) in &rows {
        let new_rel = format!("{rel_to}{}", &rel[rel_from.len()..]);
        // A file that was overwritten by the rename loses its index entry.
        let clash: Option<(i64, i64)> = sqlx::query_as(
            "SELECT id, design_id FROM file WHERE library_id = ? AND rel_path = ? AND id != ?",
        )
        .bind(lt.id)
        .bind(&new_rel)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some((cid, cdesign)) = clash {
            sqlx::query("DELETE FROM file WHERE id = ?")
                .bind(cid)
                .execute(&mut *tx)
                .await?;
            replaced.push((cid, cdesign));
        }
        sqlx::query(
            "UPDATE file SET library_id = ?, rel_path = ?, group_key = ?, status = 'present', missing_since = NULL
             WHERE id = ?",
        )
        .bind(lt.id)
        .bind(&new_rel)
        .bind(group_key_for(&lt, &after, &new_rel))
        .bind(id)
        .execute(&mut *tx)
        .await?;
        let old_name = derived_name(&lf, &before, rel);
        let new_name = derived_name(&lt, &after, &new_rel);
        design::follow_rename(&mut tx, *design_id, &old_name, &new_name).await?;
        designs.insert(*design_id, ());
    }
    let mut ids: Vec<i64> = designs.into_keys().collect();
    ids.extend(replaced.iter().map(|r| r.1));
    design::delete_if_empty(&mut tx, &ids).await?;
    design::fix_covers(&mut tx, &ids).await?;
    tx.commit().await?;
    for (cid, _) in &replaced {
        let _ = std::fs::remove_file(app.preview_dir().join(crate::preview::cache_rel_path(*cid)));
    }
    crate::folder_tags::sync(app, &ids).await?;
    app.search.index_designs(&ids).await?;
    design::regroup_if_stale(app, &lt).await?;
    if lf.id != lt.id {
        design::regroup_if_stale(app, &lf).await?;
    }
    tracing::info!(
        "applied rename {} → {} ({} files)",
        from.display(),
        to.display(),
        rows.len()
    );
    Ok(Some(rows.len()))
}
