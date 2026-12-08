//! Backups in the settings: list, make one now, configure the automatic ones, download.

use std::path::PathBuf;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, header};
use axum::response::Response;
use serde::{Deserialize, Serialize};
use tokio_util::io::ReaderStream;

use crate::backup::{self, Backup, Kind, Settings};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

#[derive(Serialize)]
pub struct Overview {
    pub settings: Settings,
    pub dir: String,
    pub default_dir: String,
    pub backups: Vec<Backup>,
}

/// Absolute form for display (the default data dir may be relative, e.g. `./data`).
fn show(p: &std::path::Path) -> String {
    crate::library::strip_unc_verbatim(std::path::absolute(p).unwrap_or_else(|_| p.into()))
        .display()
        .to_string()
}

async fn overview(app: &AppState) -> ApiResult<Overview> {
    let settings = backup::settings(app).await?;
    let dir = backup::dir(app, &settings);
    Ok(Overview {
        backups: backup::list(&dir),
        dir: show(&dir),
        default_dir: show(&app.cfg.data_dir.join("backups")),
        settings,
    })
}

pub async fn get(State(app): State<AppState>) -> ApiResult<Json<Overview>> {
    Ok(Json(overview(&app).await?))
}

/// "Back up now".
pub async fn create(State(app): State<AppState>) -> ApiResult<Json<Overview>> {
    let app2 = app.clone();
    crate::state::detached(async move { backup::run(&app2, Kind::Manual).await }).await?;
    Ok(Json(overview(&app).await?))
}

#[derive(Deserialize)]
pub struct SetSettings {
    pub interval_hours: u32,
    pub keep: u32,
    /// `null` = default folder in the data directory.
    pub dir: Option<String>,
}

pub async fn set_settings(
    State(app): State<AppState>,
    Json(req): Json<SetSettings>,
) -> ApiResult<Json<Overview>> {
    if req.keep == 0 || req.keep > 1000 {
        return Err(ApiError::bad_request("keep must be between 1 and 1000"));
    }
    let dir = match req.dir.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => {
            let p = PathBuf::from(d);
            if !p.is_absolute() {
                return Err(ApiError::bad_request("path must be absolute"));
            }
            std::fs::create_dir_all(&p)
                .map_err(|_| ApiError::bad_request("folder cannot be created"))?;
            let probe = p.join(format!(".kramuri-write-test-{}", rand::random::<u32>()));
            std::fs::write(&probe, b"")
                .and_then(|_| std::fs::remove_file(&probe))
                .map_err(|_| ApiError::bad_request("folder is not writable"))?;
            Some(crate::library::canonicalize(&p).unwrap_or(p))
        }
        None => None,
    };
    backup::save_settings(
        &app,
        &Settings {
            interval_hours: req.interval_hours,
            keep: req.keep,
            dir,
        },
    )
    .await?;
    Ok(Json(overview(&app).await?))
}

pub async fn download(
    State(app): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<Response> {
    let settings = backup::settings(&app).await?;
    let path = backup::path_of(&backup::dir(&app, &settings), &name).ok_or(ApiError::NotFound)?;
    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|_| ApiError::NotFound)?;
    let len = file.metadata().await?.len();
    let mut resp = Response::new(Body::from_stream(ReaderStream::new(file)));
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/vnd.sqlite3"),
    );
    h.insert(
        header::CONTENT_DISPOSITION,
        super::files::content_disposition(&name),
    );
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    Ok(resp)
}
