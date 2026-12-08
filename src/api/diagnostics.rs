//! Diagnostics for bug reports: a ZIP with recent logs and the state of the instance
//! (versions, configuration without secrets, libraries, queues), and a sink for errors
//! of the web UI.

use std::io::Write;

use axum::Json;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::Response;
use serde::Deserialize;
use serde_json::{Value, json};
use zip::write::SimpleFileOptions;

use crate::error::ApiResult;
use crate::library;
use crate::state::{AppState, GIT_COMMIT, VERSION};

/// Newest log files first until this much is packed.
const MAX_LOG_BYTES: u64 = 20 * 1024 * 1024;

async fn state_json(app: &AppState) -> anyhow::Result<Value> {
    let cfg = &app.cfg;
    let dirs = app.dirs();
    let mut libraries = Vec::new();
    for lib in library::list(&app.db).await? {
        let stats = super::libraries::stats(app, lib.id).await?;
        libraries.push(json!({
            "name": lib.name,
            "kind": lib.kind,
            "root_path": lib.root_path,
            "status": lib.status,
            "init_phase": lib.init_phase,
            "grouping": lib.strategy(),
            "last_scan_at": lib.last_scan_at,
            "last_error": lib.last_error,
            "removing": library::removal_pending(&app.db, lib.id).await?,
            "inventory": app.indexer.progress(lib.id),
            "stats": stats,
        }));
    }
    let previews: Vec<(Option<String>, Option<String>, i64)> = sqlx::query_as(
        "SELECT status, reason, COUNT(*) FROM preview GROUP BY status, reason ORDER BY 3 DESC",
    )
    .fetch_all(&app.db)
    .await?;
    let types: Vec<(String, i64)> =
        sqlx::query_as("SELECT file_type, COUNT(*) FROM file GROUP BY file_type ORDER BY 2 DESC")
            .fetch_all(&app.db)
            .await?;
    let designs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM design")
        .fetch_one(&app.db)
        .await?;
    let password_set = crate::auth::password_hash(app).await?.is_some();
    Ok(json!({
        "version": VERSION,
        "commit": GIT_COMMIT,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "created_at": crate::db::now(),
        "config": {
            "data_dir": cfg.data_dir,
            "preview_dir": dirs.previews,
            "upload_dir": dirs.uploads,
            "bind": cfg.bind,
            "password_set": password_set,
            "rescan_interval_secs": cfg.rescan_interval_secs,
            "watch_debounce_ms": cfg.watch_debounce_ms,
            "job_concurrency": cfg.job_concurrency,
            "job_timeout_secs": cfg.job_timeout_secs,
            "job_max_file_size": cfg.job_max_file_size,
            "job_subprocess": cfg.job_subprocess,
        },
        "indexer": {
            "lock_holder": app.indexer.lock_holder().map(|(h, s)| json!({ "what": h, "seconds": s })),
        },
        "designs": designs,
        "file_types": types,
        "previews": previews,
        "libraries": libraries,
    }))
}

/// `kramuri-diagnose-<version>.zip`: `state.json` plus the newest log files.
pub async fn download(State(app): State<AppState>) -> ApiResult<Response> {
    let state = serde_json::to_vec_pretty(&state_json(&app).await?).map_err(anyhow::Error::from)?;
    let log_dir = app.cfg.log_dir();
    let zip = tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<u8>> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = SimpleFileOptions::default();
        w.start_file("state.json", opts)?;
        w.write_all(&state)?;
        let mut logs: Vec<(std::time::SystemTime, std::path::PathBuf, u64)> =
            std::fs::read_dir(&log_dir)
                .map(|rd| {
                    rd.flatten()
                        .filter_map(|e| {
                            let m = e.metadata().ok()?;
                            let modified = m.modified().ok()?;
                            m.is_file().then(|| (modified, e.path(), m.len()))
                        })
                        .collect()
                })
                .unwrap_or_default();
        logs.sort_by_key(|l| std::cmp::Reverse(l.0));
        let mut total = 0;
        for (_, path, len) in logs {
            if total + len > MAX_LOG_BYTES && total > 0 {
                break;
            }
            total += len;
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            w.start_file(format!("logs/{name}"), opts)?;
            w.write_all(&std::fs::read(&path)?)?;
        }
        Ok(w.finish()?.into_inner())
    })
    .await
    .map_err(anyhow::Error::from)??;
    let mut resp = Response::new(Body::from(zip));
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    h.insert(
        header::CONTENT_DISPOSITION,
        super::files::content_disposition(&format!("kramuri-diagnose-{VERSION}.zip")),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

#[derive(Deserialize)]
pub struct ClientError {
    pub message: String,
    pub stack: Option<String>,
    pub url: Option<String>,
}

fn cut(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// Errors of the web UI end up in the server log (the browser console is out of reach
/// for a tester).
pub async fn client_error(Json(e): Json<ClientError>) -> Json<Value> {
    tracing::warn!(
        target: "kramuri::client",
        "{} ({}){}",
        cut(&e.message, 500),
        cut(e.url.as_deref().unwrap_or("?"), 200),
        e.stack
            .as_deref()
            .map(|s| format!("\n{}", cut(s, 2000)))
            .unwrap_or_default()
    );
    Json(json!({}))
}
