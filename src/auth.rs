//! Single-user authentication with an optional password (argon2), session cookies and
//! CSRF protection.
//!
//! - Without a password the instance is open (the UI shows a notice).
//! - The password comes from `KRAMURI_PASSWORD` (then it cannot be changed in the UI) or
//!   is set in the UI (stored as argon2 hash).
//! - Session cookie: `HttpOnly`, `SameSite=Strict`, random token, only its hash is stored.
//! - CSRF: double submit. A non-HttpOnly `kramuri_csrf` cookie is issued; every mutating
//!   request must repeat it in the `X-CSRF-Token` header. Cross-site pages can neither read
//!   the cookie nor send the custom header.
//! - API tokens (`Authorization: Bearer`) for external tools, valid only for `/api/v1`.
//!   That router has its own guard: a token is always required (also on an open
//!   instance), cookies are ignored, so no CSRF check is needed.

use anyhow::Result;
use argon2::Argon2;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::db::now;
use crate::error::ApiError;
use crate::state::{App, AppState};

pub const SESSION_COOKIE: &str = "kramuri_session";
pub const CSRF_COOKIE: &str = "kramuri_csrf";
pub const CSRF_HEADER: &str = "x-csrf-token";

pub(crate) fn random_token() -> String {
    let bytes: [u8; 32] = rand::random();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn token_hash(token: &str) -> String {
    blake3::hash(token.as_bytes()).to_hex().to_string()
}

pub fn hash_password(password: &str) -> Result<String> {
    let salt =
        SaltString::encode_b64(&rand::random::<[u8; 16]>()).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .to_string())
}

fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|h| {
            Argon2::default()
                .verify_password(password.as_bytes(), &h)
                .is_ok()
        })
        .unwrap_or(false)
}

/// Hash of the environment password, computed once per app.
fn env_hash(app: &App) -> Option<&str> {
    app.env_password_hash
        .get_or_init(|| {
            app.cfg
                .password
                .as_deref()
                .and_then(|p| hash_password(p).ok())
        })
        .as_deref()
}

/// The active password hash: environment first, then the one set in the UI.
pub async fn password_hash(app: &App) -> Result<Option<String>> {
    if app.cfg.password.is_some() {
        return Ok(env_hash(app).map(str::to_string));
    }
    Ok(
        sqlx::query_scalar("SELECT value FROM instance_setting WHERE key = 'password_hash'")
            .fetch_optional(&app.db)
            .await?,
    )
}

pub async fn check_password(app: &App, password: &str) -> Result<bool> {
    if app.cfg.password.is_some() {
        return Ok(env_hash(app).is_some_and(|h| verify_password(password, h)));
    }
    Ok(match password_hash(app).await? {
        Some(h) => verify_password(password, &h),
        None => true,
    })
}

pub async fn set_password(app: &App, password: Option<&str>) -> Result<()> {
    match password {
        Some(p) => {
            sqlx::query(
                "INSERT INTO instance_setting (key, value) VALUES ('password_hash', ?)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            )
            .bind(hash_password(p)?)
            .execute(&app.db)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM instance_setting WHERE key = 'password_hash'")
                .execute(&app.db)
                .await?;
        }
    }
    // Changing the password ends all sessions.
    sqlx::query("DELETE FROM session").execute(&app.db).await?;
    Ok(())
}

pub fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

pub async fn create_session(app: &App) -> Result<String> {
    let token = random_token();
    let ts = now();
    sqlx::query(
        "INSERT INTO session (token_hash, user_id, created_at, expires_at) VALUES (?, 1, ?, ?)",
    )
    .bind(token_hash(&token))
    .bind(ts)
    .bind(ts + app.cfg.session_days as i64 * 86400)
    .execute(&app.db)
    .await?;
    sqlx::query("DELETE FROM session WHERE expires_at < ?")
        .bind(ts)
        .execute(&app.db)
        .await?;
    Ok(token)
}

pub async fn delete_session(app: &App, token: &str) -> Result<()> {
    sqlx::query("DELETE FROM session WHERE token_hash = ?")
        .bind(token_hash(token))
        .execute(&app.db)
        .await?;
    Ok(())
}

pub async fn session_valid(app: &App, headers: &HeaderMap) -> bool {
    let Some(token) = cookie(headers, SESSION_COOKIE) else {
        return false;
    };
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM session WHERE token_hash = ? AND expires_at > ?)",
    )
    .bind(token_hash(&token))
    .bind(now())
    .fetch_one(&app.db)
    .await
    .unwrap_or(false)
}

