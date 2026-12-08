//! Manual re-linking of missing files (C5): for cases the automatic move detection cannot
//! resolve (renamed *and* edited, ambiguous duplicates, moved while a library was offline).

use std::collections::HashSet;

use anyhow::{Result, bail};
use serde::Serialize;

use crate::design;
use crate::library::grouping::{self, split_rel};
use crate::search::fuzzy::levenshtein;
use crate::state::App;

#[derive(Debug, Serialize)]
pub struct Candidate {
    pub file_id: i64,
    pub design_id: i64,
    pub design_name: String,
    pub library_name: String,
    pub rel_path: String,
    pub size: i64,
    pub file_type: String,
    pub has_preview: bool,
    pub score: f64,
    /// Why it is suggested: `hash`, `name`, `folder`, `near_folder`, `type`, `size`, `time`.
    pub reasons: Vec<&'static str>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    design_id: i64,
    design_name: String,
    library_name: String,
    rel_path: String,
    size: i64,
    hash: Option<String>,
    file_type: String,
    created_at: i64,
    preview_status: Option<String>,
}

#[derive(sqlx::FromRow)]
struct MissingRow {
    rel_path: String,
    size: i64,
    hash: Option<String>,
    file_type: String,
    missing_since: Option<i64>,
}

fn parent(dir: &str) -> &str {
    dir.rsplit_once('/').map(|(p, _)| p).unwrap_or("")
}

/// Candidates for a missing file, most plausible first. Without a query: files that
/// appeared since the file went missing, plus any file with the same content. With a
/// query: free search over paths.
pub async fn candidates(app: &App, missing_id: i64, query: Option<&str>) -> Result<Vec<Candidate>> {
    let m: MissingRow = sqlx::query_as(
        "SELECT rel_path, size, hash, file_type, missing_since FROM file WHERE id = ? AND status = 'missing'",
    )
    .bind(missing_id)
    .fetch_optional(&app.db)
    .await?
    .ok_or_else(|| anyhow::anyhow!("file is not missing"))?;
    let since = m.missing_since.unwrap_or(0);
    let q = query
        .map(|q| q.trim().to_lowercase())
        .filter(|q| !q.is_empty());
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT f.id, f.design_id, d.name AS design_name, l.name AS library_name, f.rel_path, f.size, f.hash,
                f.file_type, f.created_at, p.status AS preview_status
         FROM file f JOIN design d ON d.id = f.design_id JOIN library l ON l.id = f.library_id
         LEFT JOIN preview p ON p.file_id = f.id
         WHERE f.status = 'present' AND f.id != ?1
           AND (?2 IS NOT NULL OR f.created_at >= ?3 - 60 OR (f.hash IS NOT NULL AND f.hash = ?4))
         ORDER BY f.created_at DESC LIMIT 5000",
    )
    .bind(missing_id)
    .bind(&q)
    .bind(since)
    .bind(&m.hash)
    .fetch_all(&app.db)
    .await?;

    let (m_dir, m_file) = split_rel(&m.rel_path);
    let m_stem = grouping::normalize(grouping::stem(m_file));
    let mut out: Vec<Candidate> = Vec::new();
    for r in rows {
        if let Some(q) = &q
            && !r.rel_path.to_lowercase().contains(q.as_str())
        {
            continue;
        }
        let mut score = 0.0;
        let mut reasons = Vec::new();
        if m.hash.is_some() && r.hash == m.hash {
            score += 100.0;
            reasons.push("hash");
        }
        let (dir, file) = split_rel(&r.rel_path);
        let stem = grouping::normalize(grouping::stem(file));
        let longest = m_stem.chars().count().max(stem.chars().count()).max(1) as f64;
        let similarity = 1.0 - f64::from(levenshtein(&m_stem, &stem)) / longest;
        let shared_prefix = m_stem
            .chars()
            .zip(stem.chars())
            .take_while(|(a, b)| a == b)
            .count();
        let name_score = similarity.max(if shared_prefix >= 4 { 0.6 } else { 0.0 });
        if name_score >= 0.5 {
            score += 40.0 * name_score;
            reasons.push("name");
        }
        if dir == m_dir {
            score += 15.0;
            reasons.push("folder");
        } else if parent(dir) == parent(m_dir) || parent(dir) == m_dir || dir == parent(m_dir) {
            score += 8.0;
            reasons.push("near_folder");
        }
        if r.file_type == m.file_type {
            score += 10.0;
            reasons.push("type");
        }
        let ratio = (r.size.min(m.size) as f64) / (r.size.max(m.size).max(1) as f64);
        score += 10.0 * ratio;
        if ratio >= 0.8 {
            reasons.push("size");
        }
        if r.created_at >= since {
            score += 5.0;
            reasons.push("time");
        }
        out.push(Candidate {
            file_id: r.id,
            design_id: r.design_id,
            design_name: r.design_name,
            library_name: r.library_name,
            rel_path: r.rel_path,
            size: r.size,
            file_type: r.file_type,
            has_preview: r.preview_status.as_deref() == Some("ready"),
            score: (score * 10.0).round() / 10.0,
            reasons,
        });
    }
    out.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(a.rel_path.cmp(&b.rel_path))
    });
    out.truncate(20);
    Ok(out)
}

