//! Automatic tags from folder names (opt-in per library).
//!
//! Each folder segment of a file's path becomes a tag (normalized like manual tags),
//! except ignored names and pure numbers (years, versions). Rows carry
//! `design_tag.source = 'auto_folder'`; a tag that is also set manually is `manual`.
//! Removing an automatic tag leaves a tombstone so it is never re-added to that design.
//! [`sync`] recomputes the automatic tags of designs from their current files; it runs
//! after scans, moves, merges/splits and setting changes.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::Result;
use serde::Serialize;
use sqlx::SqliteConnection;

use crate::library::{Library, grouping};
use crate::state::App;
use crate::tags;

/// Tags a file path yields, given the library's ignore list (normalized names).
pub fn candidates(library_kind: &str, rel_path: &str, ignores: &HashSet<String>) -> Vec<String> {
    grouping::user_folder(library_kind, rel_path)
        .split('/')
        .filter_map(|seg| tags::validate(seg).ok())
        .filter(|t| {
            !t.chars()
                .all(|c| c.is_ascii_digit() || c == '.' || c == '-' || c == '_')
        })
        .filter(|t| !ignores.contains(t))
        .collect()
}

/// Desired automatic tags per design (from files in libraries with folder tags enabled,
/// without tombstones).
async fn desired(
    conn: &mut SqliteConnection,
    design_ids: &[i64],
) -> Result<HashMap<i64, BTreeSet<String>>> {
    let json = serde_json::to_string(design_ids)?;
    let rows: Vec<(i64, String, String, String)> = sqlx::query_as(
        "SELECT f.design_id, f.rel_path, l.kind, l.folder_tag_ignores FROM file f JOIN library l ON l.id = f.library_id
         WHERE l.folder_tags = 1 AND f.design_id IN (SELECT value FROM json_each(?))",
    )
    .bind(&json)
    .fetch_all(&mut *conn)
    .await?;
    let tombstones: HashSet<(i64, String)> = sqlx::query_as(
        "SELECT design_id, tag FROM design_tag_tombstone WHERE design_id IN (SELECT value FROM json_each(?))",
    )
    .bind(&json)
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .collect();
    let mut out: HashMap<i64, BTreeSet<String>> = HashMap::new();
    let mut ignore_cache: HashMap<String, HashSet<String>> = HashMap::new();
    for (design, rel, kind, ignores_json) in rows {
        let ignores = ignore_cache.entry(ignores_json.clone()).or_insert_with(|| {
            serde_json::from_str::<Vec<String>>(&ignores_json)
                .unwrap_or_default()
                .iter()
                .map(|t| tags::normalize(t))
                .collect()
        });
        for t in candidates(&kind, &rel, ignores) {
            if !tombstones.contains(&(design, t.clone())) {
                out.entry(design).or_default().insert(t);
            }
        }
    }
    Ok(out)
}

/// Brings the automatic tags of the given designs in line with their files. Manual tags
/// are never touched. Does not reindex search (callers do).
pub async fn sync(app: &App, design_ids: &[i64]) -> Result<()> {
    for chunk in design_ids.chunks(500) {
        let mut tx = app.db.begin().await?;
        let want = desired(&mut tx, chunk).await?;
        let existing: Vec<(i64, String, String)> = sqlx::query_as(
            "SELECT dt.design_id, t.name, dt.source FROM design_tag dt JOIN tag t ON t.id = dt.tag_id
             WHERE dt.design_id IN (SELECT value FROM json_each(?))",
        )
        .bind(serde_json::to_string(chunk)?)
        .fetch_all(&mut *tx)
        .await?;
        let mut have: HashMap<i64, HashMap<String, String>> = HashMap::new();
        for (d, t, s) in existing {
            have.entry(d).or_default().insert(t, s);
        }
        let mut changed = false;
        for &d in chunk {
            let want_d = want.get(&d).cloned().unwrap_or_default();
            let have_d = have.remove(&d).unwrap_or_default();
            for (t, source) in &have_d {
                if source == "auto_folder" && !want_d.contains(t) {
                    sqlx::query("DELETE FROM design_tag WHERE design_id = ? AND tag_id = (SELECT id FROM tag WHERE name = ?)")
                        .bind(d)
                        .bind(t)
                        .execute(&mut *tx)
                        .await?;
                    changed = true;
                }
            }
            for t in want_d.iter().filter(|t| !have_d.contains_key(*t)) {
                let tag_id = tags::tag_id(&mut tx, t).await?;
                sqlx::query("INSERT OR IGNORE INTO design_tag (design_id, tag_id, source) VALUES (?, ?, 'auto_folder')")
                    .bind(d)
                    .bind(tag_id)
                    .execute(&mut *tx)
                    .await?;
                changed = true;
            }
        }
        if changed {
            tags::delete_unused(&mut tx).await?;
        }
        tx.commit().await?;
    }
    Ok(())
}

/// Designs with files in a library.
pub async fn library_designs(app: &App, lib_id: i64) -> Result<Vec<i64>> {
    Ok(
        sqlx::query_scalar("SELECT DISTINCT design_id FROM file WHERE library_id = ?")
            .bind(lib_id)
            .fetch_all(&app.db)
            .await?,
    )
}

