//! Actions on the machine Kramuri runs on: open a file in its program, show it in the file
//! manager. Only for a browser on that same machine (the Windows package's normal case):
//! the connection must come from loopback and the page must have been opened as
//! localhost, so a reverse proxy on the same host does not hand this to the network.

use std::net::SocketAddr;
use std::path::{Path as FsPath, PathBuf};

use axum::Extension;
use axum::Json;
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, header};
use serde::Deserialize;
use serde_json::json;

use crate::error::{ApiError, ApiResult};
use crate::library;
use crate::state::AppState;

/// Browser and server on the same machine.
pub fn is_local(peer: Option<&ConnectInfo<SocketAddr>>, headers: &HeaderMap) -> bool {
    let Some(ConnectInfo(addr)) = peer else {
        return false;
    };
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let name = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => host.split(':').next().unwrap_or(""),
    };
    addr.ip().is_loopback() && matches!(name, "localhost" | "127.0.0.1" | "::1")
}

#[derive(Deserialize)]
pub struct OpenReq {
    /// Show in the file manager instead of opening.
    #[serde(default)]
    pub reveal: bool,
    /// Open in this added program instead of the default one.
    #[serde(default)]
    pub program: Option<String>,
}

fn file_uri(p: &FsPath) -> String {
    let s = p.to_string_lossy();
    let mut out = String::from("file://");
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn launch(path: &FsPath, reveal: bool) -> std::io::Result<()> {
    use std::process::{Command, Stdio};
    let spawn = |cmd: &mut Command| {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
    };
    if cfg!(windows) {
        // explorer.exe handles both and needs no shell quoting (unlike `cmd /C start`).
        let mut cmd = Command::new("explorer.exe");
        if reveal {
            cmd.arg(format!("/select,{}", path.display()));
        } else {
            cmd.arg(path);
        }
        spawn(&mut cmd)
    } else if cfg!(target_os = "macos") {
        let mut cmd = Command::new("open");
        if reveal {
            cmd.arg("-R");
        }
        spawn(cmd.arg(path))
    } else if reveal {
        // Freedesktop file managers select the file; otherwise open its folder.
        let shown = Command::new("dbus-send")
            .args([
                "--session",
                "--dest=org.freedesktop.FileManager1",
                "--type=method_call",
                "/org/freedesktop/FileManager1",
                "org.freedesktop.FileManager1.ShowItems",
            ])
            .arg(format!("array:string:{}", file_uri(path)))
            .arg("string:")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if shown {
            Ok(())
        } else {
            spawn(Command::new("xdg-open").arg(path.parent().unwrap_or(path)))
        }
    } else {
        spawn(Command::new("xdg-open").arg(path))
    }
}

pub async fn open_file(
    State(app): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(req): Json<OpenReq>,
) -> ApiResult<Json<serde_json::Value>> {
    if !is_local(peer.as_ref().map(|e| &e.0), &headers) {
        return Err(ApiError::Forbidden(
            "only possible in a browser on the computer Kramuri runs on".into(),
        ));
    }
    let (rel, file_type, status, lib_id): (String, String, String, i64) =
        sqlx::query_as("SELECT rel_path, file_type, status, library_id FROM file WHERE id = ?")
            .bind(id)
            .fetch_one(&app.db)
            .await?;
    // Program first: it must exist and open this type (some run macros handed to them).
    let launcher = match req.program.as_deref().filter(|_| !req.reveal) {
        Some(id) => {
            let settings = crate::apps::settings(&app.db).await?;
            let program = settings.program(id).ok_or(ApiError::NotFound)?.clone();
            if !program.extensions.contains(&crate::apps::extension(&rel)) {
                return Err(ApiError::bad_request(format!(
                    "{} does not open this file type",
                    program.name
                )));
            }
            Some(program)
        }
        None => None,
    };
    // Never start programs: unknown types could be executables or shortcuts.
    if !req.reveal && launcher.is_none() && matches!(file_type.as_str(), "unknown" | "zip") {
        return Err(ApiError::bad_request(
            "this file type cannot be opened from Kramuri; show it in the folder instead",
        ));
    }
    let lib = library::get(&app.db, lib_id).await?;
    if !lib.is_online() || status != "present" {
        return Err(ApiError::Conflict("file is not available".into()));
    }
    let path = lib.resolve(&rel).ok_or(ApiError::NotFound)?;
    let real: PathBuf =
        library::ensure_inside(&lib.root(), &path).map_err(|_| ApiError::NotFound)?;
    let reveal = req.reveal;
    tokio::task::spawn_blocking(move || match launcher {
        Some(l) => crate::apps::launch(&l, &real).map_err(|e| e.to_string()),
        None => launch(&real, reveal).map_err(|e| e.to_string()),
    })
    .await
    .map_err(anyhow::Error::from)?
    .map_err(|e| ApiError::Conflict(format!("starting the program: {e}")))?;
    tracing::info!("{} {}", if reveal { "revealed" } else { "opened" }, rel);
    Ok(Json(json!({})))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(host: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, host.parse().unwrap());
        h
    }

    #[test]
    fn only_localhost_on_loopback() {
        let lo = ConnectInfo("127.0.0.1:5000".parse::<SocketAddr>().unwrap());
        let lan = ConnectInfo("192.168.1.20:5000".parse::<SocketAddr>().unwrap());
        assert!(is_local(Some(&lo), &headers("localhost:8080")));
        assert!(is_local(Some(&lo), &headers("127.0.0.1:8080")));
        assert!(is_local(Some(&lo), &headers("[::1]:8080")));
        // Reverse proxy on the same host: loopback peer, public host name.
        assert!(!is_local(Some(&lo), &headers("kramuri.example.org")));
        assert!(!is_local(Some(&lan), &headers("localhost:8080")));
        assert!(!is_local(None, &headers("localhost")));
    }

    #[test]
    fn file_uris_are_encoded() {
        assert_eq!(
            file_uri(FsPath::new("/home/m/Laser Teile/ä.svg")),
            "file:///home/m/Laser%20Teile/%C3%A4.svg"
        );
    }
}
