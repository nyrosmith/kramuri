pub mod auto;
pub mod grouping;
pub mod preview;

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result};
use globset::{Glob, GlobSet, GlobSetBuilder};
use serde::Serialize;

use crate::db::{Db, now};
use grouping::{FolderStrategies, Strategy};

pub const DEFAULT_IGNORES: &[&str] = &[".*", ".git"];

#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
pub struct Library {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub root_path: String,
    /// Stored form; the API exposes `strategy()` instead.
    #[serde(skip)]
    pub grouping: String,
    #[serde(skip)]
    pub grouping_subfolders: i64,
    #[serde(skip)]
    pub ignore_patterns: String,
    pub status: String,
    pub init_phase: String,
    pub last_scan_at: Option<i64>,
    pub last_error: Option<String>,
    pub created_at: i64,
    /// Folder names become tags (opt-in).
    pub folder_tags: bool,
    #[serde(skip)]
    pub folder_tag_ignores: String,
    /// JSON of the last scan's counts (migration 0007); exposed parsed in the API.
    #[serde(skip)]
    pub last_scan_report: Option<String>,
}

impl Library {
    pub fn folder_tag_ignores(&self) -> Vec<String> {
        serde_json::from_str(&self.folder_tag_ignores).unwrap_or_default()
    }

    pub fn is_managed(&self) -> bool {
        self.kind == "managed"
    }
    pub fn is_online(&self) -> bool {
        self.status == "online"
    }
    pub fn root(&self) -> PathBuf {
        PathBuf::from(&self.root_path)
    }
    pub fn ignores(&self) -> Vec<String> {
        serde_json::from_str(&self.ignore_patterns).unwrap_or_default()
    }
    pub fn strategy(&self) -> Strategy {
        Strategy::from_db(&self.grouping, self.grouping_subfolders).unwrap_or(Strategy::Stem)
    }

    /// Absolute path of a file in this library. `None` if the relative path is unsafe.
    pub fn resolve(&self, rel_path: &str) -> Option<PathBuf> {
        resolve_within(&self.root(), rel_path)
    }
}

/// Joins a relative, `/`-separated path onto `root`, rejecting anything that could escape
/// it (absolute paths, `..`, drive prefixes, NUL). Symlinks are checked by the caller
/// via [`ensure_inside`] when the file is actually opened.
pub fn resolve_within(root: &Path, rel_path: &str) -> Option<PathBuf> {
    if rel_path.is_empty() || rel_path.contains('\0') || rel_path.contains('\\') {
        return None;
    }
    let rel = Path::new(rel_path);
    let mut out = root.to_path_buf();
    for c in rel.components() {
        match c {
            Component::Normal(p) => out.push(p),
            _ => return None,
        }
    }
    Some(out)
}

/// Verifies that an existing path, after resolving symlinks, is inside `root`.
/// Real path in the form users know. `dunce` already turns `\\?\C:\x` into `C:\x`, but
/// keeps network paths as `\\?\UNC\nas\share`, which Explorer and file dialogs reject.
/// Plain `\\nas\share` works everywhere (std adds the verbatim prefix for long paths).
pub fn canonicalize(path: impl AsRef<Path>) -> std::io::Result<PathBuf> {
    dunce::canonicalize(path).map(strip_unc_verbatim)
}

/// `\\?\UNC\nas\share\x` → `\\nas\share\x`; other paths unchanged.
pub fn strip_unc_verbatim(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|s| s.strip_prefix(r"\\?\UNC\")) {
        Some(rest) => PathBuf::from(format!(r"\\{rest}")),
        None => path,
    }
}

pub fn ensure_inside(root: &Path, path: &Path) -> Result<PathBuf> {
    let root = canonicalize(root).context("library root not accessible")?;
    let real = canonicalize(path).context("file not accessible")?;
    anyhow::ensure!(real.starts_with(&root), "path escapes library root");
    Ok(real)
}