/// Whether the request may access protected endpoints.
pub async fn authenticated(app: &App, headers: &HeaderMap) -> bool {
    match password_hash(app).await {
        Ok(None) => true,
        Ok(Some(_)) => session_valid(app, headers).await,
        Err(_) => false,
    }
}

pub fn session_cookie(token: &str, max_age_days: u64) -> HeaderValue {
    HeaderValue::from_str(&format!(
        "{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={}",
        max_age_days * 86400
    ))
    .expect("valid cookie")
}

pub fn clear_session_cookie() -> HeaderValue {
    HeaderValue::from_static("kramuri_session=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0")
}

/// Endpoints reachable without a session (the SPA needs them to show the login).
/// Paths are relative to the `/api` nest.
fn is_public(method: &Method, path: &str) -> bool {
    matches!(
        (method, path),
        (&Method::GET, "/info") | (&Method::GET, "/session") | (&Method::POST, "/login")
    ) || (method == Method::GET && path.starts_with("/fetch/")) // the ticket is the credential
}

/// Middleware for `/api`: CSRF check for mutating requests, authentication, and issuing
/// the CSRF cookie.
pub async fn guard(State(app): State<AppState>, req: Request, next: Next) -> Response {
    let headers = req.headers().clone();
    let csrf_cookie = cookie(&headers, CSRF_COOKIE);
    let mutating = !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if mutating {
        let header_token = headers.get(CSRF_HEADER).and_then(|v| v.to_str().ok());
        let ok =
            matches!((&csrf_cookie, header_token), (Some(c), Some(h)) if !c.is_empty() && c == h);
        if !ok {
            return ApiError::Forbidden("missing or invalid CSRF token".into()).into_response();
        }
    }
    let path = req.uri().path().to_string();
    if !is_public(req.method(), &path) && !authenticated(&app, &headers).await {
        return ApiError::Unauthorized.into_response();
    }
    let mut resp = next.run(req).await;
    if csrf_cookie.is_none() {
        let v = format!("{CSRF_COOKIE}={}; Path=/; SameSite=Strict", random_token());
        if let Ok(v) = HeaderValue::from_str(&v) {
            resp.headers_mut().append(header::SET_COOKIE, v);
        }
    }
    resp
}

pub const API_TOKEN_PREFIX: &str = "kramuri_";

/// A new API token as shown to the user once.
pub fn new_api_token() -> String {
    format!("{API_TOKEN_PREFIX}{}", random_token())
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// Whether the request carries a valid API token. Records the last use (at most once a
/// minute, to keep writes rare).
pub async fn bearer_valid(app: &App, headers: &HeaderMap) -> bool {
    let Some(token) = bearer(headers) else {
        return false;
    };
    let hash = token_hash(token);
    let found: Option<(i64, Option<i64>)> =
        sqlx::query_as("SELECT id, last_used_at FROM api_token WHERE token_hash = ?")
            .bind(&hash)
            .fetch_optional(&app.db)
            .await
            .unwrap_or(None);
    let Some((id, last_used)) = found else {
        return false;
    };
    let ts = now();
    if last_used.is_none_or(|t| ts - t >= 60) {
        let _ = sqlx::query("UPDATE api_token SET last_used_at = ? WHERE id = ?")
            .bind(ts)
            .bind(id)
            .execute(&app.db)
            .await;
    }
    true
}

/// Middleware for `/api/v1`: requires a valid API token.
pub async fn bearer_guard(State(app): State<AppState>, req: Request, next: Next) -> Response {
    if !bearer_valid(&app, req.headers()).await {
        return ApiError::Unauthorized.into_response();
    }
    next.run(req).await
}
