//! Preview and upload folders in the settings.

use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::storage::{self, Kind};

#[derive(Serialize)]
pub struct Folder {
    pub kind: Kind,
    pub path: String,
    pub default: String,
    pub is_default: bool,
    /// Set in the config (env, TOML, CLI): not changeable here.
    pub locked: bool,
}

#[derive(Serialize)]
pub struct Storage {
    pub data_dir: String,
    pub folders: Vec<Folder>,
}

fn show(p: &std::path::Path) -> String {
    crate::library::strip_unc_verbatim(std::path::absolute(p).unwrap_or_else(|_| p.into()))
        .display()
        .to_string()
}

fn describe(app: &AppState) -> Storage {
    let dirs = app.dirs();
    let folders = [Kind::Previews, Kind::Uploads]
        .into_iter()
        .map(|kind| {
            let default = kind.default_dir(&app.cfg);
            Folder {
                kind,
                path: show(dirs.get(kind)),
                is_default: show(dirs.get(kind)) == show(&default),
                default: show(&default),
                locked: kind.configured(&app.cfg).is_some(),
            }
        })
        .collect();
    Storage {
        data_dir: show(&app.cfg.data_dir),
        folders,
    }
}

pub async fn get(State(app): State<AppState>) -> Json<Storage> {
    Json(describe(&app))
}

#[derive(Deserialize)]
pub struct SetFolder {
    /// `null` = back to the default inside the data directory.
    pub path: Option<String>,
}

pub async fn set(
    State(app): State<AppState>,
    Path(kind): Path<Kind>,
    Json(req): Json<SetFolder>,
) -> ApiResult<Json<Storage>> {
    if kind.configured(&app.cfg).is_some() {
        return Err(ApiError::Conflict(
            "folder is set in the configuration (kramuri.toml or environment)".into(),
        ));
    }
    let dir = match req.path.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => Some(
            storage::validate(&app, kind, std::path::Path::new(p))
                .await
                .map_err(ApiError::bad_request)?,
        ),
        None => None,
    };
    let app2 = app.clone();
    crate::state::detached(async move { storage::switch(&app2, kind, dir).await }).await?;
    Ok(Json(describe(&app)))
}