/// Ignore pattern that matches exactly this file (root-anchored, glob characters escaped).
pub fn exact_ignore_pattern(rel_path: &str) -> String {
    let mut out = String::from("/");
    for c in rel_path.chars() {
        match c {
            // Unix globs treat a backslash as an escape; Windows names cannot contain one.
            '\\' if cfg!(not(windows)) => out.push_str("\\\\"),
            '*' | '?' | '[' | ']' | '{' | '}' => {
                out.push('[');
                out.push(c);
                out.push(']');
            }
            _ => out.push(c),
        }
    }
    out
}

/// System junk that is never indexed, whatever the library's patterns say. macOS leaves
/// `.DS_Store` files (copied to Windows or Linux also as `(1).DS_Store`).
fn is_system_junk(name: &str) -> bool {
    name.ends_with(".DS_Store")
}

/// Ignore patterns: a pattern without `/` matches any single path component (file or
/// folder name, at any depth); a pattern with `/` matches the relative path. A leading `/`
/// anchors a pattern to the library root (as in `.gitignore`), so `/a.svg` is only the
/// file in the root folder.
pub struct IgnoreMatcher {
    names: GlobSet,
    paths: GlobSet,
}

impl IgnoreMatcher {
    pub fn new(patterns: &[String]) -> Result<Self> {
        let mut names = GlobSetBuilder::new();
        let mut paths = GlobSetBuilder::new();
        for p in patterns {
            let p = p.trim();
            let anchored = p.starts_with('/');
            let p = p.trim_start_matches('/');
            if p.is_empty() {
                continue;
            }
            let glob = Glob::new(p).with_context(|| format!("invalid ignore pattern {p:?}"))?;
            if anchored || p.contains('/') {
                paths.add(glob);
            } else {
                names.add(glob);
            }
        }
        Ok(Self {
            names: names.build()?,
            paths: paths.build()?,
        })
    }

    /// `rel_path` is `/`-separated; `name` is its last component.
    pub fn is_ignored(&self, rel_path: &str, name: &str) -> bool {
        is_system_junk(name) || self.names.is_match(name) || self.paths.is_match(rel_path)
    }

    /// The file or one of its folders is ignored (what a scan would skip).
    pub fn is_ignored_path(&self, rel_path: &str) -> bool {
        let mut end = 0;
        rel_path.split('/').any(|part| {
            end += part.len();
            let hit = self.is_ignored(&rel_path[..end], part);
            end += 1;
            hit
        })
    }
}

pub fn validate_ignores(patterns: &[String]) -> Result<()> {
    IgnoreMatcher::new(patterns).map(|_| ())
}

pub async fn get(db: &Db, id: i64) -> Result<Library, sqlx::Error> {
    sqlx::query_as("SELECT * FROM library WHERE id = ?")
        .bind(id)
        .fetch_one(db)
        .await
}

pub async fn list(db: &Db) -> Result<Vec<Library>, sqlx::Error> {
    sqlx::query_as("SELECT * FROM library ORDER BY kind = 'managed', name COLLATE NOCASE")
        .fetch_all(db)
        .await
}

pub async fn managed(db: &Db) -> Result<Library, sqlx::Error> {
    sqlx::query_as("SELECT * FROM library WHERE kind = 'managed'")
        .fetch_one(db)
        .await
}

/// Creates the managed library on first start and keeps its root in sync with the config.
pub async fn ensure_managed(db: &Db, root: &Path) -> Result<Library> {
    let root = root.display().to_string();
    let existing: Option<Library> = sqlx::query_as("SELECT * FROM library WHERE kind = 'managed'")
        .fetch_optional(db)
        .await?;
    match existing {
        Some(lib) if lib.root_path == root => Ok(lib),
        Some(lib) => {
            tracing::warn!(
                "upload folder changed from {} to {}: copy the uploads over if you have not; \
                 until the new folder contains them, uploads are shown as offline",
                lib.root_path,
                root
            );
            sqlx::query("UPDATE library SET root_path = ? WHERE id = ?")
                .bind(&root)
                .bind(lib.id)
                .execute(db)
                .await?;
            Ok(get(db, lib.id).await?)
        }
        None => {
            let id = sqlx::query(
                "INSERT INTO library (name, kind, root_path, grouping, ignore_patterns, init_phase, created_at)
                 VALUES ('Uploads', 'managed', ?, 'folder', ?, 'ready', ?)",
            )
            .bind(&root)
            .bind(serde_json::to_string(DEFAULT_IGNORES)?)
            .bind(now())
            .execute(db)
            .await?
            .last_insert_rowid();
            Ok(get(db, id).await?)
        }
    }
}

