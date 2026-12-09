//! Folder browser for choosing a library root: lists subdirectories of a server path, so
//! nobody has to type server paths blind. Only directory names are exposed, no files –
//! except programs in program mode (choosing a program for "Open with"), which is only
//! for a browser on the server's machine. Behind the normal authentication.

use std::path::{Path, PathBuf};

use std::net::SocketAddr;

use axum::Extension;
use axum::Json;
use axum::extract::{ConnectInfo, Query, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::library;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct BrowseParams {
    pub path: Option<String>,
    #[serde(default)]
    pub hidden: bool,
    /// Also list programs (executables, `.app` bundles), to choose one.
    #[serde(default)]
    pub programs: bool,
}

#[derive(Serialize)]
pub struct DirEntry {
    pub name: String,
    pub path: String,
    /// Already the root of a library.
    pub library: Option<String>,
    /// Contains subfolders (the UI offers to open it).
    pub has_children: bool,
}

#[derive(Serialize)]
pub struct Shortcut {
    pub label: String,
    pub path: String,
}

#[derive(Serialize)]
pub struct Listing {
    pub path: String,
    pub parent: Option<String>,
    pub entries: Vec<DirEntry>,
    pub shortcuts: Vec<Shortcut>,
    /// Library whose root is this folder, if any.
    pub library: Option<String>,
    /// Inside the data directory (not allowed as library).
    pub is_data_dir: bool,
    pub truncated: bool,
    /// Path segments for the breadcrumb (platform-specific separators handled here).
    pub crumbs: Vec<Shortcut>,
    /// Files directly in this folder (shown so a folder without subfolders is clearly usable).
    pub files: usize,
    /// Program mode: programs directly in this folder.
    pub programs: Vec<Shortcut>,
}

const MAX_ENTRIES: usize = 2000;

/// Where programs usually are: Program Files, /Applications, AppImage folders.
fn program_shortcuts() -> Vec<Shortcut> {
    let var = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let mut dirs: Vec<(String, PathBuf)> = Vec::new();
    if cfg!(windows) {
        for k in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(p) = var(k) {
                dirs.push((p.display().to_string(), p));
            }
        }
        if let Some(l) = var("LOCALAPPDATA") {
            dirs.push(("AppData\\Local\\Programs".into(), l.join("Programs")));
        }
    } else if cfg!(target_os = "macos") {
        dirs.push(("/Applications".into(), "/Applications".into()));
        if let Some(h) = var("HOME") {
            dirs.push(("~/Applications".into(), h.join("Applications")));
        }
    } else {
        if let Some(h) = var("HOME") {
            for d in [
                "Applications",
                "AppImages",
                "appImages",
                "Downloads",
                ".local/bin",
            ] {
                dirs.push((format!("~/{d}"), h.join(d)));
            }
        }
        dirs.push(("/opt".into(), "/opt".into()));
        dirs.push(("/usr/bin".into(), "/usr/bin".into()));
    }
    dirs.into_iter()
        .filter(|(_, p)| p.is_dir())
        .map(|(label, p)| Shortcut {
            label,
            path: p.display().to_string(),
        })
        .collect()
}

fn shortcuts() -> Vec<Shortcut> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        // Drives and the usual user folders.
        for letter in b'A'..=b'Z' {
            let p = PathBuf::from(format!("{}:\\", letter as char));
            if p.is_dir() {
                out.push(Shortcut {
                    label: format!("{}:", letter as char),
                    path: p.display().to_string(),
                });
            }
        }
        if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
            for (label, p) in [
                ("~", home.clone()),
                ("Desktop", home.join("Desktop")),
                ("Dokumente", home.join("Documents")),
                ("Downloads", home.join("Downloads")),
            ] {
                if p.is_dir() {
                    out.push(Shortcut {
                        label: label.into(),
                        path: p.display().to_string(),
                    });
                }
            }
        }
        return out;
    }
    #[allow(unreachable_code)]
    let mut add = |label: &str, p: PathBuf| {
        if p.is_dir() && !out.iter().any(|s: &Shortcut| Path::new(&s.path) == p) {
            out.push(Shortcut {
                label: label.into(),
                path: p.display().to_string(),
            });
        }
    };
    // Typical mount points for libraries (the Docker docs use /libraries).
    add("/libraries", PathBuf::from("/libraries"));
    if let Some(home) = std::env::var_os("HOME") {
        add("~", PathBuf::from(home));
    }
    for p in ["/mnt", "/media", "/srv", "/data"] {
        add(p, PathBuf::from(p));
    }
    add("/", PathBuf::from("/"));
    out
}

