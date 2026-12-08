//! Design aggregate operations: creation, cleanup, merge, split and regrouping.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{Result, bail};
use sqlx::SqliteConnection;

use crate::db::now;
use crate::library::grouping::{self, group_key};
use crate::library::{self, Library};
use crate::state::App;

/// New design whose name is derived from its files (follows renames, see C3).
pub async fn create(conn: &mut SqliteConnection, name: &str) -> Result<i64> {
    insert(conn, name, name, true).await
}

/// New design with a name given by the user or not derivable from the files (ZIP name).
/// `default` is what the name returns to when the user resets it.
pub async fn create_named(conn: &mut SqliteConnection, name: &str, default: &str) -> Result<i64> {
    insert(conn, name, default, false).await
}

async fn insert(conn: &mut SqliteConnection, name: &str, default: &str, auto: bool) -> Result<i64> {
    let ts = now();
    Ok(sqlx::query(
        "INSERT INTO design (name, default_name, name_is_auto, name_manual, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(name)
    .bind(default)
    .bind(auto)
    .bind(!auto)
    .bind(ts)
    .bind(ts)
    .execute(conn)
    .await?
    .last_insert_rowid())
}

/// Lets an automatic design name follow a renamed/moved file: if the name is automatic
/// and equals the name derived from the old path, it becomes the one from the new path.
/// The default name follows as well, also while a custom title is shown.
pub async fn follow_rename(
    conn: &mut SqliteConnection,
    design_id: i64,
    old_name: &str,
    new_name: &str,
) -> Result<()> {
    if old_name == new_name {
        return Ok(());
    }
    sqlx::query("UPDATE design SET name = ? WHERE id = ? AND name_is_auto = 1 AND name = ?")
        .bind(new_name)
        .bind(design_id)
        .bind(old_name)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "UPDATE design SET default_name = ? WHERE id = ? AND (default_name = ? OR default_name IS NULL)",
    )
    .bind(new_name)
    .bind(design_id)
    .bind(old_name)
    .execute(conn)
    .await?;
    Ok(())
}

/// Sets a custom title, or resets to the default name when `name` is empty or equal to
/// it. Returns false when there is nothing to reset to.
pub async fn set_name(conn: &mut SqliteConnection, id: i64, name: &str) -> Result<bool> {
    let default: Option<String> =
        sqlx::query_scalar("SELECT default_name FROM design WHERE id = ?")
            .bind(id)
            .fetch_one(&mut *conn)
            .await?;
    let name = name.trim();
    if name.is_empty() || default.as_deref() == Some(name) {
        let Some(default) = default else {
            return Ok(false);
        };
        sqlx::query("UPDATE design SET name = ?, name_manual = 0, name_is_auto = 1 WHERE id = ?")
            .bind(default)
            .bind(id)
            .execute(conn)
            .await?;
    } else {
        sqlx::query("UPDATE design SET name = ?, name_manual = 1, name_is_auto = 0 WHERE id = ?")
            .bind(name)
            .bind(id)
            .execute(conn)
            .await?;
    }
    Ok(true)
}

pub async fn touch(conn: &mut SqliteConnection, id: i64) -> Result<()> {
    sqlx::query("UPDATE design SET updated_at = ? WHERE id = ?")
        .bind(now())
        .bind(id)
        .execute(conn)
        .await?;
    Ok(())
}

/// Deletes the given designs if they have no files left (metadata goes with them).
/// Returns the deleted ids.
pub async fn delete_if_empty(conn: &mut SqliteConnection, ids: &[i64]) -> Result<Vec<i64>> {
    let mut deleted = Vec::new();
    for &id in ids {
        let files: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM file WHERE design_id = ?")
            .bind(id)
            .fetch_one(&mut *conn)
            .await?;
        if files == 0 {
            sqlx::query("DELETE FROM design WHERE id = ?")
                .bind(id)
                .execute(&mut *conn)
                .await?;
            deleted.push(id);
        }
    }
    Ok(deleted)
}

