use std::net::SocketAddr;

use axum::Extension;
use axum::Json;
use axum::extract::{ConnectInfo, State};
use axum::http::HeaderMap;
use serde::Serialize;

use crate::state::{AppState, GIT_COMMIT, VERSION};

#[derive(Serialize)]
pub struct Info {
    pub version: &'static str,
    pub commit: &'static str,
    pub feedback_url: Option<String>,
    /// Browser on the server's machine: files can be opened in their programs.
    pub local_actions: bool,
}

pub async fn info(
    State(app): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
) -> Json<Info> {
    Json(Info {
        version: VERSION,
        commit: GIT_COMMIT,
        feedback_url: app.cfg.feedback_url.clone(),
        local_actions: super::local::is_local(peer.as_ref().map(|e| &e.0), &headers),
    })
}
