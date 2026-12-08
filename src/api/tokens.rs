//! Management of API tokens for external tools (behind the normal session guard).

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::auth;
use crate::db::now;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

#[derive(Serialize, sqlx::FromRow)]
pub struct ApiToken {
    pub id: i64,
    pub name: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

pub async fn list(State(app): State<AppState>) -> ApiResult<Json<Vec<ApiToken>>> {
    Ok(Json(
        sqlx::query_as(
            "SELECT id, name, created_at, last_used_at FROM api_token ORDER BY created_at, id",
        )
        .fetch_all(&app.db)
        .await?,
    ))
}

#[derive(Deserialize)]
pub struct Create {
    pub name: String,
}

/// Returns the token itself only here, once.
pub async fn create(
    State(app): State<AppState>,
    Json(req): Json<Create>,
) -> ApiResult<Json<Value>> {
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::bad_request("name must have 1-100 characters"));
    }
    let token = auth::new_api_token();
    let id = sqlx::query("INSERT INTO api_token (name, token_hash, created_at) VALUES (?, ?, ?)")
        .bind(name)
        .bind(auth::token_hash(&token))
        .bind(now())
        .execute(&app.db)
        .await?
        .last_insert_rowid();
    Ok(Json(json!({ "id": id, "name": name, "token": token })))
}

pub async fn revoke(State(app): State<AppState>, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    let n = sqlx::query("DELETE FROM api_token WHERE id = ?")
        .bind(id)
        .execute(&app.db)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}
