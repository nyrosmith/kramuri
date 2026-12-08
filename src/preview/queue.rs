//! Preview/metadata queue. The queue is the `preview` table itself (`status = 'pending'`),
//! which makes it persistent and resumable. Designs visible in the UI are served first.

use anyhow::Result;
use tokio::task::JoinSet;

use super::job::{self, JobPreview};
use crate::library;
use crate::state::{App, AppState};

#[derive(Debug, sqlx::FromRow)]
struct Job {
    file_id: i64,
    design_id: i64,
    rel_path: String,
    size: i64,
    file_type: String,
    root_path: String,
    origin: Option<String>,
}

/// Processes up to `job_concurrency` pending jobs in parallel. With `visible_only`, only
/// jobs of designs currently shown in the UI. Returns whether anything was processed.
pub async fn process_next(app: &AppState, visible_only: bool) -> Result<bool> {
    let limit = app.cfg.job_concurrency as i64;
    let base =
        "SELECT p.file_id, f.design_id, f.rel_path, f.size, f.file_type, l.root_path, p.origin
         FROM preview p JOIN file f ON f.id = p.file_id JOIN library l ON l.id = f.library_id
         WHERE p.status = 'pending' AND f.status = 'present' AND l.status = 'online'";
    let jobs: Vec<Job> = if visible_only {
        let visible = app.indexer.visible();
        if visible.is_empty() {
            return Ok(false);
        }
        sqlx::query_as(&format!(
            "{base} AND f.design_id IN (SELECT value FROM json_each(?)) ORDER BY f.id LIMIT ?"
        ))
        .bind(serde_json::to_string(&visible)?)
        .bind(limit)
        .fetch_all(&app.db)
        .await?
    } else {
        sqlx::query_as(&format!("{base} ORDER BY f.id LIMIT ?"))
            .bind(limit)
            .fetch_all(&app.db)
            .await?
    };
    if jobs.is_empty() {
        return Ok(false);
    }
    let mut set = JoinSet::new();
    for j in jobs {
        let app = app.clone();
        set.spawn(async move {
            let id = j.file_id;
            if let Err(e) = process_job(&app, j).await {
                tracing::error!("preview job for file {id} failed: {e:#}");
                let _ = set_status(&app, id, "failed", Some(&format!("{e:#}")), None).await;
            }
        });
    }
    while set.join_next().await.is_some() {}
    Ok(true)
}

async fn process_job(app: &App, j: Job) -> Result<()> {
    let root = std::path::PathBuf::from(&j.root_path);
    let path = match library::resolve_within(&root, &j.rel_path)
        .ok_or_else(|| anyhow::anyhow!("unsafe path"))
        .and_then(|p| library::ensure_inside(&root, &p))
    {
        Ok(p) => p,
        Err(e) => return set_status(app, j.file_id, "failed", Some(&format!("{e:#}")), None).await,
    };
    if crate::handlers::handler_for(&j.file_type).is_none() {
        return set_status(app, j.file_id, "unsupported", Some("no_handler"), None).await;
    }
    if j.size as u64 > app.cfg.job_max_file_size {
        let reason = format!(
            "file too large ({} bytes, limit {})",
            j.size, app.cfg.job_max_file_size
        );
        return set_status(app, j.file_id, "failed", Some(&reason), None).await;
    }

    let result = job::run_with_timeout(&app.cfg, &j.file_type, path).await;
    sqlx::query("UPDATE file SET metadata = ?, search_text = ? WHERE id = ?")
        .bind(result.metadata.to_string())
        .bind(&result.search_text)
        .bind(j.file_id)
        .execute(&app.db)
        .await?;
    match result.preview {
        JobPreview::Ready => {
            let webp = result.webp.unwrap_or_default();
            let preview_dir = app.preview_dir();
            let file_id = j.file_id;
            let rel =
                tokio::task::spawn_blocking(move || super::store(&preview_dir, file_id, &webp))
                    .await??;
            set_status(app, j.file_id, "ready", None, Some((&rel, "server"))).await?;
        }
        // Keep an existing browser-rendered preview when the server still has none.
        JobPreview::None(reason) if reason == "client" && j.origin.as_deref() == Some("client") => {
            sqlx::query("UPDATE preview SET status = 'ready', reason = NULL WHERE file_id = ?")
                .bind(j.file_id)
                .execute(&app.db)
                .await?;
        }
        JobPreview::None(reason) => {
            set_status(app, j.file_id, "unsupported", Some(&reason), None).await?;
        }
        JobPreview::Failed(reason) => {
            tracing::warn!(
                "preview for file {} ({}) failed: {reason}",
                j.file_id,
                j.rel_path
            );
            set_status(app, j.file_id, "failed", Some(&reason), None).await?;
        }
    }
    app.search.index_designs(&[j.design_id]).await?;
    Ok(())
}

async fn set_status(
    app: &App,
    file_id: i64,
    status: &str,
    reason: Option<&str>,
    stored: Option<(&str, &str)>,
) -> Result<()> {
    let (path, origin) = match stored {
        Some((p, o)) => (Some(p), Some(o)),
        None => (None, None),
    };
    if stored.is_none() {
        remove_cached(app, file_id).await?;
    }
    sqlx::query(
        "UPDATE preview SET status = ?, reason = ?, path = ?, origin = ?, updated_at = ? WHERE file_id = ?",
    )
    .bind(status)
    .bind(reason)
    .bind(path)
    .bind(origin)
    .bind(crate::db::now())
    .bind(file_id)
    .execute(&app.db)
    .await?;
    Ok(())
}

async fn remove_cached(app: &App, file_id: i64) -> Result<()> {
    let path: Option<Option<String>> =
        sqlx::query_scalar("SELECT path FROM preview WHERE file_id = ?")
            .bind(file_id)
            .fetch_optional(&app.db)
            .await?;
    if let Some(Some(p)) = path {
        let _ = std::fs::remove_file(app.preview_dir().join(p));
    }
    Ok(())
}

/// Marks previews as pending again (after a handler update). `scope` selects the files.
pub async fn reprocess(app: &App, scope: Scope) -> Result<u64> {
    let (filter, id) = match scope {
        Scope::File(id) => ("f.id = ?1", id),
        Scope::Library(id) => ("f.library_id = ?1", id),
        Scope::All => ("?1 IS NOT NULL", 0),
    };
    let n = sqlx::query(&format!(
        "UPDATE preview SET status = 'pending', reason = NULL, updated_at = ?2
         WHERE file_id IN (SELECT f.id FROM file f WHERE {filter})"
    ))
    .bind(id)
    .bind(crate::db::now())
    .execute(&app.db)
    .await?
    .rows_affected();
    sqlx::query(
        "UPDATE library SET init_phase = 'processing' WHERE init_phase = 'ready' AND EXISTS (
            SELECT 1 FROM file f JOIN preview p ON p.file_id = f.id
            WHERE f.library_id = library.id AND p.status = 'pending')",
    )
    .execute(&app.db)
    .await?;
    app.indexer.wake();
    Ok(n)
}

pub enum Scope {
    File(i64),
    Library(i64),
    All,
}