/// Re-syncs all designs of a library (after enabling/disabling or ignore list changes).
pub async fn sync_library(app: &App, lib_id: i64) -> Result<()> {
    let ids = library_designs(app, lib_id).await?;
    sync(app, &ids).await?;
    for chunk in ids.chunks(500) {
        app.search.index_designs(chunk).await?;
    }
    Ok(())
}

#[derive(Debug, Serialize, PartialEq)]
pub struct PreviewTag {
    pub tag: String,
    /// Designs that would get the tag.
    pub designs: usize,
    /// Designs that have it already (manually or automatically).
    pub existing: usize,
}

/// What enabling folder tags with the given ignore list would produce for a library.
pub async fn preview(app: &App, lib: &Library, ignores: &[String]) -> Result<Vec<PreviewTag>> {
    let ignores: HashSet<String> = ignores.iter().map(|t| tags::normalize(t)).collect();
    let rows: Vec<(i64, String)> =
        sqlx::query_as("SELECT design_id, rel_path FROM file WHERE library_id = ?")
            .bind(lib.id)
            .fetch_all(&app.db)
            .await?;
    let tombstones: HashSet<(i64, String)> = sqlx::query_as(
        "SELECT ts.design_id, ts.tag FROM design_tag_tombstone ts
         WHERE ts.design_id IN (SELECT design_id FROM file WHERE library_id = ?)",
    )
    .bind(lib.id)
    .fetch_all(&app.db)
    .await?
    .into_iter()
    .collect();
    let present: HashSet<(i64, String)> = sqlx::query_as(
        "SELECT dt.design_id, t.name FROM design_tag dt JOIN tag t ON t.id = dt.tag_id
         WHERE dt.design_id IN (SELECT design_id FROM file WHERE library_id = ?)",
    )
    .bind(lib.id)
    .fetch_all(&app.db)
    .await?
    .into_iter()
    .collect();
    let mut per_tag: BTreeMap<String, BTreeSet<i64>> = BTreeMap::new();
    for (d, rel) in rows {
        for t in candidates(&lib.kind, &rel, &ignores) {
            if !tombstones.contains(&(d, t.clone())) {
                per_tag.entry(t).or_default().insert(d);
            }
        }
    }
    let mut out: Vec<PreviewTag> = per_tag
        .into_iter()
        .map(|(tag, ds)| PreviewTag {
            existing: ds
                .iter()
                .filter(|d| present.contains(&(**d, tag.clone())))
                .count(),
            designs: ds.len(),
            tag,
        })
        .collect();
    out.sort_by(|a, b| b.designs.cmp(&a.designs).then(a.tag.cmp(&b.tag)));
    Ok(out)
}

/// Number of automatic tag assignments on designs of a library.
pub async fn auto_count(app: &App, lib_id: i64) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT COUNT(*) FROM design_tag WHERE source = 'auto_folder'
         AND design_id IN (SELECT design_id FROM file WHERE library_id = ?)",
    )
    .bind(lib_id)
    .fetch_one(&app.db)
    .await?)
}

/// Removes all automatic tags from the designs of a library and disables folder tags for
/// it (otherwise the next scan would add them again). Manual tags stay. Returns the number
/// of removed assignments.
pub async fn remove_all(app: &App, lib_id: i64) -> Result<i64> {
    let before = auto_count(app, lib_id).await?;
    sqlx::query("UPDATE library SET folder_tags = 0 WHERE id = ?")
        .bind(lib_id)
        .execute(&app.db)
        .await?;
    let ids = library_designs(app, lib_id).await?;
    let mut tx = app.db.begin().await?;
    sqlx::query(
        "DELETE FROM design_tag WHERE source = 'auto_folder'
         AND design_id IN (SELECT design_id FROM file WHERE library_id = ?)",
    )
    .bind(lib_id)
    .execute(&mut *tx)
    .await?;
    tags::delete_unused(&mut tx).await?;
    tx.commit().await?;
    // Designs that also live in other libraries keep those libraries' folder tags.
    sync(app, &ids).await?;
    for chunk in ids.chunks(500) {
        app.search.index_designs(chunk).await?;
    }
    Ok(before - auto_count(app, lib_id).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_rules() {
        let ignores: HashSet<String> = ["neu".to_string(), "archiv".to_string()].into();
        assert_eq!(
            candidates(
                "external",
                "Weihnachten/Sterne Groß/2024/neu/v2.1/stern.svg",
                &ignores
            ),
            // pure numbers (years) are skipped, other names like "v2.1" stay (deselectable)
            vec!["weihnachten", "sterne groß", "v2.1"]
        );
        assert_eq!(
            candidates("external", "stern.svg", &ignores),
            Vec::<String>::new()
        );
        // Managed library: the design-id folder is not a user folder.
        assert_eq!(
            candidates("managed", "12/Deckel/a.stl", &ignores),
            vec!["deckel"]
        );
        assert_eq!(
            candidates("external", "Archiv/a,b/x.svg", &ignores),
            Vec::<String>::new()
        );
    }
}
