//! Duplicates: the same content (blake3 hash) in present files of different designs.
//! The overview groups them by the set of designs that share content, because the user
//! acts on designs (merge, ignore, remove a copy), not on single hashes.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use anyhow::{Result, bail};
use serde::Serialize;

use crate::library;
use crate::preview::cover;
use crate::state::App;

/// SQL condition: file `f` is a duplicate the user has not ignored. Kept as a macro so it
/// can be spliced into constant SQL with `concat!`.
#[macro_export]
macro_rules! active_duplicate_sql {
    () => {
        "(f.hash IS NOT NULL AND f.status = 'present'
        AND EXISTS (SELECT 1 FROM file o WHERE o.hash = f.hash AND o.design_id != f.design_id
            AND o.status = 'present')
        AND NOT EXISTS (SELECT 1 FROM duplicate_ignore i WHERE i.hash = f.hash
            AND i.designs >= (SELECT COUNT(DISTINCT x.design_id) FROM file x
                WHERE x.hash = f.hash AND x.status = 'present')))"
    };
}

/// Most entries returned at once (sorted by duplicated space).
const LIMIT: usize = 200;

#[derive(Debug, Serialize)]
pub struct Overview {
    /// Entries in the requested view (open or ignored), before the limit.
    pub total: usize,
    /// Bytes that are stored more than once in the requested view.
    pub wasted: i64,
    pub open_total: usize,
    pub ignored_total: usize,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Serialize)]
pub struct Entry {
    /// Stable key: the design ids.
    pub key: String,
    pub hashes: Vec<String>,
    /// One line per shared content: a file name and its size.
    pub files: Vec<SharedFile>,
    pub wasted: i64,
    pub designs: Vec<EntryDesign>,
}

#[derive(Debug, Serialize)]
pub struct SharedFile {
    pub name: String,
    pub size: i64,
}

#[derive(Debug, Serialize)]
pub struct EntryDesign {
    pub id: i64,
    pub name: String,
    pub cover_file_id: Option<i64>,
    pub icon_category: String,
    pub library_name: String,
    pub managed: bool,
    /// Folder of the shared files ("" = library root).
    pub folder: String,
    /// Present files of the design.
    pub file_count: i64,
    /// The design's files with shared content (what "remove copy" removes).
    pub shared_file_ids: Vec<i64>,
    /// Every present file of the design is shared: a complete copy.
    pub full_copy: bool,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    hash: String,
    design_id: i64,
    rel_path: String,
    size: i64,
    library_name: String,
    library_kind: String,
}

struct Raw {
    designs: Vec<i64>,
    hashes: Vec<String>,
    ignored: bool,
}

async fn rows(app: &App) -> Result<Vec<Row>> {
    Ok(sqlx::query_as(
        "SELECT f.id, f.hash, f.design_id, f.rel_path, f.size, l.name AS library_name,
                l.kind AS library_kind
         FROM file f JOIN library l ON l.id = f.library_id
         WHERE f.status = 'present' AND f.hash IN (
            SELECT hash FROM file WHERE status = 'present' AND hash IS NOT NULL
            GROUP BY hash HAVING COUNT(DISTINCT design_id) > 1)
         ORDER BY f.id",
    )
    .fetch_all(&app.db)
    .await?)
}

/// Groups hashes by the set of designs holding them; ignored and open hashes never share
/// an entry.
fn group(rows: &[Row], ignores: &HashMap<String, i64>) -> Vec<Raw> {
    let mut by_hash: BTreeMap<&str, BTreeSet<i64>> = BTreeMap::new();
    for r in rows {
        by_hash.entry(&r.hash).or_default().insert(r.design_id);
    }
    let mut groups: BTreeMap<(bool, Vec<i64>), Vec<String>> = BTreeMap::new();
    for (hash, designs) in by_hash {
        let ignored = ignores
            .get(hash)
            .is_some_and(|&n| n >= designs.len() as i64);
        groups
            .entry((ignored, designs.into_iter().collect()))
            .or_default()
            .push(hash.to_string());
    }
    groups
        .into_iter()
        .map(|((ignored, designs), hashes)| Raw {
            designs,
            hashes,
            ignored,
        })
        .collect()
}