pub struct NewLibrary {
    pub name: String,
    pub root_path: String,
    pub grouping: Strategy,
    pub ignore_patterns: Vec<String>,
}

pub async fn create(db: &Db, new: NewLibrary) -> Result<Library> {
    validate_ignores(&new.ignore_patterns)?;
    let id = sqlx::query(
        "INSERT INTO library (name, kind, root_path, grouping, grouping_subfolders, ignore_patterns, created_at)
         VALUES (?, 'external', ?, ?, ?, ?, ?)",
    )
    .bind(&new.name)
    .bind(&new.root_path)
    .bind(new.grouping.to_db().0)
    .bind(new.grouping.to_db().1)
    .bind(serde_json::to_string(&new.ignore_patterns)?)
    .bind(now())
    .execute(db)
    .await?
    .last_insert_rowid();
    Ok(get(db, id).await?)
}

pub async fn folder_strategies(db: &Db, lib: &Library) -> Result<FolderStrategies, sqlx::Error> {
    with_files(db, lib, folder_overrides(db, lib).await?, false).await
}

/// Library default and folder overrides only, without any files (enough to tell which
/// strategy applies where, not to compute group keys).
pub async fn folder_overrides(db: &Db, lib: &Library) -> Result<FolderStrategies, sqlx::Error> {
    let rows: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT folder, grouping, subfolders FROM library_folder_grouping WHERE library_id = ?",
    )
    .bind(lib.id)
    .fetch_all(db)
    .await?;
    Ok(FolderStrategies::new(lib.strategy()).with_overrides(
        rows.into_iter()
            .filter_map(|(f, g, sub)| Strategy::from_db(&g, sub).map(|s| (f, s)))
            .collect(),
    ))
}

/// Notes the library's files: all of them with `all` or when tree/auto is in use,
/// otherwise only FreeCAD documents.
pub async fn with_files(
    db: &Db,
    lib: &Library,
    mut out: FolderStrategies,
    all: bool,
) -> Result<FolderStrategies, sqlx::Error> {
    // Tree and auto need every file, otherwise FreeCAD documents suffice.
    let sql = if all || out.uses_tree() {
        "SELECT rel_path FROM file WHERE library_id = ?"
    } else {
        "SELECT rel_path FROM file WHERE library_id = ? AND file_type = 'fcstd'"
    };
    let paths: Vec<String> = sqlx::query_scalar(sql).bind(lib.id).fetch_all(db).await?;
    paths.iter().for_each(|d| out.note_file(d));
    Ok(out)
}

fn removal_key(lib_id: i64) -> String {
    format!("removing_library.{lib_id}")
}

/// Removal requested but not finished yet (runs in the background, survives restarts).
pub async fn removal_pending(db: &Db, lib_id: i64) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM instance_setting WHERE key = ?)")
        .bind(removal_key(lib_id))
        .fetch_one(db)
        .await
}

pub async fn mark_removal(db: &Db, lib_id: i64, pending: bool) -> Result<(), sqlx::Error> {
    let q = if pending {
        "INSERT OR REPLACE INTO instance_setting (key, value) VALUES (?, '1')"
    } else {
        "DELETE FROM instance_setting WHERE key = ?"
    };
    sqlx::query(q).bind(removal_key(lib_id)).execute(db).await?;
    Ok(())
}

/// Libraries whose removal was interrupted (process ended before it finished).
pub async fn pending_removals(db: &Db) -> Result<Vec<i64>, sqlx::Error> {
    let keys: Vec<String> =
        sqlx::query_scalar("SELECT key FROM instance_setting WHERE key LIKE 'removing_library.%'")
            .fetch_all(db)
            .await?;
    Ok(keys
        .iter()
        .filter_map(|k| k.rsplit('.').next()?.parse().ok())
        .collect())
}

