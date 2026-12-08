//! Folder browser for choosing a library root: lists subdirectories of a server path, so
//! nobody has to type server paths blind. Only directory names are exposed, no files.
//! Behind the normal authentication.

use std::path::{Path, PathBuf};

use axum::Json;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::library;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct BrowseParams {
    pub path: Option<String>,
    #[serde(default)]
    pub hidden: bool,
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
}

const MAX_ENTRIES: usize = 2000;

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
    Query(p): Query<BrowseParams>,
) -> ApiResult<Json<Listing>> {
    let shortcuts = shortcuts();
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
    type Found = (Vec<(String, bool)>, bool, usize);
    let (mut names, truncated, files) =
        tokio::task::spawn_blocking(move || -> std::io::Result<Found> {
            let mut names = Vec::new();
            let mut truncated = false;
            let mut files = 0;
            for e in std::fs::read_dir(&dir2)? {
                let Ok(e) = e else { continue };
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
            Ok((names, truncated, files))
        })
        .await
        .map_err(anyhow::Error::from)?
        .map_err(|_| ApiError::bad_request("folder cannot be read (permissions?)"))?;
    names.sort_by_key(|(n, _)| n.to_lowercase());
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
        crumbs: crumbs(&dir),
    }))
}