/// `/home/user` → `/`, `home`, `user`; `C:\\Users` → `C:`, `Users`.
fn crumbs(dir: &Path) -> Vec<Shortcut> {
    let mut out: Vec<Shortcut> = dir
        .ancestors()
        .map(|p| Shortcut {
            label: p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| {
                    p.display()
                        .to_string()
                        .trim_end_matches(['\\', '/'])
                        .to_string()
                })
                .chars()
                .collect::<String>(),
            path: p.display().to_string(),
        })
        .collect();
    out.reverse();
    if let Some(first) = out.first_mut()
        && first.label.is_empty()
    {
        first.label = "/".into();
    }
    out
}

pub async fn browse(
    State(app): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Query(p): Query<BrowseParams>,
) -> ApiResult<Json<Listing>> {
    let programs = p.programs;
    if programs && !super::local::is_local(peer.as_ref().map(|e| &e.0), &headers) {
        return Err(ApiError::Forbidden(
            "only possible in a browser on the computer Kramuri runs on".into(),
        ));
    }
    let mut shortcuts = shortcuts();
    if programs {
        let mut ps = program_shortcuts();
        ps.append(&mut shortcuts);
        shortcuts = ps;
    }
    let requested = match p.path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => PathBuf::from(s),
        None => PathBuf::from(
            &shortcuts
                .first()
                .map(|s| s.path.clone())
                .unwrap_or_else(|| "/".into()),
        ),
    };
    if !requested.is_absolute() {
        return Err(ApiError::bad_request("path must be absolute"));
    }
    let dir = crate::library::canonicalize(&requested)
        .map_err(|_| ApiError::bad_request("folder does not exist or is not accessible"))?;
    if !dir.is_dir() {
        return Err(ApiError::bad_request("not a folder"));
    }
    let libs = library::list(&app.db).await?;
    let lib_at = |p: &Path| {
        libs.iter()
            .find(|l| Path::new(&l.root_path) == p)
            .map(|l| l.name.clone())
    };
    let hidden = p.hidden;
    let dir2 = dir.clone();
    type Found = (Vec<(String, bool)>, bool, usize, Vec<String>);
    let (mut names, truncated, files, mut program_names) =
        tokio::task::spawn_blocking(move || -> std::io::Result<Found> {
            let mut names = Vec::new();
            let mut program_names = Vec::new();
            let mut truncated = false;
            let mut files = 0;
            for e in std::fs::read_dir(&dir2)? {
                let Ok(e) = e else { continue };
                if programs && crate::apps::is_program(&e.path()) {
                    if let Some(n) = e.file_name().to_str()
                        && (hidden || !n.starts_with('.'))
                    {
                        program_names.push(n.to_string());
                    }
                    continue;
                }
                // Follows symlinks: a linked NAS folder is a normal choice.
                if !e.path().is_dir() {
                    files += 1;
                    continue;
                }
                let Some(name) = e.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                if !hidden && name.starts_with('.') {
                    continue;
                }
                if names.len() >= MAX_ENTRIES {
                    truncated = true;
                    break;
                }
                let has_children = std::fs::read_dir(e.path())
                    .map(|rd| {
                        rd.flatten().any(|c| {
                            c.path().is_dir()
                                && (hidden || !c.file_name().to_string_lossy().starts_with('.'))
                        })
                    })
                    .unwrap_or(false);
                names.push((name, has_children));
            }
            Ok((names, truncated, files, program_names))
        })
        .await
        .map_err(anyhow::Error::from)?
        .map_err(|_| ApiError::bad_request("folder cannot be read (permissions?)"))?;
    names.sort_by_key(|(n, _)| n.to_lowercase());
    program_names.sort_by_key(|n| n.to_lowercase());
    let own: Vec<PathBuf> = app
        .own_dirs()
        .iter()
        .filter_map(|d| crate::library::canonicalize(d).ok())
        .collect();
    Ok(Json(Listing {
        parent: dir.parent().map(|p| p.display().to_string()),
        entries: names
            .into_iter()
            .map(|(name, has_children)| {
                let path = dir.join(&name);
                DirEntry {
                    library: lib_at(&path),
                    path: path.display().to_string(),
                    name,
                    has_children,
                }
            })
            .collect(),
        shortcuts,
        library: lib_at(&dir),
        is_data_dir: own.iter().any(|d| dir.starts_with(d)),
        path: dir.display().to_string(),
        truncated,
        files,
        programs: program_names
            .into_iter()
            .map(|n| Shortcut {
                path: dir.join(&n).display().to_string(),
                label: n,
            })
            .collect(),
        crumbs: crumbs(&dir),
    }))
}