async fn ignores(app: &App) -> Result<HashMap<String, i64>> {
    Ok(
        sqlx::query_as::<_, (String, i64)>("SELECT hash, designs FROM duplicate_ignore")
            .fetch_all(&app.db)
            .await?
            .into_iter()
            .collect(),
    )
}

/// Number of open entries (for the navigation).
pub async fn open_count(app: &App) -> Result<usize> {
    let rows = rows(app).await?;
    let ignores = ignores(app).await?;
    Ok(group(&rows, &ignores).iter().filter(|g| !g.ignored).count())
}

fn wasted(rows: &[&Row]) -> i64 {
    // Every copy beyond the first is redundant.
    rows.first().map_or(0, |r| r.size * (rows.len() as i64 - 1))
}

fn common_dir<'a>(paths: impl Iterator<Item = &'a str>) -> String {
    let mut common: Option<Vec<&str>> = None;
    for p in paths {
        let dir: Vec<&str> = p.split('/').collect();
        let dir = &dir[..dir.len().saturating_sub(1)];
        common = Some(match common {
            None => dir.to_vec(),
            Some(c) => c
                .iter()
                .zip(dir)
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| *a)
                .collect(),
        });
    }
    common.unwrap_or_default().join("/")
}

/// The overview: open entries, or the ignored ones; optionally only entries with `design`.
pub async fn overview(app: &App, ignored: bool, design: Option<i64>) -> Result<Overview> {
    let rows = rows(app).await?;
    let ignores = ignores(app).await?;
    let groups = group(&rows, &ignores);
    let in_view = |g: &&Raw| design.is_none_or(|d| g.designs.contains(&d));
    let open_total = groups.iter().filter(|g| !g.ignored).filter(in_view).count();
    let ignored_total = groups.iter().filter(|g| g.ignored).filter(in_view).count();
    let selected: Vec<&Raw> = groups
        .iter()
        .filter(|g| g.ignored == ignored)
        .filter(in_view)
        .collect();

    let mut by_hash: HashMap<&str, Vec<&Row>> = HashMap::new();
    for r in &rows {
        by_hash.entry(&r.hash).or_default().push(r);
    }
    let mut entries: Vec<(i64, &Raw)> = selected
        .into_iter()
        .map(|g| {
            (
                g.hashes.iter().map(|h| wasted(&by_hash[h.as_str()])).sum(),
                g,
            )
        })
        .collect();
    let wasted_total = entries.iter().map(|e| e.0).sum();
    let total = entries.len();
    entries.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.designs.cmp(&b.1.designs)));
    entries.truncate(LIMIT);

    let design_ids: Vec<i64> = entries
        .iter()
        .flat_map(|e| e.1.designs.iter().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let ids_json = serde_json::to_string(&design_ids)?;
    let info: HashMap<i64, (String, i64)> = sqlx::query_as::<_, (i64, String, i64)>(
        "SELECT d.id, d.name,
            (SELECT COUNT(*) FROM file f WHERE f.design_id = d.id AND f.status = 'present')
         FROM design d WHERE d.id IN (SELECT value FROM json_each(?))",
    )
    .bind(&ids_json)
    .fetch_all(&app.db)
    .await?
    .into_iter()
    .map(|(id, name, n)| (id, (name, n)))
    .collect();
    let visuals = cover::visuals(&app.db, &design_ids).await?;

    let entries = entries
        .into_iter()
        .map(|(wasted, g)| {
            let files = g
                .hashes
                .iter()
                .map(|h| {
                    let r = by_hash[h.as_str()][0];
                    SharedFile {
                        name: library::grouping::split_rel(&r.rel_path).1.to_string(),
                        size: r.size,
                    }
                })
                .collect();
            let designs = g
                .designs
                .iter()
                .map(|&id| {
                    let mine: Vec<&Row> = g
                        .hashes
                        .iter()
                        .flat_map(|h| by_hash[h.as_str()].iter().copied())
                        .filter(|r| r.design_id == id)
                        .collect();
                    let (name, file_count) = info.get(&id).cloned().unwrap_or_default();
                    let visual = visuals.get(&id);
                    EntryDesign {
                        id,
                        name,
                        cover_file_id: visual.and_then(|v| v.cover_file_id),
                        icon_category: visual
                            .map_or_else(|| "other".into(), |v| v.icon_category.clone()),
                        library_name: mine[0].library_name.clone(),
                        managed: mine[0].library_kind == "managed",
                        folder: common_dir(mine.iter().map(|r| r.rel_path.as_str())),
                        full_copy: mine.len() as i64 >= file_count,
                        file_count,
                        shared_file_ids: mine.iter().map(|r| r.id).collect(),
                    }
                })
                .collect();
            Entry {
                key: g
                    .designs
                    .iter()
                    .map(i64::to_string)
                    .collect::<Vec<_>>()
                    .join("-"),
                hashes: g.hashes.clone(),
                files,
                wasted,
                designs,
            }
        })
        .collect();
    Ok(Overview {
        total,
        wasted: wasted_total,
        open_total,
        ignored_total,
        entries,
    })
}

