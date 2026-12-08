//! `/api/v1`: the API for external tools (API token, CORS, see D30).

use axum::Json;
use axum::extract::{Multipart, State};
use serde_json::{Value, json};

use super::transfer::{multipart_error, receive_file};
use crate::error::{ApiError, ApiResult};
use crate::import::{self, Import};
use crate::library;
use crate::state::AppState;

/// Lets a tool check URL and token.
pub async fn ping() -> Json<Value> {
    Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") }))
}

/// `multipart/form-data` with `app`, `external_id`, `files` (one or more) and optional
/// `name`, `description`, `tags` (repeatable) and `cover` (PNG/JPEG/WebP).
pub async fn import(State(app): State<AppState>, mut form: Multipart) -> ApiResult<Json<Value>> {
    let managed_lib = library::managed(&app.db).await?;
    if !library::check_online(&app.db, &managed_lib).await {
        return Err(ApiError::Conflict(
            "upload folder is not available (unreachable, or empty while uploads are indexed)"
                .into(),
        ));
    }
    let mut imp = Import {
        app: String::new(),
        external_id: String::new(),
        name: None,
        description: None,
        tags: Vec::new(),
        files: Vec::new(),
        cover: None,
    };
    let mut total = 0u64;
    while let Some(field) = form.next_field().await.map_err(multipart_error)? {
        match field.name() {
            Some("app") => imp.app = field.text().await.map_err(multipart_error)?.trim().into(),
            Some("external_id") => {
                imp.external_id = field.text().await.map_err(multipart_error)?.trim().into();
            }
            Some("name") => imp.name = Some(field.text().await.map_err(multipart_error)?),
            Some("description") => {
                imp.description = Some(field.text().await.map_err(multipart_error)?);
            }
            Some("tags") => {
                let raw = field.text().await.map_err(multipart_error)?;
                let tag = crate::tags::validate(&raw)
                    .map_err(|e| ApiError::bad_request(format!("{e:#}")))?;
                if !imp.tags.contains(&tag) {
                    imp.tags.push(tag);
                }
            }
            Some("files") => imp.files.push(receive_file(&app, field, &mut total).await?),
            Some("cover") => {
                let cover = receive_file(&app, field, &mut total).await?;
                if !import::is_cover_image(&cover.name) {
                    return Err(ApiError::bad_request(
                        "cover must be a PNG, JPEG or WebP image",
                    ));
                }
                imp.cover = Some(cover);
            }
            _ => {}
        }
    }
    if !import::valid_app(&imp.app) {
        return Err(ApiError::bad_request(
            "invalid app (expected [a-z0-9_-]{1,32})",
        ));
    }
    if !import::valid_external_id(&imp.external_id) {
        return Err(ApiError::bad_request(
            "invalid external_id (1-128 characters)",
        ));
    }
    if imp.files.is_empty() {
        return Err(ApiError::bad_request("no files"));
    }
    let done = import::run(&app, imp).await?;
    Ok(Json(json!({
        "design_id": done.design_id,
        "created": done.created,
        "url": format!("/designs/{}", done.design_id),
    })))
}