/// Clears a manually chosen cover that no longer belongs to the design.
pub async fn fix_covers(conn: &mut SqliteConnection, ids: &[i64]) -> Result<()> {
    for &id in ids {
        sqlx::query(
            "UPDATE design SET cover_file_id = NULL WHERE id = ? AND cover_file_id IS NOT NULL
             AND NOT EXISTS (SELECT 1 FROM file WHERE file.id = design.cover_file_id AND file.design_id = design.id)",
        )
        .bind(id)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Copies user metadata from one design to another: tags, favorites, collection
/// membership, and text fields that are empty on the target.
pub async fn transfer_metadata(conn: &mut SqliteConnection, from: i64, to: i64) -> Result<()> {
    sqlx::query(
        "INSERT OR IGNORE INTO design_tag (design_id, tag_id, source) SELECT ?, tag_id, source FROM design_tag WHERE design_id = ?",
    )
    .bind(to)
    .bind(from)
    .execute(&mut *conn)
    .await?;
    // Manual wins when the tag exists on both sides.
    sqlx::query(
        "UPDATE design_tag SET source = 'manual' WHERE design_id = ? AND tag_id IN
         (SELECT tag_id FROM design_tag WHERE design_id = ? AND source = 'manual')",
    )
    .bind(to)
    .bind(from)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT OR IGNORE INTO design_tag_tombstone (design_id, tag, created_at)
         SELECT ?, tag, created_at FROM design_tag_tombstone WHERE design_id = ?",
    )
    .bind(to)
    .bind(from)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT OR IGNORE INTO favorite (user_id, design_id, created_at)
         SELECT user_id, ?, created_at FROM favorite WHERE design_id = ?",
    )
    .bind(to)
    .bind(from)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "INSERT OR IGNORE INTO collection_item (collection_id, design_id, position, added_at)
         SELECT collection_id, ?, position, added_at FROM collection_item WHERE design_id = ?",
    )
    .bind(to)
    .bind(from)
    .execute(&mut *conn)
    .await?;
    // Sending the project again from the external tool updates the merged design.
    sqlx::query("UPDATE design_source SET design_id = ? WHERE design_id = ?")
        .bind(to)
        .bind(from)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "UPDATE design SET
            description = CASE WHEN description = '' THEN (SELECT description FROM design WHERE id = ?1) ELSE description END,
            source = CASE WHEN source = '' THEN (SELECT source FROM design WHERE id = ?1) ELSE source END,
            license = CASE WHEN license = '' THEN (SELECT license FROM design WHERE id = ?1) ELSE license END
         WHERE id = ?2",
    )
    .bind(from)
    .bind(to)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Merges designs into `target`. All files of the result become manual assignments, so
/// neither rescans nor regrouping will pull them apart again. Returns affected design ids.
pub async fn merge(app: &App, ids: &[i64], target: i64) -> Result<Vec<i64>> {
    let mut tx = app.db.begin().await?;
    let exists: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM design WHERE id = ?")
        .bind(target)
        .fetch_one(&mut *tx)
        .await?;
    if exists == 0 {
        bail!("target design not found");
    }
    let mut affected = vec![target];
    for &id in ids.iter().filter(|&&id| id != target) {
        transfer_metadata(&mut tx, id, target).await?;
        sqlx::query("UPDATE file SET design_id = ? WHERE design_id = ?")
            .bind(target)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM design WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        affected.push(id);
    }
    sqlx::query("UPDATE file SET assignment = 'manual' WHERE design_id = ?")
        .bind(target)
        .execute(&mut *tx)
        .await?;
    touch(&mut tx, target).await?;
    tx.commit().await?;
    crate::folder_tags::sync(app, &affected).await?;
    app.search.index_designs(&affected).await?;
    Ok(affected)
}

/// Moves files out of a design into a new design (or one new design per file with
/// `each`). Moved files become manual assignments; tags are copied to the new designs.
/// Returns the new design ids.
pub async fn split(app: &App, design_id: i64, file_ids: &[i64], each: bool) -> Result<Vec<i64>> {
    let groups: Vec<Vec<i64>> = if each {
        file_ids.iter().map(|&f| vec![f]).collect()
    } else {
        vec![file_ids.to_vec()]
    };
    split_groups(app, design_id, &groups).await
}