/// Ignores the hashes for the designs holding them now.
pub async fn ignore(app: &App, hashes: &[String]) -> Result<()> {
    let mut tx = app.db.begin().await?;
    for h in hashes {
        sqlx::query(
            "INSERT OR REPLACE INTO duplicate_ignore (hash, designs, created_at)
             SELECT ?1, COUNT(DISTINCT design_id), ?2 FROM file
             WHERE hash = ?1 AND status = 'present'",
        )
        .bind(h)
        .bind(crate::db::now())
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn unignore(app: &App, hashes: &[String]) -> Result<()> {
    let mut tx = app.db.begin().await?;
    for h in hashes {
        sqlx::query("DELETE FROM duplicate_ignore WHERE hash = ?")
            .bind(h)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Removed {
    pub files: usize,
    /// Designs that had only these files: removed with their tags and description.
    pub designs_deleted: usize,
}

/// Removes copies: managed files are deleted, external files leave the index and get an
/// exact ignore pattern in their library (they stay on disk). Refused unless every file
/// is a present duplicate whose content stays present in another file.
pub async fn remove_copies(app: &App, file_ids: &[i64]) -> Result<Removed> {
    let _guard = app.indexer.lock_scans("remove duplicate copies").await;
    let ids_json = serde_json::to_string(file_ids)?;
    let files: Vec<(i64, String, i64, i64, String, String)> = sqlx::query_as(
        "SELECT f.id, f.hash, f.design_id, f.library_id, f.rel_path, l.kind
         FROM file f JOIN library l ON l.id = f.library_id
         WHERE f.id IN (SELECT value FROM json_each(?1)) AND f.status = 'present'
           AND f.hash IS NOT NULL
           AND EXISTS (SELECT 1 FROM file o WHERE o.hash = f.hash AND o.status = 'present'
               AND o.design_id != f.design_id
               AND o.id NOT IN (SELECT value FROM json_each(?1)))",
    )
    .bind(&ids_json)
    .fetch_all(&app.db)
    .await?;
    if files.len() != file_ids.len() {
        bail!("only copies whose content stays in another design can be removed");
    }
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM design")
        .fetch_one(&app.db)
        .await?;

    let mut designs: Vec<i64> = Vec::new();
    let mut external: BTreeMap<i64, Vec<(i64, String)>> = BTreeMap::new();
    for (id, _, design_id, lib_id, rel, kind) in files {
        if kind == "managed" {
            crate::managed::delete_file(app, id).await?;
        } else {
            designs.push(design_id);
            external.entry(lib_id).or_default().push((id, rel));
        }
    }
    for (lib_id, files) in &external {
        let lib = library::get(&app.db, *lib_id).await?;
        let mut patterns = lib.ignores();
        for (_, rel) in files {
            let p = library::exact_ignore_pattern(rel);
            if !patterns.contains(&p) {
                patterns.push(p);
            }
        }
        sqlx::query("UPDATE library SET ignore_patterns = ? WHERE id = ?")
            .bind(serde_json::to_string(&patterns)?)
            .bind(lib_id)
            .execute(&app.db)
            .await?;
        for (_, rel) in files {
            sqlx::query(
                "INSERT OR REPLACE INTO duplicate_exclusion (library_id, rel_path, pattern, created_at)
                 VALUES (?, ?, ?, ?)",
            )
            .bind(lib_id)
            .bind(rel)
            .bind(library::exact_ignore_pattern(rel))
            .bind(crate::db::now())
            .execute(&app.db)
            .await?;
        }
        let ids: Vec<i64> = files.iter().map(|f| f.0).collect();
        crate::indexer::scan::remove_files(app, &ids).await?;
    }
    designs.sort_unstable();
    designs.dedup();
    let mut tx = app.db.begin().await?;
    crate::design::delete_if_empty(&mut tx, &designs).await?;
    crate::design::fix_covers(&mut tx, &designs).await?;
    tx.commit().await?;
    for chunk in designs.chunks(500) {
        app.search.index_designs(chunk).await?;
    }
    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM design")
        .fetch_one(&app.db)
        .await?;
    tracing::info!("removed {} duplicate copies", file_ids.len());
    Ok(Removed {
        files: file_ids.len(),
        designs_deleted: (before - after).max(0) as usize,
    })
}

/// Drops ignores of content that no longer exists in the index. Waits while files are
/// waiting for their hash: a changed file is rehashed and may still have the old content.
pub async fn prune_ignores(db: &crate::db::Db) -> Result<()> {
    sqlx::query(
        "DELETE FROM duplicate_ignore
         WHERE NOT EXISTS (SELECT 1 FROM file f WHERE f.hash = duplicate_ignore.hash)
           AND NOT EXISTS (SELECT 1 FROM file f
               WHERE f.hash IS NULL AND f.error IS NULL AND f.status = 'present')",
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Takes the patterns added by "remove copy" out of the library again when their file is
/// gone from disk (otherwise a new file at that path would be ignored silently), and
/// forgets those the user deleted from the settings. Only for an online library. Returns
/// whether the library's patterns changed.
pub async fn prune_exclusions(app: &App, lib: &library::Library) -> Result<bool> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT rel_path, pattern FROM duplicate_exclusion WHERE library_id = ?")
            .bind(lib.id)
            .fetch_all(&app.db)
            .await?;
    if rows.is_empty() {
        return Ok(false);
    }
    let mut patterns = lib.ignores();
    let before = patterns.len();
    for (rel, pattern) in rows {
        let in_settings = patterns.contains(&pattern);
        let on_disk = lib.resolve(&rel).is_some_and(|p| p.exists());
        if in_settings && on_disk {
            continue;
        }
        patterns.retain(|p| p != &pattern);
        sqlx::query("DELETE FROM duplicate_exclusion WHERE library_id = ? AND rel_path = ?")
            .bind(lib.id)
            .bind(&rel)
            .execute(&app.db)
            .await?;
    }
    if patterns.len() == before {
        return Ok(false);
    }
    sqlx::query("UPDATE library SET ignore_patterns = ? WHERE id = ?")
        .bind(serde_json::to_string(&patterns)?)
        .bind(lib.id)
        .execute(&app.db)
        .await?;
    tracing::info!(
        "{}: {} exceptions for removed copies dropped (files gone)",
        lib.name,
        before - patterns.len()
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::common_dir;

    #[test]
    fn common_dir_of_files() {
        assert_eq!(common_dir(["a/b/x.svg", "a/b/c/y.svg"].into_iter()), "a/b");
        assert_eq!(common_dir(["x.svg", "a/y.svg"].into_iter()), "");
        assert_eq!(common_dir(["a/x.svg"].into_iter()), "a");
    }
}
