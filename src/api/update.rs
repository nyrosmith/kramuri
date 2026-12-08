//! Update check and self-update (see `crate::update`).

use axum::Json;
use axum::extract::State;
use serde::Deserialize;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::update::{self, Status};

pub async fn get(State(app): State<AppState>) -> ApiResult<Json<Status>> {
    Ok(Json(update::status(&app).await?))
}

/// "Check now"; a failed check is part of the status, not an error of this request.
pub async fn check(State(app): State<AppState>) -> ApiResult<Json<Status>> {
    let app2 = app.clone();
    crate::state::detached(async move { update::check(&app2).await }).await?;
    Ok(Json(update::status(&app).await?))
}

#[derive(Deserialize)]
pub struct SetSettings {
    pub enabled: bool,
}

pub async fn set_settings(
    State(app): State<AppState>,
    Json(req): Json<SetSettings>,
) -> ApiResult<Json<Status>> {
    if update::enabled(&app).await?.1 {
        return Err(ApiError::Conflict(
            "set by the configuration (KRAMURI_UPDATE_CHECK)".into(),
        ));
    }
    update::set_enabled(&app, req.enabled).await?;
    Ok(Json(update::status(&app).await?))
}

/// Starts the self-update (Windows package only); progress via `GET /api/update`.
pub async fn install(State(app): State<AppState>) -> ApiResult<Json<Status>> {
    update::start_install(app.clone())
        .await
        .map_err(ApiError::Conflict)?;
    Ok(Json(update::status(&app).await?))
}