/// Moves each group of files into a new design. When the groups cover all files of the
/// design, the first group stays in it (keeps id and metadata). Moved files become manual
/// assignments; tags are copied to the new designs. Returns the new design ids.
pub async fn split_groups(app: &App, design_id: i64, groups: &[Vec<i64>]) -> Result<Vec<i64>> {
    let mut tx = app.db.begin().await?;
    let mut seen: HashSet<i64> = HashSet::new();
    let mut resolved: Vec<Vec<(i64, String)>> = Vec::new();
    for group in groups.iter().filter(|g| !g.is_empty()) {
        let mut files = Vec::new();
        for &fid in group {
            if !seen.insert(fid) {
                bail!("file {fid} is in more than one group");
            }
            let row: Option<(i64, String)> =
                sqlx::query_as("SELECT id, rel_path FROM file WHERE id = ? AND design_id = ?")
                    .bind(fid)
                    .bind(design_id)
                    .fetch_optional(&mut *tx)
                    .await?;
            match row {
                Some(r) => files.push(r),
                None => bail!("file {fid} is not part of design {design_id}"),
            }
        }
        resolved.push(files);
    }
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM file WHERE design_id = ?")
        .bind(design_id)
        .fetch_one(&mut *tx)
        .await?;
    let all = seen.len() as i64 == total;
    if resolved.is_empty() || (all && resolved.len() < 2) {
        bail!("select some, but not all, files of the design");
    }
    // Covering everything: the first group stays in the original design.
    let moved = &resolved[usize::from(all)..];

    let mut created = Vec::new();
    for group in moved {
        let (_, file_name) = grouping::split_rel(&group[0].1);
        let new_id = create(&mut tx, grouping::stem(file_name)).await?;
        sqlx::query(
            "INSERT INTO design_tag (design_id, tag_id, source) SELECT ?, tag_id, source FROM design_tag WHERE design_id = ?",
        )
        .bind(new_id)
        .bind(design_id)
        .execute(&mut *tx)
        .await?;
        for (fid, _) in group {
            sqlx::query("UPDATE file SET design_id = ?, assignment = 'manual' WHERE id = ?")
                .bind(new_id)
                .bind(fid)
                .execute(&mut *tx)
                .await?;
        }
        created.push(new_id);
    }
    fix_covers(&mut tx, &[design_id]).await?;
    touch(&mut tx, design_id).await?;
    tx.commit().await?;
    let mut affected = created.clone();
    affected.push(design_id);
    crate::folder_tags::sync(app, &affected).await?;
    app.search.index_designs(&affected).await?;
    Ok(created)
}

/// A suggested group of files when splitting a design.
#[derive(Debug, serde::Serialize)]
pub struct SplitGroup {
    pub name: String,
    pub file_ids: Vec<i64>,
}

/// Splitting suggestion "by file name": files whose names name the same item (format words,
/// material thickness, case and separators ignored; FreeCAD exports with their document)
/// form one group, regardless of their subfolder. Largest groups first.
pub fn split_by_name(files: &[(i64, String)]) -> Vec<SplitGroup> {
    let mut groups: Vec<(String, SplitGroup)> = Vec::new();
    for (id, rel) in files {
        let (_, file) = grouping::split_rel(rel);
        let stem = grouping::stem(file);
        let base = grouping::cad_export_base(stem).unwrap_or(stem);
        let item = library::auto::item_name(base);
        let key = if item.is_empty() {
            grouping::normalize(base)
        } else {
            item
        };
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, g)) => g.file_ids.push(*id),
            None => groups.push((
                key,
                SplitGroup {
                    name: base.to_string(),
                    file_ids: vec![*id],
                },
            )),
        }
    }
    let mut out: Vec<SplitGroup> = groups.into_iter().map(|(_, g)| g).collect();
    out.sort_by(|a, b| {
        b.file_ids
            .len()
            .cmp(&a.file_ids.len())
            .then_with(|| natural_cmp(&a.name, &b.name))
    });
    out
}

/// Hands files back to automatic grouping: they lose their manual assignment and are
/// regrouped with their library's strategy. Returns the affected design ids.
pub async fn unpin(app: &App, design_id: i64, file_ids: &[i64]) -> Result<Vec<i64>> {
    let mut libs: Vec<i64> = Vec::new();
    for &fid in file_ids {
        let lib: Option<i64> = sqlx::query_scalar(
            "SELECT f.library_id FROM file f JOIN library l ON l.id = f.library_id
             WHERE f.id = ? AND f.design_id = ? AND l.kind = 'external'",
        )
        .bind(fid)
        .bind(design_id)
        .fetch_optional(&app.db)
        .await?;
        match lib {
            Some(l) if !libs.contains(&l) => libs.push(l),
            Some(_) => {}
            None => bail!("file {fid} is not an external file of design {design_id}"),
        }
    }
    for &fid in file_ids {
        sqlx::query("UPDATE file SET assignment = 'auto' WHERE id = ?")
            .bind(fid)
            .execute(&app.db)
            .await?;
    }
    let mut touched = vec![design_id];
    for id in libs {
        let lib = library::get(&app.db, id).await?;
        touched.extend(regroup_library(app, &lib).await?);
    }
    Ok(touched)
}

