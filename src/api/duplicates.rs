use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use serde::Deserialize;

use crate::duplicates;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct OverviewQuery {
    #[serde(default)]
    pub ignored: bool,
    pub design: Option<i64>,
}

pub async fn overview(
    State(app): State<AppState>,
    Query(q): Query<OverviewQuery>,
) -> ApiResult<Json<duplicates::Overview>> {
    Ok(Json(duplicates::overview(&app, q.ignored, q.design).await?))
}

#[derive(Deserialize)]
pub struct Hashes {
    pub hashes: Vec<String>,
}

pub async fn ignore(State(app): State<AppState>, Json(req): Json<Hashes>) -> ApiResult<StatusCode> {
    duplicates::ignore(&app, &req.hashes).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn unignore(
    State(app): State<AppState>,
    Json(req): Json<Hashes>,
) -> ApiResult<StatusCode> {
    duplicates::unignore(&app, &req.hashes).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct RemoveRequest {
    pub file_ids: Vec<i64>,
}

pub async fn remove(
    State(app): State<AppState>,
    Json(req): Json<RemoveRequest>,
) -> ApiResult<Json<duplicates::Removed>> {
    if req.file_ids.is_empty() {
        return Err(ApiError::bad_request("no files given"));
    }
    let app2 = app.clone();
    crate::state::detached(async move { duplicates::remove_copies(&app2, &req.file_ids).await })
        .await
        .map(Json)
        .map_err(|e| ApiError::bad_request(e.to_string()))
}