/// Whether the library root is reachable. An empty root directory of a library that has
/// indexed files counts as unreachable: that is what an unmounted NAS mount point looks like.
pub async fn check_online(db: &Db, lib: &Library) -> bool {
    let root = lib.root();
    let probe = tokio::task::spawn_blocking(move || -> Option<bool> {
        let mut rd = std::fs::read_dir(&root).ok()?;
        Some(rd.next().is_some())
    });
    // A share that stopped answering can block a directory read for minutes: no answer
    // in time counts as unreachable.
    let has_entries = tokio::time::timeout(std::time::Duration::from_secs(15), probe)
        .await
        .ok()
        .and_then(|r| r.ok())
        .flatten();
    match has_entries {
        None => false,
        Some(true) => true,
        Some(false) => {
            // Also for the managed library: an empty, freshly configured upload folder must
            // not turn all uploads into missing files.
            let present: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM file WHERE library_id = ? AND status = 'present'",
            )
            .bind(lib.id)
            .fetch_one(db)
            .await
            .unwrap_or(0);
            present == 0
        }
    }
}

pub async fn set_status(db: &Db, id: i64, status: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE library SET status = ? WHERE id = ?")
        .bind(status)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn set_phase(db: &Db, id: i64, phase: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE library SET init_phase = ? WHERE id = ?")
        .bind(phase)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {

    #[test]
    fn unc_verbatim_prefix_is_stripped() {
        assert_eq!(
            strip_unc_verbatim(PathBuf::from(r"\\?\UNC\nas\freigabe\Laser")),
            PathBuf::from(r"\\nas\freigabe\Laser")
        );
        for p in [r"C:\Laser", "/home/user/Laser", r"\\nas\freigabe"] {
            assert_eq!(strip_unc_verbatim(PathBuf::from(p)), PathBuf::from(p));
        }
    }

    use super::*;

    #[test]
    fn resolve_rejects_traversal() {
        let root = Path::new("/lib");
        assert_eq!(
            resolve_within(root, "a/b.svg"),
            Some(PathBuf::from("/lib/a/b.svg"))
        );
        assert_eq!(resolve_within(root, "../etc/passwd"), None);
        assert_eq!(resolve_within(root, "a/../../x"), None);
        assert_eq!(resolve_within(root, "/etc/passwd"), None);
        assert_eq!(resolve_within(root, "a\\..\\b"), None);
        assert_eq!(resolve_within(root, ""), None);
        assert_eq!(resolve_within(root, "./a"), None);
    }

    #[test]
    fn ignore_patterns() {
        let m = IgnoreMatcher::new(&[
            ".*".to_string(),
            "*.bak".to_string(),
            "archiv/**".to_string(),
        ])
        .unwrap();
        assert!(m.is_ignored(".git", ".git"));
        assert!(m.is_ignored("a/.hidden/x.svg", ".hidden"));
        assert!(m.is_ignored("a/b.bak", "b.bak"));
        assert!(m.is_ignored("archiv/alt.svg", "alt.svg"));
        assert!(!m.is_ignored("a/b.svg", "b.svg"));
        assert!(!m.is_ignored("x/archiv/alt.svg", "alt.svg"));
        assert!(m.is_ignored("a/(1).DS_Store", "(1).DS_Store"));
        assert!(
            IgnoreMatcher::new(&[])
                .unwrap()
                .is_ignored("x/.DS_Store", ".DS_Store")
        );
        assert!(m.is_ignored_path("a/.hidden/x.svg"));
        assert!(m.is_ignored_path("archiv/alt.svg"));
        assert!(!m.is_ignored_path("a/b.svg"));
    }

    #[test]
    fn exact_patterns_match_only_their_file() {
        for rel in [
            "fox.svg",
            "Tiere/Fuchs [v2]/fox*.svg",
            "a/{b}/c?.stl",
            "odd\\name.svg",
        ] {
            let m = IgnoreMatcher::new(&[exact_ignore_pattern(rel)]).unwrap();
            let name = rel.rsplit('/').next().unwrap();
            assert!(m.is_ignored(rel, name), "{rel}");
            assert!(!m.is_ignored(&format!("x/{rel}"), name), "{rel}");
        }
        let m = IgnoreMatcher::new(&[exact_ignore_pattern("Tiere/fox*.svg")]).unwrap();
        assert!(!m.is_ignored("Tiere/foxes.svg", "foxes.svg"));
    }
}
