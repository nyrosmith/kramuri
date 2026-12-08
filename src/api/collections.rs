//! Collections: user-curated, manually ordered lists of designs (global, not bound to a
//! category — "collection within a category" is collection + category filter).

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};

use crate::db::now;
use crate::error::{ApiError, ApiResult};
use crate::preview::cover;
use crate::search::engine::USER_ID;
use crate::state::AppState;

#[derive(Serialize, sqlx::FromRow)]
pub struct CollectionDto {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub cover_design_id: Option<i64>,
    #[sqlx(skip)]
    pub cover_file_id: Option<i64>,
    pub item_count: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

const SELECT: &str =
    "SELECT c.id, c.name, c.description, c.cover_design_id, c.created_at, c.updated_at,
    (SELECT COUNT(*) FROM collection_item ci WHERE ci.collection_id = c.id) AS item_count
    FROM collection c";

/// Cover: the chosen design's cover, else the first design (manual order) with a cover.
async fn with_cover(app: &AppState, mut c: CollectionDto) -> ApiResult<CollectionDto> {
    let mut ids: Vec<i64> = sqlx::query_scalar(
        "SELECT design_id FROM collection_item WHERE collection_id = ? ORDER BY position, added_at LIMIT 12",
    )
    .bind(c.id)
    .fetch_all(&app.db)
    .await?;
    if let Some(d) = c.cover_design_id {
        ids.insert(0, d);
    }
    let visuals = cover::visuals(&app.db, &ids).await?;
    c.cover_file_id = ids
        .iter()
        .find_map(|id| visuals.get(id).and_then(|v| v.cover_file_id));
    Ok(c)
}

pub async fn list(State(app): State<AppState>) -> ApiResult<Json<Vec<CollectionDto>>> {
    let rows: Vec<CollectionDto> = sqlx::query_as(&format!(
        "{SELECT} WHERE c.user_id = ? ORDER BY c.name COLLATE NOCASE"
    ))
    .bind(USER_ID)
    .fetch_all(&app.db)
    .await?;
    let mut out = Vec::new();
    for c in rows {
        out.push(with_cover(&app, c).await?);
    }
    Ok(Json(out))
}

async fn load(app: &AppState, id: i64) -> ApiResult<CollectionDto> {
    let c: CollectionDto = sqlx::query_as(&format!("{SELECT} WHERE c.id = ? AND c.user_id = ?"))
        .bind(id)
        .bind(USER_ID)
        .fetch_one(&app.db)
        .await?;
    with_cover(app, c).await
}

pub async fn get(
    State(app): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<CollectionDto>> {
    Ok(Json(load(&app, id).await?))
}

fn validate_name(name: &str) -> ApiResult<String> {
    let n = name.trim();
    if n.is_empty() {
        return Err(ApiError::bad_request("name must not be empty"));
    }
    if n.contains('"') {
        return Err(ApiError::bad_request("name must not contain '\"'"));
    }
    Ok(n.to_string())
}

async fn ensure_unique(app: &AppState, name: &str, except: Option<i64>) -> ApiResult<()> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM collection WHERE user_id = ? AND lower(name) = lower(?) AND id != ?)",
    )
    .bind(USER_ID)
    .bind(name)
    .bind(except.unwrap_or(-1))
    .fetch_one(&app.db)
    .await?;
    if exists {
        return Err(ApiError::Conflict(
            "a collection with this name exists".into(),
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct Create {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

pub async fn create(
    State(app): State<AppState>,
    Json(req): Json<Create>,
) -> ApiResult<Json<CollectionDto>> {
    let name = validate_name(&req.name)?;
    ensure_unique(&app, &name, None).await?;
    let ts = now();
    let id = sqlx::query(
        "INSERT INTO collection (user_id, name, description, created_at, updated_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(USER_ID)
    .bind(&name)
    .bind(req.description.trim())
    .bind(ts)
    .bind(ts)
    .execute(&app.db)
    .await?
    .last_insert_rowid();
    Ok(Json(load(&app, id).await?))
}

#[derive(Deserialize)]
pub struct Update {
    pub name: Option<String>,
    pub description: Option<String>,
    /// `null` resets to the automatic cover.
    #[serde(default, deserialize_with = "double_option")]
    pub cover_design_id: Option<Option<i64>>,
}

fn double_option<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<i64>>, D::Error> {
    Option::<i64>::deserialize(d).map(Some)
}

pub async fn update(
    State(app): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<Update>,
) -> ApiResult<Json<CollectionDto>> {
    load(&app, id).await?;
    if let Some(name) = &req.name {
        let name = validate_name(name)?;
        ensure_unique(&app, &name, Some(id)).await?;
        sqlx::query("UPDATE collection SET name = ? WHERE id = ?")
            .bind(name)
            .bind(id)
            .execute(&app.db)
            .await?;
    }
    if let Some(d) = &req.description {
        sqlx::query("UPDATE collection SET description = ? WHERE id = ?")
            .bind(d.trim())
            .bind(id)
            .execute(&app.db)
            .await?;
    }
    if let Some(cover) = req.cover_design_id {
        if let Some(d) = cover {
            let member: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM collection_item WHERE collection_id = ? AND design_id = ?)",
            )
            .bind(id)
            .bind(d)
            .fetch_one(&app.db)
            .await?;
            if !member {
                return Err(ApiError::bad_request(
                    "cover must be a design of the collection",
                ));
            }
        }
        sqlx::query("UPDATE collection SET cover_design_id = ? WHERE id = ?")
            .bind(cover)
            .bind(id)
            .execute(&app.db)
            .await?;
    }
    touch(&app, id).await?;
    Ok(Json(load(&app, id).await?))
}

async fn touch(app: &AppState, id: i64) -> ApiResult<()> {
    sqlx::query("UPDATE collection SET updated_at = ? WHERE id = ?")
        .bind(now())
        .bind(id)
        .execute(&app.db)
        .await?;
    Ok(())
}

pub async fn remove(State(app): State<AppState>, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    load(&app, id).await?;
    sqlx::query("DELETE FROM collection WHERE id = ?")
        .bind(id)
        .execute(&app.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Items {
    pub design_ids: Vec<i64>,
}

/// Appends designs (in the given order) at the end; designs already in it stay where they are.
pub async fn add_items(
    State(app): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<Items>,
) -> ApiResult<Json<CollectionDto>> {
    load(&app, id).await?;
    let mut tx = app.db.begin().await?;
    let mut pos: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(position), -1) + 1 FROM collection_item WHERE collection_id = ?",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    for d in &req.design_ids {
        let n = sqlx::query(
            "INSERT OR IGNORE INTO collection_item (collection_id, design_id, position, added_at)
             SELECT ?, id, ?, ? FROM design WHERE id = ?",
        )
        .bind(id)
        .bind(pos)
        .bind(now())
        .bind(d)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        pos += n as i64;
    }
    tx.commit().await?;
    touch(&app, id).await?;
    Ok(Json(load(&app, id).await?))
}

pub async fn remove_items(
    State(app): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<Items>,
) -> ApiResult<Json<CollectionDto>> {
    load(&app, id).await?;
    for d in &req.design_ids {
        sqlx::query("DELETE FROM collection_item WHERE collection_id = ? AND design_id = ?")
            .bind(id)
            .bind(d)
            .execute(&app.db)
            .await?;
    }
    sqlx::query(
        "UPDATE collection SET cover_design_id = NULL WHERE id = ? AND cover_design_id NOT IN
         (SELECT design_id FROM collection_item WHERE collection_id = ?)",
    )
    .bind(id)
    .bind(id)
    .execute(&app.db)
    .await?;
    touch(&app, id).await?;
    Ok(Json(load(&app, id).await?))
}

/// Sets the manual order. Listed designs come first in the given order; designs not listed
/// (e.g. not loaded in the UI) keep their relative order after them.
pub async fn reorder(
    State(app): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<Items>,
) -> ApiResult<StatusCode> {
    load(&app, id).await?;
    let mut tx = app.db.begin().await?;
    let current: Vec<i64> = sqlx::query_scalar(
        "SELECT design_id FROM collection_item WHERE collection_id = ? ORDER BY position, added_at",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    let mut order: Vec<i64> = req
        .design_ids
        .iter()
        .copied()
        .filter(|d| current.contains(d))
        .collect();
    order.dedup();
    order.extend(
        current
            .iter()
            .copied()
            .filter(|d| !req.design_ids.contains(d)),
    );
    for (pos, d) in order.iter().enumerate() {
        sqlx::query(
            "UPDATE collection_item SET position = ? WHERE collection_id = ? AND design_id = ?",
        )
        .bind(pos as i64)
        .bind(id)
        .bind(d)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    touch(&app, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