/// The chosen file takes the place of the missing one: the missing row (id, design,
/// cover references) is kept and gets the chosen file's location and content data; the
/// chosen file's own row disappears. If the chosen file formed a design of its own, that
/// design's metadata is merged in and the empty design removed. The result is a manual
/// assignment. Returns the design id.
pub async fn relink(app: &App, missing_id: i64, chosen_id: i64) -> Result<i64> {
    let _guard = app.indexer.lock_scans("relink").await;
    let mut tx = app.db.begin().await?;
    let (target_design, status): (i64, String) =
        sqlx::query_as("SELECT design_id, status FROM file WHERE id = ?")
            .bind(missing_id)
            .fetch_one(&mut *tx)
            .await?;
    if status != "missing" {
        bail!("file is not missing");
    }
    #[derive(sqlx::FromRow)]
    struct Chosen {
        design_id: i64,
        library_id: i64,
        rel_path: String,
        size: i64,
        mtime: i64,
        hash: Option<String>,
        file_type: String,
        category: String,
        metadata: String,
        search_text: String,
        group_key: String,
        status: String,
    }
    let c: Chosen = sqlx::query_as(
        "SELECT design_id, library_id, rel_path, size, mtime, hash, file_type, category, metadata, search_text,
                group_key, status FROM file WHERE id = ?",
    )
    .bind(chosen_id)
    .fetch_one(&mut *tx)
    .await?;
    if c.status != "present" || chosen_id == missing_id {
        bail!("choose a present file");
    }
    let old_preview: Option<Option<String>> =
        sqlx::query_scalar("SELECT path FROM preview WHERE file_id = ?")
            .bind(chosen_id)
            .fetch_optional(&mut *tx)
            .await?;
    sqlx::query("DELETE FROM file WHERE id = ?")
        .bind(chosen_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE file SET library_id = ?, rel_path = ?, size = ?, mtime = ?, hash = ?, file_type = ?, category = ?,
            metadata = ?, search_text = ?, group_key = ?, status = 'present', missing_since = NULL, error = NULL,
            assignment = 'manual'
         WHERE id = ?",
    )
    .bind(c.library_id)
    .bind(&c.rel_path)
    .bind(c.size)
    .bind(c.mtime)
    .bind(&c.hash)
    .bind(&c.file_type)
    .bind(&c.category)
    .bind(&c.metadata)
    .bind(&c.search_text)
    .bind(&c.group_key)
    .bind(missing_id)
    .execute(&mut *tx)
    .await?;
    crate::indexer::scan::requeue_preview(&mut tx, missing_id).await?;

    let mut touched: HashSet<i64> = [target_design, c.design_id].into();
    if c.design_id != target_design {
        let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM file WHERE design_id = ?")
            .bind(c.design_id)
            .fetch_one(&mut *tx)
            .await?;
        if left == 0 {
            // The chosen file was a design of its own: tags, favorites and collections
            // move over, the empty design goes.
            design::transfer_metadata(&mut tx, c.design_id, target_design).await?;
            sqlx::query("DELETE FROM design WHERE id = ?")
                .bind(c.design_id)
                .execute(&mut *tx)
                .await?;
        }
    }
    let ids: Vec<i64> = touched.drain().collect();
    design::fix_covers(&mut tx, &ids).await?;
    design::touch(&mut tx, target_design).await?;
    tx.commit().await?;
    if let Some(Some(p)) = old_preview {
        let _ = std::fs::remove_file(app.preview_dir().join(p));
    }
    crate::folder_tags::sync(app, &ids).await?;
    app.search.index_designs(&ids).await?;
    app.indexer.wake();
    Ok(target_design)
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct MissingFile {
    pub file_id: i64,
    pub rel_path: String,
    pub library_name: String,
    pub design_id: i64,
    pub design_name: String,
    pub missing_since: Option<i64>,
    pub file_type: String,
    /// All files of the design (to tell whether forgetting the missing ones empties it).
    pub design_files: i64,
}

pub async fn missing_files(app: &App) -> Result<Vec<MissingFile>> {
    Ok(sqlx::query_as(
        "SELECT f.id AS file_id, f.rel_path, l.name AS library_name, f.design_id, d.name AS design_name,
                f.missing_since, f.file_type,
                (SELECT COUNT(*) FROM file o WHERE o.design_id = f.design_id) AS design_files
         FROM file f JOIN library l ON l.id = f.library_id JOIN design d ON d.id = f.design_id
         WHERE f.status = 'missing' ORDER BY f.missing_since DESC, f.rel_path LIMIT 2000",
    )
    .fetch_all(&app.db)
    .await?)
}

#[derive(Debug, Serialize)]
pub struct Forgotten {
    pub files: usize,
    /// Designs that had only these files: removed with their tags and description.
    pub designs_deleted: usize,
}

/// Removes missing files from the index now instead of after the retention period (the
/// files are gone already; nothing on disk is touched). Files that came back meanwhile
/// are left alone. Designs left without files are deleted.
pub async fn forget_missing(app: &App, file_ids: &[i64]) -> Result<Forgotten> {
    let _guard = app.indexer.lock_scans("remove missing files").await;
    let mut rows: Vec<(i64, i64)> = Vec::new();
    for chunk in file_ids.chunks(500) {
        let list = chunk.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql =
            format!("SELECT id, design_id FROM file WHERE status = 'missing' AND id IN ({list})");
        let mut q = sqlx::query_as::<_, (i64, i64)>(&sql);
        for id in chunk {
            q = q.bind(id);
        }
        rows.extend(q.fetch_all(&app.db).await?);
    }
    let ids: Vec<i64> = rows.iter().map(|r| r.0).collect();
    let mut designs: Vec<i64> = rows.iter().map(|r| r.1).collect();
    designs.sort_unstable();
    designs.dedup();
    crate::indexer::scan::remove_files(app, &ids).await?;
    let mut tx = app.db.begin().await?;
    let before: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM design")
        .fetch_one(&mut *tx)
        .await?;
    crate::design::delete_if_empty(&mut tx, &designs).await?;
    crate::design::fix_covers(&mut tx, &designs).await?;
    let after: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM design")
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    for chunk in designs.chunks(500) {
        app.search.index_designs(chunk).await?;
    }
    tracing::info!("removed {} missing files from the index", ids.len());
    Ok(Forgotten {
        files: ids.len(),
        designs_deleted: (before - after).max(0) as usize,
    })
}
