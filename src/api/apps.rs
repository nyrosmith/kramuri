//! "Open with": the programs a browser can hand a file to, their settings, suggestions,
//! and download tickets for program links.

use std::net::SocketAddr;

use axum::Extension;
use axum::Json;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::HeaderMap;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::apps::{self, PRESETS, Preset, Program, Settings, Suggestion};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

use super::local::is_local;

fn local(peer: &Option<Extension<ConnectInfo<SocketAddr>>>, headers: &HeaderMap) -> bool {
    is_local(peer.as_ref().map(|e| &e.0), headers)
}

fn local_only(
    peer: &Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: &HeaderMap,
) -> ApiResult<()> {
    if local(peer, headers) {
        Ok(())
    } else {
        Err(ApiError::Forbidden(
            "only possible in a browser on the computer Kramuri runs on".into(),
        ))
    }
}

/// An entry of the "Open with" menu.
#[derive(Serialize)]
pub struct MenuEntry {
    /// Program id (`launch`) or preset id (`link`).
    id: String,
    name: String,
    /// `launch`: Kramuri starts it on its machine; `link`: the browser opens the
    /// program's own link.
    method: &'static str,
    extensions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    link_template: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    link_template_mac: Option<&'static str>,
}

/// Programs for this browser: on the server's machine the added programs; everywhere the
/// enabled program links (except for a program that is added here anyway).
pub async fn list(
    State(app): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
) -> ApiResult<Json<Vec<MenuEntry>>> {
    let s = apps::settings(&app.db).await?;
    let local = local(&peer, &headers);
    let mut out: Vec<MenuEntry> = Vec::new();
    if local {
        out.extend(s.programs.iter().map(|p| MenuEntry {
            id: p.id.clone(),
            name: p.name.clone(),
            method: "launch",
            extensions: p.extensions.clone(),
            link_template: None,
            link_template_mac: None,
        }));
    }
    for pre in PRESETS {
        let Some(link) = &pre.link else { continue };
        let added_here = local
            && s.programs
                .iter()
                .any(|p| p.preset.as_deref() == Some(pre.id));
        if s.link_enabled(pre.id) && !added_here {
            out.push(MenuEntry {
                id: pre.id.into(),
                name: pre.name.into(),
                method: "link",
                extensions: link.extensions.iter().map(|e| e.to_string()).collect(),
                link_template: Some(link.template),
                link_template_mac: link.template_mac,
            });
        }
    }
    Ok(Json(out))
}

#[derive(Serialize)]
pub struct LinkSetting {
    id: &'static str,
    name: &'static str,
    extensions: &'static [&'static str],
    enabled: bool,
}

#[derive(Serialize)]
pub struct SettingsView {
    /// Changeable only in a browser on the server's machine: a path entered here is a
    /// program Kramuri will start.
    editable: bool,
    programs: Vec<Program>,
    links: Vec<LinkSetting>,
    presets: &'static [Preset],
}

fn view(s: Settings, editable: bool) -> SettingsView {
    let links = PRESETS
        .iter()
        .filter_map(|p| {
            let link = p.link.as_ref()?;
            Some(LinkSetting {
                id: p.id,
                name: p.name,
                extensions: link.extensions,
                enabled: s.link_enabled(p.id),
            })
        })
        .collect();
    SettingsView {
        editable,
        programs: s.programs,
        links,
        presets: PRESETS,
    }
}

pub async fn settings(
    State(app): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
) -> ApiResult<Json<SettingsView>> {
    let s = apps::settings(&app.db).await?;
    Ok(Json(view(s, local(&peer, &headers))))
}

#[derive(Deserialize)]
pub struct SetSettings {
    programs: Vec<Program>,
    links: std::collections::BTreeMap<String, bool>,
}

pub async fn set_settings(
    State(app): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Json(req): Json<SetSettings>,
) -> ApiResult<Json<SettingsView>> {
    local_only(&peer, &headers)?;
    let s = apps::save(
        &app.db,
        Settings {
            programs: req.programs,
            links: req.links,
        },
    )
    .await
    .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(view(s, true)))
}

/// Known programs found on this machine that are not added yet.
pub async fn suggestions(
    State(app): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
) -> ApiResult<Json<Vec<Suggestion>>> {
    local_only(&peer, &headers)?;
    let s = apps::settings(&app.db).await?;
    let found = tokio::task::spawn_blocking(move || apps::suggestions(&s))
        .await
        .map_err(anyhow::Error::from)?;
    Ok(Json(found))
}

#[derive(Deserialize)]
pub struct LinkReq {
    app: String,
}

/// A download path for a program link, valid for a few minutes without a session.
pub async fn link(
    State(app): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<LinkReq>,
) -> ApiResult<Json<serde_json::Value>> {
    let pre = apps::preset(&req.app).ok_or(ApiError::NotFound)?;
    let link = pre
        .link
        .as_ref()
        .ok_or_else(|| ApiError::bad_request(format!("{} has no link", pre.name)))?;
    if !apps::settings(&app.db).await?.link_enabled(pre.id) {
        return Err(ApiError::bad_request(format!(
            "the {} link is switched off",
            pre.name
        )));
    }
    let (rel, status): (String, String) =
        sqlx::query_as("SELECT rel_path, status FROM file WHERE id = ?")
            .bind(id)
            .fetch_one(&app.db)
            .await?;
    if status != "present" {
        return Err(ApiError::NotFound);
    }
    let name = crate::library::grouping::split_rel(&rel).1.to_string();
    if !link.extensions.contains(&apps::extension(&name).as_str()) {
        return Err(ApiError::bad_request(format!(
            "{} does not open this file type by link",
            pre.name
        )));
    }
    let ticket = app.tickets.issue(id);
    // The program takes the file name from the URL.
    let path = format!("/api/fetch/{ticket}/{}", encode(&name));
    Ok(Json(json!({ "path": path })))
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The file of a ticket (public route: the ticket is the credential).
pub async fn fetch(
    State(app): State<AppState>,
    Path((ticket, _name)): Path<(String, String)>,
) -> ApiResult<Response> {
    let id = app.tickets.file(&ticket).ok_or(ApiError::NotFound)?;
    super::files::serve(&app, id, false).await
}