/// Deepest folder containing all given paths ("" = library root).
pub fn common_dir<'a>(paths: impl IntoIterator<Item = &'a str>) -> String {
    let mut common: Option<Vec<&str>> = None;
    for p in paths {
        let dir: Vec<&str> = grouping::split_rel(p)
            .0
            .split('/')
            .filter(|s| !s.is_empty())
            .collect();
        common = Some(match common {
            None => dir,
            Some(c) => c
                .iter()
                .zip(&dir)
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| *a)
                .collect(),
        });
    }
    common.unwrap_or_default().join("/")
}

/// Where a design's folder lies seen from another design's folder, within one folder of
/// distance (siblings included: project folders often lie next to their photo folder).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Relation {
    Same,
    Child,
    Parent,
    Sibling,
}

pub fn relation(base: &str, other: &str) -> Option<Relation> {
    if other == base {
        return Some(Relation::Same);
    }
    let parent = |d: &str| (!d.is_empty()).then(|| grouping::parent(d).to_string());
    if parent(other).as_deref() == Some(base) {
        return Some(Relation::Child);
    }
    let base_parent = parent(base)?;
    if other == base_parent {
        Some(Relation::Parent)
    } else if parent(other) == Some(base_parent) {
        Some(Relation::Sibling)
    } else {
        None
    }
}

/// Tree grouping depends on which folders contain files, so adding, moving or expiring a
/// file can change the group keys of other files. Regroups when any stored key is stale.
pub async fn regroup_if_stale(app: &App, lib: &Library) -> Result<Vec<i64>> {
    if lib.is_managed() {
        return Ok(Vec::new());
    }
    let strategies = library::folder_strategies(&app.db, lib).await?;
    if !strategies.uses_tree() {
        return Ok(Vec::new());
    }
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT rel_path, group_key FROM file WHERE library_id = ? AND assignment = 'auto'",
    )
    .bind(lib.id)
    .fetch_all(&app.db)
    .await?;
    let stale = rows
        .iter()
        .any(|(rel, key)| group_key(&strategies, rel, &lib.name).key != *key);
    if stale {
        regroup_library(app, lib).await
    } else {
        Ok(Vec::new())
    }
}

