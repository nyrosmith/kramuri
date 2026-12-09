//! Delivery of original files. Downloads are always `Content-Disposition: attachment` with
//! the correct Content-Type, plus a sandboxing CSP: user SVGs must never render inline in
//! the app's origin (XSS). Only allowlisted types (PDF) can be viewed inline, handled by
//! the browser's own viewer. Paths come from the database and are re-checked against the
//! library root.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, header};
use axum::response::Response;
use tokio_util::io::ReaderStream;

use crate::error::{ApiError, ApiResult};
use crate::library;
use crate::state::AppState;

/// File types the browser may display inline (its built-in viewer, no app-origin scripting).
pub const VIEWABLE_TYPES: &[&str] = &["pdf"];

/// RFC 6266/5987 `attachment` header with an ASCII fallback and a UTF-8 file name.
pub fn content_disposition(name: &str) -> HeaderValue {
    disposition("attachment", name)
}

fn disposition(kind: &str, name: &str) -> HeaderValue {
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect();
    HeaderValue::from_str(&format!(
        "{kind}; filename=\"{ascii}\"; filename*=UTF-8''{encoded}"
    ))
    .unwrap_or(HeaderValue::from_static("attachment"))
}

/// Headers for every download: attachment, no sniffing, and a CSP that neuters any active
/// content if a browser renders it anyway.
pub fn download_headers(resp: &mut Response, name: &str, mime: &str) {
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime).unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    h.insert(header::CONTENT_DISPOSITION, content_disposition(name));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
}

pub async fn download(State(app): State<AppState>, Path(id): Path<i64>) -> ApiResult<Response> {
    serve(&app, id, false).await
}

/// Inline display in the browser's viewer (new tab). Only for `VIEWABLE_TYPES`.
pub async fn view(State(app): State<AppState>, Path(id): Path<i64>) -> ApiResult<Response> {
    serve(&app, id, true).await
}

pub(super) async fn serve(app: &AppState, id: i64, inline: bool) -> ApiResult<Response> {
    let (rel, file_type, status, lib_id): (String, String, String, i64) =
        sqlx::query_as("SELECT rel_path, file_type, status, library_id FROM file WHERE id = ?")
            .bind(id)
            .fetch_one(&app.db)
            .await?;
    if inline && !VIEWABLE_TYPES.contains(&file_type.as_str()) {
        return Err(ApiError::bad_request("file type cannot be viewed inline"));
    }
    let lib = library::get(&app.db, lib_id).await?;
    if !lib.is_online() {
        return Err(ApiError::Conflict("library is offline".into()));
    }
    if status != "present" {
        return Err(ApiError::NotFound);
    }
    let path = lib.resolve(&rel).ok_or(ApiError::NotFound)?;
    let real = library::ensure_inside(&lib.root(), &path).map_err(|_| ApiError::NotFound)?;
    let file = tokio::fs::File::open(&real)
        .await
        .map_err(|_| ApiError::NotFound)?;
    let len = file.metadata().await?.len();
    let name = crate::library::grouping::split_rel(&rel).1.to_string();
    let mime = crate::registry::registry()
        .file_type(&file_type)
        .map(|t| t.mime.clone())
        .unwrap_or_else(|| "application/octet-stream".into());
    let mut resp = Response::new(Body::from_stream(ReaderStream::new(file)));
    download_headers(&mut resp, &name, &mime);
    if inline {
        let h = resp.headers_mut();
        h.insert(header::CONTENT_DISPOSITION, disposition("inline", &name));
        // No `sandbox`: it sets the "sandboxed plugins" flag, which blocks Chromium's PDF viewer.
        // The viewer's own scripting is isolated from the app origin.
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'"),
        );
    }
    resp.headers_mut()
        .insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    Ok(resp)
}
