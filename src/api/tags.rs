use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use serde_json::json;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::tags;

pub async fn list(State(app): State<AppState>) -> ApiResult<Json<Vec<tags::TagCount>>> {
    Ok(Json(tags::list(&app).await?))
}

#[derive(Deserialize)]
pub struct Apply {
    pub design_ids: Vec<i64>,
    #[serde(default)]
    pub add: Vec<String>,
    #[serde(default)]
    pub remove: Vec<String>,
}

/// Adds/removes tags on one or many designs (multi-selection).
pub async fn apply(
    State(app): State<AppState>,
    Json(req): Json<Apply>,
) -> ApiResult<Json<serde_json::Value>> {
    if req.design_ids.is_empty() {
        return Err(ApiError::bad_request("no designs selected"));
    }
    tags::apply(&app, &req.design_ids, &req.add, &req.remove)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct Rename {
    pub from: String,
    pub to: String,
}

pub async fn rename(
    State(app): State<AppState>,
    Json(req): Json<Rename>,
) -> ApiResult<Json<serde_json::Value>> {
    tags::rename(&app, &req.from, &req.to)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct Merge {
    pub sources: Vec<String>,
    pub into: String,
}

pub async fn merge(
    State(app): State<AppState>,
    Json(req): Json<Merge>,
) -> ApiResult<Json<serde_json::Value>> {
    tags::merge(&app, &req.sources, &req.into)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(json!({ "ok": true })))
}
