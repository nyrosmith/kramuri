use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use crate::error::{ApiError, ApiResult};
use crate::handlers;
use crate::preview::queue::{self, Scope};
use crate::state::AppState;

/// Serves the cached WebP preview of a file (server-generated or validated client render).
pub async fn get(
    State(app): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let row: Option<(String, Option<String>, i64)> =
        sqlx::query_as("SELECT status, path, updated_at FROM preview WHERE file_id = ?")
            .bind(id)
            .fetch_optional(&app.db)
            .await?;
    let Some((status, Some(rel), updated)) = row else {
        return Err(ApiError::NotFound);
    };
    if status != "ready" {
        return Err(ApiError::NotFound);
    }
    let path = app.preview_dir().join(rel);
    let Ok(meta) = tokio::fs::metadata(&path).await else {
        // Lost (folder switched while a job was writing, or deleted by hand): generate
        // it again.
        sqlx::query(
            "UPDATE preview SET status = 'pending', reason = NULL, path = NULL
             WHERE file_id = ? AND origin IS NOT 'client'",
        )
        .bind(id)
        .execute(&app.db)
        .await?;
        app.indexer.wake();
        return Err(ApiError::NotFound);
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    // Identifies the exact cached image, even if a reused file id was re-processed
    // within the same second.
    let etag = format!("\"{id}-{updated}-{}-{modified}\"", meta.len());
    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        == Some(etag.as_str())
    {
        return Ok(StatusCode::NOT_MODIFIED.into_response());
    }
    let data = tokio::fs::read(path)
        .await
        .map_err(|_| ApiError::NotFound)?;
    let mut resp = Response::new(Body::from(data));
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/webp"));
    // Always revalidated (cheap 304 via ETag): file ids can be reused after deletions,
    // so a cached image must never be shown without asking.
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    h.insert(
        header::ETAG,
        HeaderValue::from_str(&etag).map_err(anyhow::Error::from)?,
    );
    Ok(resp)
}

/// Accepts a PNG rendered by the browser (STL/3MF without thumbnail). It is validated
/// (format, dimensions, size) and re-encoded before it is cached.
pub async fn upload_client(
    State(app): State<AppState>,
    Path(id): Path<i64>,
    body: Bytes,
) -> ApiResult<Json<serde_json::Value>> {
    let row: Option<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT f.file_type, p.status, p.origin FROM file f JOIN preview p ON p.file_id = f.id WHERE f.id = ?",
    )
    .bind(id)
    .fetch_optional(&app.db)
    .await?;
    let Some((file_type, status, origin)) = row else {
        return Err(ApiError::NotFound);
    };
    if !handlers::client_renderable(&file_type) {
        return Err(ApiError::bad_request(
            "file type does not accept client previews",
        ));
    }
    if status == "ready" && origin.as_deref() == Some("server") {
        return Err(ApiError::Conflict(
            "file already has a server preview".into(),
        ));
    }
    if body.len() as u64 > app.cfg.client_preview_max_bytes {
        return Err(ApiError::PayloadTooLarge);
    }
    let (max_bytes, max_dim, size) = (
        app.cfg.client_preview_max_bytes,
        app.cfg.client_preview_max_dimension,
        app.cfg.preview_size,
    );
    let webp = tokio::task::spawn_blocking(move || {
        crate::preview::validate_client_preview(&body, max_bytes, max_dim, size)
    })
    .await
    .map_err(anyhow::Error::from)?
    .map_err(|e| ApiError::bad_request(format!("invalid preview: {e:#}")))?;
    let dir = app.preview_dir();
    let rel = tokio::task::spawn_blocking(move || crate::preview::store(&dir, id, &webp))
        .await
        .map_err(anyhow::Error::from)??;
    sqlx::query(
        "UPDATE preview SET status = 'ready', reason = NULL, path = ?, origin = 'client', updated_at = ? WHERE file_id = ?",
    )
    .bind(rel)
    .bind(crate::db::now())
    .bind(id)
    .execute(&app.db)
    .await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn reprocess_file(
    State(app): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let n = queue::reprocess(&app, Scope::File(id)).await?;
    Ok(Json(json!({ "queued": n })))
}

pub async fn reprocess_library(
    State(app): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    crate::library::get(&app.db, id).await?;
    let n = queue::reprocess(&app, Scope::Library(id)).await?;
    Ok(Json(json!({ "queued": n })))
}

pub async fn reprocess_all(State(app): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let n = queue::reprocess(&app, Scope::All).await?;
    Ok(Json(json!({ "queued": n })))
}

#[derive(Deserialize)]
pub struct Visible {
    pub design_ids: Vec<i64>,
}

/// The UI reports which designs are on screen; their previews jump the queue.
pub async fn set_visible(State(app): State<AppState>, Json(v): Json<Visible>) -> StatusCode {
    let mut ids = v.design_ids;
    ids.truncate(500);
    app.indexer.set_visible(ids);
    StatusCode::NO_CONTENT
}
