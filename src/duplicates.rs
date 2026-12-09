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
    /// Entries in the requested view (open or ignored), both sections, before the limit.
    pub total: usize,
    /// Bytes that are stored more than once in the requested view.
    pub wasted: i64,
    pub open_total: usize,
    pub ignored_total: usize,
    /// Designs whose every file exists in other designs (first design of each entry).
    pub copies: Vec<Entry>,
    pub copies_total: usize,
    /// Files shared by designs that also hold files of their own.
    pub entries: Vec<Entry>,
    pub entries_total: usize,
}

#[derive(Debug, Serialize)]
pub struct Entry {
    /// Stable key: the design ids (a copy entry: "c" and the copy's id).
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

/// Content shared by a set of designs.
struct Raw {
    designs: Vec<i64>,
    hashes: Vec<String>,
    ignored: bool,
}

/// A design whose every present file exists in other designs.
struct Copy {
    design: i64,
    hashes: Vec<String>,
    /// The other designs holding any of these contents.
    others: Vec<i64>,
    ignored: bool,
}

struct Classified {
    copies: Vec<Copy>,
    groups: Vec<Raw>,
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

/// Present files per design, for the designs in `rows`.
async fn file_counts(app: &App, rows: &[Row]) -> Result<HashMap<i64, i64>> {
    let ids: BTreeSet<i64> = rows.iter().map(|r| r.design_id).collect();
    Ok(sqlx::query_as::<_, (i64, i64)>(
        "SELECT design_id, COUNT(*) FROM file
         WHERE status = 'present' AND design_id IN (SELECT value FROM json_each(?))
         GROUP BY design_id",
    )
    .bind(serde_json::to_string(&ids)?)
    .fetch_all(&app.db)
    .await?
    .into_iter()
    .collect())
}

/// Splits the duplicated content into complete copies and shared files, per view (open
/// or ignored; a content is ignored while no further design holds it).
///
/// A design is a complete copy in a view when every present file of it has a content of
/// that view. It gets its own entry, unless another complete copy holds all its contents
/// (that one's entry lists it). Shared files: content grouped by the set of designs
/// holding it, complete copies left out; content left in fewer than two designs drops out.
fn classify(
    rows: &[Row],
    ignores: &HashMap<String, i64>,
    counts: &HashMap<i64, i64>,
) -> Classified {
    let mut by_hash: BTreeMap<&str, BTreeSet<i64>> = BTreeMap::new();
    for r in rows {
        by_hash.entry(&r.hash).or_default().insert(r.design_id);
    }
    let ignored_hash = |h: &str| {
        ignores
            .get(h)
            .is_some_and(|&n| n >= by_hash[h].len() as i64)
    };
    let mut copies = Vec::new();
    let mut groups = Vec::new();
    for view in [false, true] {
        let mut files: BTreeMap<i64, i64> = BTreeMap::new();
        let mut contents: HashMap<i64, BTreeSet<&str>> = HashMap::new();
        for r in rows.iter().filter(|r| ignored_hash(&r.hash) == view) {
            *files.entry(r.design_id).or_default() += 1;
            contents.entry(r.design_id).or_default().insert(&r.hash);
        }
        let full: BTreeSet<i64> = files
            .iter()
            .filter(|&(d, n)| counts.get(d).is_some_and(|c| n >= c))
            .map(|(&d, _)| d)
            .collect();
        for &d in &full {
            let mine = &contents[&d];
            // Another complete copy with all of these contents (equal sets: the lower id).
            let covered = by_hash[mine.first().unwrap()].iter().any(|&e| {
                e != d
                    && full.contains(&e)
                    && contents[&e].is_superset(mine)
                    && (contents[&e].len() > mine.len() || e < d)
            });
            if covered {
                continue;
            }
            let others: BTreeSet<i64> = mine
                .iter()
                .flat_map(|h| by_hash[h].iter().copied())
                .filter(|&e| e != d)
                .collect();
            copies.push(Copy {
                design: d,
                hashes: mine.iter().map(|h| h.to_string()).collect(),
                others: others.into_iter().collect(),
                ignored: view,
            });
        }
        let mut sets: BTreeMap<Vec<i64>, Vec<String>> = BTreeMap::new();
        for (&hash, designs) in by_hash.iter().filter(|(h, _)| ignored_hash(h) == view) {
            let rest: Vec<i64> = designs.difference(&full).copied().collect();
            if rest.len() > 1 {
                sets.entry(rest).or_default().push(hash.to_string());
            }
        }
        groups.extend(sets.into_iter().map(|(designs, hashes)| Raw {
            designs,
            hashes,
            ignored: view,
        }));
    }
    Classified { copies, groups }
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

async fn classified(app: &App) -> Result<(Vec<Row>, HashMap<i64, i64>, Classified)> {
    let rows = rows(app).await?;
    let ignores = ignores(app).await?;
    let counts = file_counts(app, &rows).await?;
    let c = classify(&rows, &ignores, &counts);
    Ok((rows, counts, c))
}

/// Number of open entries in both sections (for the navigation).
pub async fn open_count(app: &App) -> Result<usize> {
    let (_, _, c) = classified(app).await?;
    Ok(c.copies.iter().filter(|g| !g.ignored).count()
        + c.groups.iter().filter(|g| !g.ignored).count())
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

fn file_name(r: &Row) -> String {
    library::grouping::split_rel(&r.rel_path).1.to_string()
}

/// The overview: open entries, or the ignored ones; optionally only entries with `design`.
pub async fn overview(app: &App, ignored: bool, design: Option<i64>) -> Result<Overview> {
    let (rows, counts, c) = classified(app).await?;
    let copy_in_view = |g: &&Copy| design.is_none_or(|d| g.design == d || g.others.contains(&d));
    let group_in_view = |g: &&Raw| design.is_none_or(|d| g.designs.contains(&d));
    let open_total = c
        .copies
        .iter()
        .filter(|g| !g.ignored)
        .filter(copy_in_view)
        .count()
        + c.groups
            .iter()
            .filter(|g| !g.ignored)
            .filter(group_in_view)
            .count();
    let ignored_total = c
        .copies
        .iter()
        .filter(|g| g.ignored)
        .filter(copy_in_view)
        .count()
        + c.groups
            .iter()
            .filter(|g| g.ignored)
            .filter(group_in_view)
            .count();

    let mut by_hash: HashMap<&str, Vec<&Row>> = HashMap::new();
    for r in &rows {
        by_hash.entry(&r.hash).or_default().push(r);
    }
    let own_rows = |d: i64, hashes: &[String]| -> Vec<&Row> {
        hashes
            .iter()
            .flat_map(|h| by_hash[h.as_str()].iter().copied())
            .filter(|r| r.design_id == d)
            .collect()
    };

    // A complete copy wastes all its bytes: removing it loses no content.
    let mut copies: Vec<(i64, &Copy)> = c
        .copies
        .iter()
        .filter(|g| g.ignored == ignored)
        .filter(copy_in_view)
        .map(|g| {
            (
                own_rows(g.design, &g.hashes).iter().map(|r| r.size).sum(),
                g,
            )
        })
        .collect();
    let mut groups: Vec<(i64, &Raw)> = c
        .groups
        .iter()
        .filter(|g| g.ignored == ignored)
        .filter(group_in_view)
        .map(|g| {
            (
                // Only the copies in these designs: a complete copy counts in its own entry.
                g.hashes
                    .iter()
                    .map(|h| {
                        let rows: Vec<&Row> = by_hash[h.as_str()]
                            .iter()
                            .copied()
                            .filter(|r| g.designs.contains(&r.design_id))
                            .collect();
                        wasted(&rows)
                    })
                    .sum(),
                g,
            )
        })
        .collect();
    let wasted_total =
        copies.iter().map(|e| e.0).sum::<i64>() + groups.iter().map(|e| e.0).sum::<i64>();
    let copies_total = copies.len();
    let entries_total = groups.len();
    copies.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.design.cmp(&b.1.design)));
    copies.truncate(LIMIT);
    groups.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.designs.cmp(&b.1.designs)));
    groups.truncate(LIMIT);

