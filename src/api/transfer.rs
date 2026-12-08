//! Uploads, ZIP export, manifest export and deletions.

use std::io::Write;

use axum::Json;
use axum::body::Body;
use axum::extract::multipart::Field;
use axum::extract::{Multipart, Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use serde_json::json;
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;
use zip::write::SimpleFileOptions;

use super::files::download_headers;
use crate::error::{ApiError, ApiResult};
use crate::library;
use crate::managed::{self, Received};
use crate::manifest;
use crate::state::AppState;

/// `multipart/form-data` with `files` (one or more), optional `design_id` and `name`.
pub async fn upload(
    State(app): State<AppState>,
    mut form: Multipart,
) -> ApiResult<Json<serde_json::Value>> {
    // New files in an empty upload folder that is still being filled (after moving it)
    // would make it look online and turn the not yet copied uploads into missing files.
    let managed_lib = library::managed(&app.db).await?;
    if !library::check_online(&app.db, &managed_lib).await {
        return Err(ApiError::Conflict(
            "upload folder is not available (unreachable, or empty while uploads are indexed)"
                .into(),
        ));
    }
    let mut files: Vec<Received> = Vec::new();
    let mut design_id: Option<i64> = None;
    let mut name: Option<String> = None;
    let mut as_cover = false;
    let mut total = 0u64;
    while let Some(field) = form.next_field().await.map_err(multipart_error)? {
        match field.name() {
            Some("design_id") => {
                let v = field.text().await.map_err(multipart_error)?;
                design_id = Some(
                    v.trim()
                        .parse()
                        .map_err(|_| ApiError::bad_request("invalid design_id"))?,
                );
            }
            Some("name") => {
                name = Some(field.text().await.map_err(multipart_error)?);
            }
            Some("as_cover") => {
                as_cover = field.text().await.map_err(multipart_error)?.trim() == "true";
            }
            Some("files") => files.push(receive_file(&app, field, &mut total).await?),
            _ => {}
        }
    }
    if files.is_empty() {
        return Err(ApiError::bad_request("no files"));
    }
    let designs = managed::store_upload(&app, files, design_id, name, as_cover)
        .await
        .map_err(|e| ApiError::bad_request(format!("{e:#}")))?;
    Ok(Json(json!({ "design_ids": designs })))
}

/// Streams one multipart file into the tmp directory (blake3 while writing). `total`
/// counts all files of the request against `upload_max_size`.
pub(super) async fn receive_file(
    app: &AppState,
    mut field: Field<'_>,
    total: &mut u64,
) -> ApiResult<Received> {
    let name = field
        .file_name()
        .and_then(managed::sanitize_file_name)
        .ok_or_else(|| ApiError::bad_request("invalid file name"))?;
    let tmp = app
        .cfg
        .tmp_dir()
        .join(format!("upload-{}", rand::random::<u64>()));
    // Created right away so the temp file is removed on any error.
    let mut received = Received {
        name,
        tmp: tmp.clone(),
        hash: String::new(),
    };
    let mut out = tokio::fs::File::create(&tmp).await?;
    let mut hasher = blake3::Hasher::new();
    while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
        *total += chunk.len() as u64;
        if *total > app.cfg.upload_max_size {
            return Err(ApiError::PayloadTooLarge);
        }
        hasher.update(&chunk);
        out.write_all(&chunk).await?;
    }
    out.flush().await?;
    received.hash = hasher.finalize().to_hex().to_string();
    Ok(received)
}

pub(super) fn multipart_error(e: axum::extract::multipart::MultipartError) -> ApiError {
    if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ApiError::PayloadTooLarge
    } else {
        ApiError::bad_request(e.body_text())
    }
}

fn safe_download_name(name: &str) -> String {
    managed::sanitize_file_name(name).unwrap_or_else(|| "design".into())
}

/// Stored (not recompressed) for formats that are compressed already.
fn compression_for(file_type: &str) -> zip::CompressionMethod {
    match file_type {
        "png" | "jpeg" | "webp" | "3mf" | "fcstd" | "zip" | "pdf" => zip::CompressionMethod::Stored,
        _ => zip::CompressionMethod::Deflated,
    }
}

/// All present files of a design (from online libraries) plus its manifest as ZIP.
pub async fn download_design(
    State(app): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Response> {
    let m = manifest::build(&app.db, id).await?;
    let files = manifest::export_files(&app.db, id).await?;
    let mut entries = Vec::new();
    for f in files.into_iter().filter(|f| f.status == "present") {
        let lib = library::get(&app.db, f.library_id).await?;
        if !lib.is_online() {
            continue;
        }
        let path = lib.resolve(&f.rel_path).ok_or(ApiError::NotFound)?;
        let real = library::ensure_inside(&lib.root(), &path).map_err(|_| ApiError::NotFound)?;
        entries.push((f.export_path, real, compression_for(&f.file_type)));
    }
    if entries.is_empty() {
        return Err(ApiError::Conflict(
            "no downloadable files (missing or library offline)".into(),
        ));
    }
    let tmp = app
        .cfg
        .tmp_dir()
        .join(format!("export-{}.zip", rand::random::<u64>()));
    let manifest_json = serde_json::to_vec_pretty(&m).map_err(anyhow::Error::from)?;
    let tmp2 = tmp.clone();
    let built = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        let mut w = zip::ZipWriter::new(std::fs::File::create(&tmp2)?);
        for (name, path, method) in entries {
            w.start_file(
                name,
                SimpleFileOptions::default()
                    .compression_method(method)
                    .large_file(true),
            )?;
            std::io::copy(&mut std::fs::File::open(path)?, &mut w)?;
        }
        w.start_file("kramuri-manifest.json", SimpleFileOptions::default())?;
        w.write_all(&manifest_json)?;
        w.finish()?;
        Ok(())
    })
    .await
    .map_err(anyhow::Error::from)?;
    if let Err(e) = built {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    let file = tokio::fs::File::open(&tmp).await?;
    let len = file.metadata().await?.len();
    // Unlinking the open file: the data lives until the stream is done.
    let _ = std::fs::remove_file(&tmp);
    let mut resp = Response::new(Body::from_stream(ReaderStream::new(file)));
    download_headers(
        &mut resp,
        &format!("{}.zip", safe_download_name(&m.name)),
        "application/zip",
    );
    resp.headers_mut()
        .insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    Ok(resp)
}

pub async fn manifest(State(app): State<AppState>, Path(id): Path<i64>) -> ApiResult<Response> {
    let m = manifest::build(&app.db, id).await?;
    let body = serde_json::to_vec_pretty(&m).map_err(anyhow::Error::from)?;
    let mut resp = Response::new(Body::from(body));
    download_headers(
        &mut resp,
        &format!("{}.kramuri.json", safe_download_name(&m.name)),
        "application/json",
    );
    Ok(resp)
}

pub async fn delete_design(
    State(app): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    sqlx::query("SELECT id FROM design WHERE id = ?")
        .bind(id)
        .fetch_one(&app.db)
        .await?;
    managed::delete_design(&app, id)
        .await
        .map_err(|e| ApiError::Conflict(e.to_string()))?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_file(
    State(app): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("SELECT id FROM file WHERE id = ?")
        .bind(id)
        .fetch_one(&app.db)
        .await?;
    let design_deleted = managed::delete_file(&app, id)
        .await
        .map_err(|e| ApiError::Forbidden(e.to_string()))?;
    Ok(Json(json!({ "design_deleted": design_deleted })))
}