/// Re-applies the grouping strategy to all automatically assigned files of a library
/// (after a strategy change). Manual assignments are left untouched. Designs are reused
/// where possible so their metadata survives; designs emptied by regrouping hand their
/// metadata to the designs that received their files.
pub async fn regroup_library(app: &App, lib: &Library) -> Result<Vec<i64>> {
    if lib.is_managed() {
        return Ok(Vec::new());
    }
    let strategies = library::folder_strategies(&app.db, lib).await?;
    let mut tx = app.db.begin().await?;
    let rows: Vec<(i64, i64, String)> = sqlx::query_as(
        "SELECT id, design_id, rel_path FROM file WHERE library_id = ? AND assignment = 'auto' ORDER BY id",
    )
    .bind(lib.id)
    .fetch_all(&mut *tx)
    .await?;

    // new key → (derived name, [(file id, current design)])
    let mut clusters: BTreeMap<String, (String, Vec<(i64, i64)>)> = BTreeMap::new();
    for (fid, did, rel) in rows {
        let gk = group_key(&strategies, &rel, &lib.name);
        clusters
            .entry(gk.key)
            .or_insert_with(|| (gk.name, Vec::new()))
            .1
            .push((fid, did));
    }
    let mut ordered: Vec<_> = clusters.into_iter().collect();
    ordered.sort_by(|a, b| b.1.1.len().cmp(&a.1.1.len()).then(a.0.cmp(&b.0)));

    let mut claimed: HashSet<i64> = HashSet::new();
    let mut touched: HashSet<i64> = HashSet::new();
    // old design → targets that received its files
    let mut received: HashMap<i64, HashSet<i64>> = HashMap::new();

    for (key, (name, files)) in ordered {
        let mut counts: HashMap<i64, usize> = HashMap::new();
        for (_, did) in &files {
            *counts.entry(*did).or_default() += 1;
        }
        let mut candidates: Vec<(i64, usize)> = counts.into_iter().collect();
        candidates.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let target = match candidates.iter().find(|(d, _)| !claimed.contains(d)) {
            Some((d, _)) => *d,
            None => {
                let source = candidates[0].0;
                let id = create(&mut tx, &name).await?;
                transfer_metadata(&mut tx, source, id).await?;
                id
            }
        };
        claimed.insert(target);
        touched.insert(target);
        for (fid, did) in &files {
            sqlx::query("UPDATE file SET design_id = ?, group_key = ? WHERE id = ?")
                .bind(target)
                .bind(&key)
                .bind(fid)
                .execute(&mut *tx)
                .await?;
            if *did != target {
                touched.insert(*did);
                received.entry(*did).or_default().insert(target);
            }
        }
        sqlx::query(
            "UPDATE design SET default_name = ?1,
             name = CASE WHEN name_is_auto = 1 THEN ?1 ELSE name END WHERE id = ?2",
        )
        .bind(&name)
        .bind(target)
        .execute(&mut *tx)
        .await?;
    }

    // Hand metadata of emptied designs to their successors, then delete them.
    for (old, targets) in &received {
        let files: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM file WHERE design_id = ?")
            .bind(old)
            .fetch_one(&mut *tx)
            .await?;
        if files == 0 {
            for t in targets {
                transfer_metadata(&mut tx, *old, *t).await?;
            }
        }
    }
    let touched: Vec<i64> = touched.into_iter().collect();
    delete_if_empty(&mut tx, &touched).await?;
    fix_covers(&mut tx, &touched).await?;
    tx.commit().await?;
    crate::folder_tags::sync(app, &touched).await?;
    app.search.index_designs(&touched).await?;
    Ok(touched)
}

/// Order of the files of a design: construction files first (laser/vector, CAD, 3D,
/// machine code), then images, then documents and everything else; within a group by
/// path in natural order (`Opala 2.jpg` before `Opala 10.jpg`), then by id (stable).
pub fn file_order_key(category: &str) -> u8 {
    match category {
        "vector" => 0,
        "cad" => 1,
        "mesh" => 2,
        "machine_code" => 3,
        "image" => 4,
        "document" => 5,
        _ => 6,
    }
}

/// Natural, case-insensitive comparison: digit runs compare by value.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (m, n) = (take(&mut x), take(&mut y));
                let (mt, nt) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                let o = mt
                    .len()
                    .cmp(&nt.len())
                    .then(mt.cmp(nt))
                    .then(m.len().cmp(&n.len()));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

#[cfg(test)]
mod order_tests {
    use super::*;

    #[test]
    fn neighbour_relations() {
        assert_eq!(common_dir(["a/b/x.svg", "a/b/c/y.jpg"]), "a/b");
        assert_eq!(common_dir(["x.svg", "a/y.jpg"]), "");
        let r = |o| relation("Tiere/Fuchs", o);
        assert_eq!(r("Tiere/Fuchs"), Some(Relation::Same));
        assert_eq!(r("Tiere/Fuchs/Fotos"), Some(Relation::Child));
        assert_eq!(r("Tiere"), Some(Relation::Parent));
        assert_eq!(r("Tiere/Hase"), Some(Relation::Sibling));
        assert_eq!(r("Tiere/Fuchs/Fotos/alt"), None);
        assert_eq!(r("Tiere/Hase/Fotos"), None);
        assert_eq!(r(""), None);
        // At the library root there is no parent and no sibling.
        assert_eq!(relation("", "Fuchs"), Some(Relation::Child));
        assert_eq!(relation("", "Fuchs/Fotos"), None);
        assert_eq!(relation("Fuchs", ""), Some(Relation::Parent));
        assert_eq!(relation("Fuchs", "Hase"), Some(Relation::Sibling));
    }

    #[test]
    fn natural_order() {
        let mut v = vec![
            "Opala 10.jpg",
            "Opala 2.jpg",
            "opala 1.jpg",
            "Opala 002.jpg",
            "a/b",
        ];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            v,
            [
                "a/b",
                "opala 1.jpg",
                "Opala 2.jpg",
                "Opala 002.jpg",
                "Opala 10.jpg"
            ]
        );
    }
}