    let design_ids: Vec<i64> = copies
        .iter()
        .flat_map(|e| std::iter::once(e.1.design).chain(e.1.others.iter().copied()))
        .chain(groups.iter().flat_map(|e| e.1.designs.iter().copied()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let names: HashMap<i64, String> = sqlx::query_as::<_, (i64, String)>(
        "SELECT id, name FROM design WHERE id IN (SELECT value FROM json_each(?))",
    )
    .bind(serde_json::to_string(&design_ids)?)
    .fetch_all(&app.db)
    .await?
    .into_iter()
    .collect();
    let visuals = cover::visuals(&app.db, &design_ids).await?;

    let entry_design = |id: i64, hashes: &[String]| {
        let mine = own_rows(id, hashes);
        let file_count = counts.get(&id).copied().unwrap_or_default();
        let visual = visuals.get(&id);
        EntryDesign {
            id,
            name: names.get(&id).cloned().unwrap_or_default(),
            cover_file_id: visual.and_then(|v| v.cover_file_id),
            icon_category: visual.map_or_else(|| "other".into(), |v| v.icon_category.clone()),
            library_name: mine[0].library_name.clone(),
            managed: mine[0].library_kind == "managed",
            folder: common_dir(mine.iter().map(|r| r.rel_path.as_str())),
            full_copy: mine.len() as i64 >= file_count,
            file_count,
            shared_file_ids: mine.iter().map(|r| r.id).collect(),
        }
    };

    let copies = copies
        .into_iter()
        .map(|(wasted, g)| Entry {
            key: format!("c{}", g.design),
            hashes: g.hashes.clone(),
            files: own_rows(g.design, &g.hashes)
                .into_iter()
                .map(|r| SharedFile {
                    name: file_name(r),
                    size: r.size,
                })
                .collect(),
            wasted,
            designs: std::iter::once(g.design)
                .chain(g.others.iter().copied())
                .map(|id| entry_design(id, &g.hashes))
                .collect(),
        })
        .collect();
    let entries = groups
        .into_iter()
        .map(|(wasted, g)| Entry {
            key: g
                .designs
                .iter()
                .map(i64::to_string)
                .collect::<Vec<_>>()
                .join("-"),
            hashes: g.hashes.clone(),
            files: g
                .hashes
                .iter()
                .map(|h| {
                    let r = by_hash[h.as_str()]
                        .iter()
                        .find(|r| g.designs.contains(&r.design_id))
                        .unwrap();
                    SharedFile {
                        name: file_name(r),
                        size: r.size,
                    }
                })
                .collect(),
            wasted,
            designs: g
                .designs
                .iter()
                .map(|&id| entry_design(id, &g.hashes))
                .collect(),
        })
        .collect();
    Ok(Overview {
        total: copies_total + entries_total,
        wasted: wasted_total,
        open_total,
        ignored_total,
        copies,
        copies_total,
        entries,
        entries_total,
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
