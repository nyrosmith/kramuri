use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth;
use crate::error::{ApiError, ApiResult};
use crate::search::engine::USER_ID;
use crate::state::AppState;

pub async fn session(State(app): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let password_set = auth::password_hash(&app).await?.is_some();
    Ok(Json(json!({
        "authenticated": auth::authenticated(&app, &headers).await,
        "password_set": password_set,
        "password_from_env": app.cfg.password.is_some(),
    })))
}

#[derive(Deserialize)]
pub struct Login {
    pub password: String,
}

pub async fn login(State(app): State<AppState>, Json(req): Json<Login>) -> ApiResult<Response> {
    if auth::password_hash(&app).await?.is_none() {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    if !auth::check_password(&app, &req.password).await? {
        // Slows down guessing.
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        return Err(ApiError::Unauthorized);
    }
    let token = auth::create_session(&app).await?;
    let mut resp = StatusCode::NO_CONTENT.into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        auth::session_cookie(&token, app.cfg.session_days),
    );
    Ok(resp)
}

pub async fn logout(State(app): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    if let Some(token) = auth::cookie(&headers, auth::SESSION_COOKIE) {
        auth::delete_session(&app, &token).await?;
    }
    let mut resp = StatusCode::NO_CONTENT.into_response();
    resp.headers_mut()
        .insert(header::SET_COOKIE, auth::clear_session_cookie());
    Ok(resp)
}

#[derive(Deserialize)]
pub struct SetPassword {
    #[serde(default)]
    pub current: Option<String>,
    /// `null` removes the password.
    pub password: Option<String>,
}

pub async fn set_password(
    State(app): State<AppState>,
    Json(req): Json<SetPassword>,
) -> ApiResult<Response> {
    if app.cfg.password.is_some() {
        return Err(ApiError::Conflict("password is set via environment".into()));
    }
    if auth::password_hash(&app).await?.is_some()
        && !auth::check_password(&app, req.current.as_deref().unwrap_or("")).await?
    {
        return Err(ApiError::Forbidden("current password is wrong".into()));
    }
    let new = req.password.as_deref().filter(|p| !p.is_empty());
    if let Some(p) = new
        && p.chars().count() < 8
    {
        return Err(ApiError::bad_request(
            "password must have at least 8 characters",
        ));
    }
    auth::set_password(&app, new).await?;
    // Keep the user signed in after setting a password.
    let mut resp = StatusCode::NO_CONTENT.into_response();
    if new.is_some() {
        let token = auth::create_session(&app).await?;
        resp.headers_mut().insert(
            header::SET_COOKIE,
            auth::session_cookie(&token, app.cfg.session_days),
        );
    }
    Ok(resp)
}

/// Per-user settings (theme, custom CSS, language, UI options) as a flat JSON object.
pub async fn get_settings(State(app): State<AppState>) -> ApiResult<Json<Value>> {
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT key, value FROM user_setting WHERE user_id = ?")
            .bind(USER_ID)
            .fetch_all(&app.db)
            .await?;
    let mut map = serde_json::Map::new();
    for (k, v) in rows {
        map.insert(k, serde_json::from_str(&v).unwrap_or(Value::String(v)));
    }
    Ok(Json(Value::Object(map)))
}

const SETTING_KEYS: &[&str] = &["theme", "custom_css", "lang", "show_folder_facet"];
const MAX_SETTING: usize = 256 * 1024;

pub async fn put_settings(
    State(app): State<AppState>,
    Json(req): Json<serde_json::Map<String, Value>>,
) -> ApiResult<Json<Value>> {
    for (k, v) in &req {
        if !SETTING_KEYS.contains(&k.as_str()) {
            return Err(ApiError::bad_request(format!("unknown setting {k}")));
        }
        let json = v.to_string();
        if json.len() > MAX_SETTING {
            return Err(ApiError::PayloadTooLarge);
        }
        sqlx::query(
            "INSERT INTO user_setting (user_id, key, value) VALUES (?, ?, ?)
             ON CONFLICT (user_id, key) DO UPDATE SET value = excluded.value",
        )
        .bind(USER_ID)
        .bind(k)
        .bind(json)
        .execute(&app.db)
        .await?;
    }
    get_settings(State(app)).await
}

const MAX_THEME: u64 = 256 * 1024;

fn theme_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Theme files from `<data>/themes/*.json`. Validation happens in the client (same code
/// as for built-in themes); the server only makes sure it is a JSON object.
pub async fn list_themes(State(app): State<AppState>) -> ApiResult<Json<Vec<Value>>> {
    let dir = app.cfg.themes_dir();
    let mut out = Vec::new();
    let mut entries = match tokio::fs::read_dir(&dir).await {
        Ok(e) => e,
        Err(_) => return Ok(Json(out)),
    };
    while let Some(e) = entries.next_entry().await? {
        let path = e.path();
        let Some(id) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|_| path.extension().is_some_and(|x| x == "json"))
            .filter(|id| theme_id_ok(id))
            .map(str::to_string)
        else {
            continue;
        };
        if e.metadata().await?.len() > MAX_THEME {
            out.push(json!({ "id": id, "error": "file too large" }));
            continue;
        }
        let text = tokio::fs::read_to_string(&path).await.unwrap_or_default();
        match serde_json::from_str::<Value>(&text) {
            Ok(v) if v.is_object() => out.push(json!({ "id": id, "theme": v })),
            _ => out.push(json!({ "id": id, "error": "not a JSON object" })),
        }
    }
    out.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    Ok(Json(out))
}

fn slug(name: &str) -> String {
    let s: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let s = s.trim_matches('-').chars().take(48).collect::<String>();
    if s.is_empty() { "theme".into() } else { s }
}

pub async fn save_theme(
    State(app): State<AppState>,
    Json(theme): Json<Value>,
) -> ApiResult<Json<Value>> {
    let name = theme
        .get("name")
        .and_then(|n| n.as_str())
        .filter(|n| !n.trim().is_empty())
        .ok_or_else(|| ApiError::bad_request("theme needs a name"))?;
    let text = serde_json::to_string_pretty(&theme).map_err(anyhow::Error::from)?;
    if text.len() as u64 > MAX_THEME {
        return Err(ApiError::PayloadTooLarge);
    }
    let dir = app.cfg.themes_dir();
    tokio::fs::create_dir_all(&dir).await?;
    let base = slug(name);
    let mut id = base.clone();
    let mut n = 2;
    while dir.join(format!("{id}.json")).exists() {
        id = format!("{base}-{n}");
        n += 1;
    }
    tokio::fs::write(dir.join(format!("{id}.json")), text).await?;
    Ok(Json(json!({ "id": id })))
}

pub async fn delete_theme(
    State(app): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    if !theme_id_ok(&id) {
        return Err(ApiError::bad_request("invalid theme id"));
    }
    tokio::fs::remove_file(app.cfg.themes_dir().join(format!("{id}.json")))
        .await
        .map_err(|_| ApiError::NotFound)?;
    Ok(StatusCode::NO_CONTENT)
}
