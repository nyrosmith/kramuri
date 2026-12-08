use axum::Json;
use axum::extract::{Path, Query, State};
use serde::Deserialize;
use serde_json::json;

use crate::error::{ApiError, ApiResult};
use crate::relink;
use crate::state::AppState;

pub async fn missing(State(app): State<AppState>) -> ApiResult<Json<Vec<relink::MissingFile>>> {
    Ok(Json(relink::missing_files(&app).await?))
}

#[derive(Deserialize)]
pub struct CandidateQuery {
    pub q: Option<String>,
}

pub async fn candidates(
    State(app): State<AppState>,
    Path(id): Path<i64>,
    Query(p): Query<CandidateQuery>,
) -> ApiResult<Json<Vec<relink::Candidate>>> {
    relink::candidates(&app, id, p.q.as_deref())
        .await
        .map(Json)
        .map_err(|e| ApiError::bad_request(e.to_string()))
}

#[derive(Deserialize)]
pub struct Relink {
    pub file_id: i64,
}

pub async fn relink(
    State(app): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<Relink>,
) -> ApiResult<Json<serde_json::Value>> {
    let app2 = app.clone();
    let chosen = req.file_id;
    let design = crate::state::detached(async move { relink::relink(&app2, id, chosen).await })
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(json!({ "design_id": design })))
}

#[derive(Deserialize)]
pub struct Forget {
    pub file_ids: Vec<i64>,
}

/// "Remove from Kramuri" on the missing files page.
pub async fn forget(
    State(app): State<AppState>,
    Json(req): Json<Forget>,
) -> ApiResult<Json<relink::Forgotten>> {
    let app2 = app.clone();
    Ok(Json(
        crate::state::detached(async move { relink::forget_missing(&app2, &req.file_ids).await })
            .await?,
    ))
}
