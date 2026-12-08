//! Serves the embedded frontend (SPA) and sets security headers.

use axum::body::Body;
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "web/dist"]
struct Assets;

pub const CSP: &str = "default-src 'self'; img-src 'self' blob: data:; \
    style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; \
    worker-src 'self' blob:; font-src 'self' data:; object-src 'none'; \
    frame-ancestors 'none'; base-uri 'self'; form-action 'self'";

pub async fn static_handler(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    // A missing build asset must be a 404: answering with index.html makes the browser
    // fail with an opaque module error when an old tab asks for a chunk of a previous build.
    if path.starts_with("api/") || path.starts_with("assets/") {
        return asset(path).unwrap_or_else(|| StatusCode::NOT_FOUND.into_response());
    }
    if let Some(resp) = asset(path) {
        return resp;
    }
    // SPA fallback: unknown paths are client-side routes.
    asset("index.html").unwrap_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "Frontend not built. Run `npm run build` in web/.",
        )
            .into_response()
    })
}

fn asset(path: &str) -> Option<Response> {
    let file = Assets::get(if path.is_empty() { "index.html" } else { path })?;
    let mime = mime_guess::from_path(if path.is_empty() { "index.html" } else { path })
        .first_or_octet_stream();
    // Hashed build assets can be cached forever; index.html must always be revalidated.
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let mut resp = Response::new(Body::from(file.data.into_owned()));
    let headers = resp.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime.as_ref())
            .unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    Some(resp)
}
