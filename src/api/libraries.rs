use std::collections::BTreeSet;
use std::path::Path;

use axum::Json;
use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiResult};
use crate::indexer::InventoryProgress;
use crate::library::grouping::{self, Strategy};
use crate::library::{self, DEFAULT_IGNORES, Library, NewLibrary};
use crate::state::AppState;

#[derive(Serialize)]
pub struct LibraryDto {
    #[serde(flatten)]
    pub lib: Library,
    pub grouping: Strategy,
    /// Removal requested and still running in the background.
    pub removing: bool,
    /// Folders with their own grouping (the library default does not apply there).
    pub folder_overrides: i64,
    /// Counts of the last scan (new, changed, moved, missing, restored, expired, seconds).
    pub last_scan: Option<serde_json::Value>,
    /// Queued: the library whose scan runs meanwhile.
    pub waiting_for: Option<String>,
    pub ignore_patterns: Vec<String>,
    pub folder_tag_ignores: Vec<String>,
    /// Automatic tag assignments on designs of this library.
    pub auto_tag_count: i64,
    pub stats: LibraryStats,
    pub inventory: InventoryProgress,
}

#[derive(Serialize, Default, sqlx::FromRow)]
pub struct LibraryStats {
    pub files: i64,
    pub present: i64,
    pub missing: i64,
    pub hashed: i64,
    pub previews_done: i64,
    pub previews_failed: i64,
    /// Previews still to be made.
    pub previews_pending: i64,
    pub file_errors: i64,
    pub designs: i64,
    /// Size of the present files.
    pub bytes: i64,
}

pub async fn stats(app: &AppState, id: i64) -> Result<LibraryStats, sqlx::Error> {
    sqlx::query_as(
        "SELECT
            COUNT(*) AS files,
            COALESCE(SUM(CASE WHEN f.status = 'present' THEN f.size END), 0) AS bytes,
            COALESCE(SUM(f.status = 'present'), 0) AS present,
            COALESCE(SUM(f.status = 'missing'), 0) AS missing,
            COALESCE(SUM(f.status = 'present' AND (f.hash IS NOT NULL OR f.error IS NOT NULL)), 0) AS hashed,
            COALESCE(SUM(f.status = 'present' AND p.status IS NOT NULL AND p.status != 'pending'), 0) AS previews_done,
            COALESCE(SUM(p.status = 'failed' AND NOT EXISTS (SELECT 1 FROM problem_ack a
                WHERE a.file_id = f.id AND a.kind = 'preview' AND a.reason = COALESCE(p.reason, ''))), 0)
                AS previews_failed,
            COALESCE(SUM(f.status = 'present' AND p.status = 'pending'), 0) AS previews_pending,
            COALESCE(SUM(f.error IS NOT NULL AND NOT EXISTS (SELECT 1 FROM problem_ack a
                WHERE a.file_id = f.id AND a.kind = 'read' AND a.reason = f.error)), 0) AS file_errors,
            COUNT(DISTINCT f.design_id) AS designs
         FROM file f LEFT JOIN preview p ON p.file_id = f.id
         WHERE f.library_id = ?",
    )
    .bind(id)
    .fetch_one(&app.db)
    .await
}

async fn to_dto(app: &AppState, lib: Library) -> ApiResult<LibraryDto> {
    // The managed library's root may be relative to the working directory (`./data/managed`);
    // shown absolute like every other library.
    let mut lib = lib;
    if lib.is_managed() {
        lib.root_path = library::strip_unc_verbatim(
            std::path::absolute(&lib.root_path).unwrap_or_else(|_| lib.root_path.clone().into()),
        )
        .display()
        .to_string();
    }
    Ok(LibraryDto {
        ignore_patterns: lib.ignores(),
        folder_tag_ignores: lib.folder_tag_ignores(),
        auto_tag_count: crate::folder_tags::auto_count(app, lib.id).await?,
        stats: stats(app, lib.id).await?,
        inventory: app.indexer.progress(lib.id),
        grouping: lib.strategy(),
        removing: library::removal_pending(&app.db, lib.id).await?,
        last_scan: lib
            .last_scan_report
            .as_deref()
            .and_then(|r| serde_json::from_str(r).ok()),
        waiting_for: match app.indexer.running_scan_id() {
            Some(running) if running != lib.id && app.indexer.progress(lib.id).queued => {
                library::get(&app.db, running).await.ok().map(|l| l.name)
            }
            _ => None,
        },
        folder_overrides: sqlx::query_scalar(
            "SELECT COUNT(*) FROM library_folder_grouping WHERE library_id = ? AND folder != ''",
        )
        .bind(lib.id)
        .fetch_one(&app.db)
        .await?,
        lib,
    })
}

pub async fn list(State(app): State<AppState>) -> ApiResult<Json<Vec<LibraryDto>>> {
    let mut out = Vec::new();
    for lib in library::list(&app.db).await? {
        out.push(to_dto(&app, lib).await?);
    }
    Ok(Json(out))
}

pub async fn get(
    State(app): State<AppState>,
    UrlPath(id): UrlPath<i64>,
) -> ApiResult<Json<LibraryDto>> {
    let lib = library::get(&app.db, id).await?;
    Ok(Json(to_dto(&app, lib).await?))
}

#[derive(Deserialize)]
pub struct CreateLibrary {
    pub name: String,
    pub root_path: String,
    pub grouping: Option<Strategy>,
    pub ignore_patterns: Option<Vec<String>>,
}

fn validate_root(app: &AppState, root: &str) -> ApiResult<String> {
    let p = Path::new(root.trim());
    if !p.is_absolute() {
        return Err(ApiError::bad_request("path must be absolute"));
    }
    let canon = crate::library::canonicalize(p)
        .map_err(|_| ApiError::bad_request("path does not exist or is not accessible"))?;
    if !canon.is_dir() {
        return Err(ApiError::bad_request("path is not a directory"));
    }
    for own in app.own_dirs() {
        if let Ok(own) = crate::library::canonicalize(&own)
            && (canon.starts_with(&own) || own.starts_with(&canon))
        {
            return Err(ApiError::bad_request(
                "path must not contain or be inside the data directory",
            ));
        }
    }
    Ok(canon.display().to_string())
}

/// `whole` is a per-folder correction; as library default it would make one design.
fn validate_library_grouping(g: Option<Strategy>) -> ApiResult<()> {
    if g == Some(Strategy::Whole) {
        return Err(ApiError::bad_request(
            "\"whole\" can only be set for a folder",
        ));
    }
    Ok(())
}

fn validate_ignores(patterns: &[String]) -> ApiResult<()> {
    library::validate_ignores(patterns).map_err(|e| ApiError::bad_request(e.to_string()))
}

pub async fn create(
    State(app): State<AppState>,
    Json(req): Json<CreateLibrary>,
) -> ApiResult<Json<LibraryDto>> {
    let name = req.name.trim();
    if name.is_empty() {
        return Err(ApiError::bad_request("name must not be empty"));
    }
    let root = validate_root(&app, &req.root_path)?;
    validate_library_grouping(req.grouping)?;
    let ignores = req
        .ignore_patterns
        .unwrap_or_else(|| DEFAULT_IGNORES.iter().map(|s| s.to_string()).collect());
    validate_ignores(&ignores)?;
    let lib = library::create(
        &app.db,
        NewLibrary {
            name: name.to_string(),
            root_path: root,
            grouping: req.grouping.unwrap_or(Strategy::Auto),
            ignore_patterns: ignores,
        },
    )
    .await?;
    app.indexer.request_scan(lib.id);
    crate::indexer::refresh_watches(&app).await;
    Ok(Json(to_dto(&app, lib).await?))
}

#[derive(Deserialize)]
pub struct UpdateLibrary {
    pub folder_tags: Option<bool>,
    pub folder_tag_ignores: Option<Vec<String>>,
    pub name: Option<String>,
    pub root_path: Option<String>,
    pub grouping: Option<Strategy>,
    pub ignore_patterns: Option<Vec<String>>,
}

pub async fn update(
    State(app): State<AppState>,
    UrlPath(id): UrlPath<i64>,
    Json(req): Json<UpdateLibrary>,
) -> ApiResult<Json<LibraryDto>> {
    let lib = library::get(&app.db, id).await?;
    let mut rescan = false;
    if let Some(name) = req.name {
        let name = name.trim();
        if name.is_empty() {
            return Err(ApiError::bad_request("name must not be empty"));
        }
        sqlx::query("UPDATE library SET name = ? WHERE id = ?")
            .bind(name)
            .bind(id)
            .execute(&app.db)
            .await?;
    }
    if let Some(root) = req.root_path {
        if lib.is_managed() {
            return Err(ApiError::bad_request("the managed library cannot be moved"));
        }
        let root = validate_root(&app, &root)?;
        if root != lib.root_path {
            sqlx::query("UPDATE library SET root_path = ? WHERE id = ?")
                .bind(&root)
                .bind(id)
                .execute(&app.db)
                .await?;
            rescan = true;
        }
    }
    if let Some(ignores) = req.ignore_patterns {
        validate_ignores(&ignores)?;
        sqlx::query("UPDATE library SET ignore_patterns = ? WHERE id = ?")
            .bind(serde_json::to_string(&ignores).map_err(anyhow::Error::from)?)
            .bind(id)
            .execute(&app.db)
            .await?;
        rescan = true;
    }
    validate_library_grouping(req.grouping)?;
    if let Some(g) = req.grouping
        && g != lib.strategy()
        && !lib.is_managed()
    {
        sqlx::query("UPDATE library SET grouping = ?, grouping_subfolders = ? WHERE id = ?")
            .bind(g.to_db().0)
            .bind(g.to_db().1)
            .bind(id)
            .execute(&app.db)
            .await?;
        let lib = library::get(&app.db, id).await?;
        let app2 = app.clone();
        crate::state::detached(async move {
            let _scan = app2
                .indexer
                .lock_scans(format!("change grouping of library {}", lib.name))
                .await;
            crate::design::regroup_library(&app2, &lib).await
        })
        .await?;
    }
    let mut tags_changed = false;
    if let Some(ignores) = req.folder_tag_ignores {
        let mut norm: Vec<String> = ignores
            .iter()
            .map(|t| crate::tags::normalize(t))
            .filter(|t| !t.is_empty())
            .collect();
        norm.sort();
        norm.dedup();
        sqlx::query("UPDATE library SET folder_tag_ignores = ? WHERE id = ?")
            .bind(serde_json::to_string(&norm).map_err(anyhow::Error::from)?)
            .bind(id)
            .execute(&app.db)
            .await?;
        tags_changed = true;
    }
    if let Some(on) = req.folder_tags {
        sqlx::query("UPDATE library SET folder_tags = ? WHERE id = ?")
            .bind(on)
            .bind(id)
            .execute(&app.db)
            .await?;
        tags_changed = true;
    }
    if tags_changed {
        crate::folder_tags::sync_library(&app, id).await?;
    }
    if rescan {
        app.indexer.request_scan(id);
        crate::indexer::refresh_watches(&app).await;
    }
    let lib = library::get(&app.db, id).await?;
    Ok(Json(to_dto(&app, lib).await?))
}

#[derive(Serialize)]
pub struct FolderDto {
    pub folder: String,
    pub effective: Strategy,
    #[serde(rename = "override")]
    pub override_: Option<Strategy>,
    pub files: i64,
    /// A setting for a folder that no longer exists (e.g. renamed while it could not be
    /// matched unambiguously). Can be reassigned or deleted.
    pub orphaned: bool,
}

/// All folders that contain indexed files, with their effective grouping strategy.
pub async fn folders(
    State(app): State<AppState>,
    UrlPath(id): UrlPath<i64>,
) -> ApiResult<Json<Vec<FolderDto>>> {
    let lib = library::get(&app.db, id).await?;
    let strategies = library::folder_strategies(&app.db, &lib).await?;
    let paths: Vec<String> = sqlx::query_scalar("SELECT rel_path FROM file WHERE library_id = ?")
        .bind(id)
        .fetch_all(&app.db)
        .await?;
    let mut counts: std::collections::BTreeMap<String, i64> = Default::default();
    for p in &paths {
        let (dir, _) = grouping::split_rel(p);
        *counts.entry(dir.to_string()).or_default() += 1;
    }
    // Include parent folders without direct files, so overrides can be set on them.
    let mut all: BTreeSet<String> = counts.keys().cloned().collect();
    for dir in counts.keys() {
        let mut d = dir.as_str();
        while let Some(i) = d.rfind('/') {
            d = &d[..i];
            all.insert(d.to_string());
        }
    }
    all.insert(String::new());
    all.extend(strategies.overrides.keys().cloned());
    let online = lib.is_online();
    Ok(Json(
        all.into_iter()
            .map(|folder| FolderDto {
                effective: strategies.for_dir(&folder),
                override_: strategies.overrides.get(&folder).copied(),
                files: counts.get(&folder).copied().unwrap_or(0),
                orphaned: online
                    && !folder.is_empty()
                    && strategies.overrides.contains_key(&folder)
                    && !lib.resolve(&folder).is_some_and(|p| p.is_dir()),
                folder,
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
pub struct FolderGrouping {
    pub folder: String,
    pub grouping: Option<Strategy>,
    /// Answer with the design this file belongs to after regrouping (correction from a
    /// design page, whose design may have been merged away).
    pub file_id: Option<i64>,
}

pub async fn set_folder_grouping(
    State(app): State<AppState>,
    UrlPath(id): UrlPath<i64>,
    Json(req): Json<FolderGrouping>,
) -> ApiResult<Json<serde_json::Value>> {
    let lib = library::get(&app.db, id).await?;
    if lib.is_managed() {
        return Err(ApiError::bad_request(
            "grouping of the managed library is fixed",
        ));
    }
    let folder = req.folder.trim_matches('/').to_string();
    match req.grouping {
        Some(g) => {
            sqlx::query(
                "INSERT INTO library_folder_grouping (library_id, folder, grouping, subfolders) VALUES (?, ?, ?, ?)
                 ON CONFLICT (library_id, folder) DO UPDATE SET grouping = excluded.grouping, subfolders = excluded.subfolders",
            )
            .bind(id)
            .bind(&folder)
            .bind(g.to_db().0)
            .bind(g.to_db().1)
            .execute(&app.db)
            .await?;
        }
        None => {
            sqlx::query("DELETE FROM library_folder_grouping WHERE library_id = ? AND folder = ?")
                .bind(id)
                .bind(&folder)
                .execute(&app.db)
                .await?;
        }
    }
    let app2 = app.clone();
    let touched = crate::state::detached(async move {
        let _scan = app2
            .indexer
            .lock_scans(format!("set folder grouping in library {}", lib.name))
            .await;
        crate::design::regroup_library(&app2, &lib).await
    })
    .await?;
    let design_id: Option<i64> = match req.file_id {
        Some(fid) => {
            sqlx::query_scalar("SELECT design_id FROM file WHERE id = ?")
                .bind(fid)
                .fetch_optional(&app.db)
                .await?
        }
        None => None,
    };
    Ok(Json(
        serde_json::json!({ "designs_touched": touched.len(), "design_id": design_id }),
    ))
}

#[derive(Deserialize)]
pub struct FolderGroupingDiffReq {
    pub folder: String,
    /// `None` = back to the setting of the parent folder.
    pub grouping: Option<Strategy>,
}

/// Designs of a folder now and with another grouping setting (nothing is written).
pub async fn folder_grouping_diff(
    State(app): State<AppState>,
    UrlPath(id): UrlPath<i64>,
    Json(req): Json<FolderGroupingDiffReq>,
) -> ApiResult<Json<library::preview::FolderDiff>> {
    let lib = library::get(&app.db, id).await?;
    if lib.is_managed() {
        return Err(ApiError::bad_request(
            "grouping of the managed library is fixed",
        ));
    }
    let folder = req.folder.trim_matches('/').to_string();
    let mut strategies = library::with_files(
        &app.db,
        &lib,
        library::folder_overrides(&app.db, &lib).await?,
        true,
    )
    .await?;
    match req.grouping {
        Some(g) if folder.is_empty() => strategies.default = g,
        Some(g) => {
            strategies.overrides.insert(folder.clone(), g);
        }
        None => {
            strategies.overrides.remove(&folder);
        }
    }
    let rows: Vec<(i64, String, i64, String, String)> = sqlx::query_as(
        "SELECT f.id, f.rel_path, f.design_id, f.assignment, d.name
         FROM file f JOIN design d ON d.id = f.design_id
         WHERE f.library_id = ? AND (?2 = '' OR f.rel_path LIKE ?2 || '/%' ESCAPE '\\')",
    )
    .bind(id)
    .bind(like_escape(&folder))
    .fetch_all(&app.db)
    .await?;
    let mut names = std::collections::HashMap::new();
    let files: Vec<library::preview::DiffFile> = rows
        .into_iter()
        // LIKE is case-insensitive for ASCII; the folder is matched exactly here.
        .filter(|(_, rel, ..)| {
            folder.is_empty()
                || rel
                    .strip_prefix(folder.as_str())
                    .is_some_and(|r| r.starts_with('/'))
        })
        .map(|(fid, rel, did, assignment, name)| {
            names.insert(did, name);
            library::preview::DiffFile {
                id: fid,
                rel_path: rel,
                design_id: did,
                manual: assignment == "manual",
            }
        })
        .collect();
    let name = lib.name.clone();
    let diff = tokio::task::spawn_blocking(move || {
        library::preview::folder_diff(&files, &strategies, &folder, &name, &names)
    })
    .await
    .map_err(anyhow::Error::from)?;
    Ok(Json(diff))
}

fn like_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

pub async fn scan(
    State(app): State<AppState>,
    UrlPath(id): UrlPath<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    library::get(&app.db, id).await?;
    app.indexer.request_scan(id);
    Ok(Json(serde_json::json!({ "queued": true })))
}

#[derive(Serialize, sqlx::FromRow)]
pub struct RemovalImpact {
    pub files: i64,
    /// Designs that only have files in this library: deleted with all metadata.
    pub designs_deleted: i64,
    /// Designs that also have files in other libraries: kept.
    pub designs_kept: i64,
}

pub async fn removal_impact(
    State(app): State<AppState>,
    UrlPath(id): UrlPath<i64>,
) -> ApiResult<Json<RemovalImpact>> {
    library::get(&app.db, id).await?;
    Ok(Json(impact(&app, id).await?))
}

async fn impact(app: &AppState, id: i64) -> Result<RemovalImpact, sqlx::Error> {
    sqlx::query_as(
        "SELECT
            (SELECT COUNT(*) FROM file WHERE library_id = ?1) AS files,
            (SELECT COUNT(DISTINCT design_id) FROM file f WHERE library_id = ?1 AND NOT EXISTS
                (SELECT 1 FROM file o WHERE o.design_id = f.design_id AND o.library_id != ?1)) AS designs_deleted,
            (SELECT COUNT(DISTINCT design_id) FROM file f WHERE library_id = ?1 AND EXISTS
                (SELECT 1 FROM file o WHERE o.design_id = f.design_id AND o.library_id != ?1)) AS designs_kept",
    )
    .bind(id)
    .fetch_one(&app.db)
    .await
}

#[derive(Serialize)]
pub struct Removal {
    #[serde(flatten)]
    pub impact: RemovalImpact,
    /// Still running in the background (e.g. waiting for a scan of a network share).
    pub pending: bool,
}

/// Removes a library in the background: a running scan of it is cancelled, the removal
/// survives a restart. Answers when done, or after a few seconds with `pending`, so the
/// browser never waits for a long scan (which ended in "NetworkError" before).
pub async fn remove(
    State(app): State<AppState>,
    UrlPath(id): UrlPath<i64>,
) -> ApiResult<(StatusCode, Json<Removal>)> {
    let lib = library::get(&app.db, id).await?;
    if lib.is_managed() {
        return Err(ApiError::bad_request(
            "the managed library cannot be removed",
        ));
    }
    let impact = impact(&app, id).await?;
    library::mark_removal(&app.db, id, true).await?;
    if app.indexer.cancel_scan(id) {
        tracing::info!(
            "cancelling the running scan of {} (library is being removed)",
            lib.name
        );
    }
    let task = tokio::spawn(crate::indexer::remove_library(app.clone(), id));
    let pending = match tokio::time::timeout(std::time::Duration::from_secs(3), task).await {
        Ok(joined) => {
            joined.map_err(anyhow::Error::from)??;
            false
        }
        Err(_) => true,
    };
    let status = if pending {
        StatusCode::ACCEPTED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(Removal { impact, pending })))
}

#[derive(Deserialize)]
pub struct FolderTagPreview {
    /// Ignore list to preview with (default: the library's current list).
    pub ignores: Option<Vec<String>>,
}

pub async fn folder_tag_preview(
    State(app): State<AppState>,
    UrlPath(id): UrlPath<i64>,
    Json(req): Json<FolderTagPreview>,
) -> ApiResult<Json<Vec<crate::folder_tags::PreviewTag>>> {
    let lib = library::get(&app.db, id).await?;
    let ignores = req.ignores.unwrap_or_else(|| lib.folder_tag_ignores());
    Ok(Json(
        crate::folder_tags::preview(&app, &lib, &ignores).await?,
    ))
}

pub async fn folder_tags_remove(
    State(app): State<AppState>,
    UrlPath(id): UrlPath<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    library::get(&app.db, id).await?;
    let removed = crate::folder_tags::remove_all(&app, id).await?;
    Ok(Json(serde_json::json!({ "removed": removed })))
}

#[derive(Deserialize)]
pub struct MoveFolderSetting {
    pub from: String,
    pub to: String,
}

/// Reassigns the settings of a (missing) folder to another folder.
pub async fn move_folder_setting(
    State(app): State<AppState>,
    UrlPath(id): UrlPath<i64>,
    Json(req): Json<MoveFolderSetting>,
) -> ApiResult<Json<serde_json::Value>> {
    let lib = library::get(&app.db, id).await?;
    let (from, to) = (req.from.trim_matches('/'), req.to.trim_matches('/'));
    if from.is_empty() || to.is_empty() {
        return Err(ApiError::bad_request("folders must not be empty"));
    }
    let (from, to) = (from.to_string(), to.to_string());
    let app2 = app.clone();
    let (moved, touched) = crate::state::detached(async move {
        let _scan = app2
            .indexer
            .lock_scans(format!("move folder setting in library {}", lib.name))
            .await;
        let mut tx = app2.db.begin().await?;
        let moved =
            crate::indexer::rename::transfer_folder_settings(&mut tx, id, &from, id, &to).await?;
        tx.commit().await?;
        let touched = crate::design::regroup_library(&app2, &lib).await?;
        anyhow::Ok((moved, touched))
    })
    .await?;
    Ok(Json(
        serde_json::json!({ "moved": moved, "designs_touched": touched.len() }),
    ))
}

#[derive(Deserialize)]
pub struct GroupingPreviewReq {
    /// New library: the folder to analyse.
    pub root_path: Option<String>,
    pub ignore_patterns: Option<Vec<String>>,
    /// Existing library: its indexed files, optionally only below `folder`.
    pub library_id: Option<i64>,
    #[serde(default)]
    pub folder: String,
}

/// How the files would form designs under each grouping option (nothing is written).
pub async fn grouping_preview(
    State(app): State<AppState>,
    Json(req): Json<GroupingPreviewReq>,
) -> ApiResult<Json<library::preview::Preview>> {
    let folder = req.folder.trim_matches('/').to_string();
    let (files, truncated, base, name) = match req.library_id {
        Some(id) => {
            let lib = library::get(&app.db, id).await?;
            if lib.is_managed() {
                return Err(ApiError::bad_request(
                    "grouping of the managed library is fixed",
                ));
            }
            let base = library::folder_strategies(&app.db, &lib).await?;
            let all: Vec<String> = sqlx::query_scalar(
                "SELECT rel_path FROM file WHERE library_id = ? AND status = 'present'",
            )
            .bind(id)
            .fetch_all(&app.db)
            .await?;
            let files: Vec<String> = all
                .into_iter()
                .filter(|f| {
                    folder.is_empty()
                        || f.strip_prefix(folder.as_str())
                            .is_some_and(|r| r.starts_with('/'))
                })
                .collect();
            (files, false, base, lib.name)
        }
        None => {
            let root = validate_root(
                &app,
                req.root_path
                    .as_deref()
                    .ok_or_else(|| ApiError::bad_request("root_path or library_id needed"))?,
            )?;
            let ignores = req
                .ignore_patterns
                .unwrap_or_else(|| DEFAULT_IGNORES.iter().map(|s| s.to_string()).collect());
            validate_ignores(&ignores)?;
            let matcher = library::IgnoreMatcher::new(&ignores)
                .map_err(|e| ApiError::bad_request(e.to_string()))?;
            let path = std::path::PathBuf::from(&root);
            let (files, truncated) =
                tokio::task::spawn_blocking(move || library::preview::walk(&path, &matcher))
                    .await
                    .map_err(anyhow::Error::from)?;
            let name = Path::new(&root)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            (
                files,
                truncated,
                grouping::FolderStrategies::new(Strategy::Stem),
                name,
            )
        }
    };
    let preview = tokio::task::spawn_blocking(move || {
        library::preview::analyse(&files, truncated, &base, &folder, &name)
    })
    .await
    .map_err(anyhow::Error::from)?;
    Ok(Json(preview))
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Problem {
    pub file_id: i64,
    pub design_id: i64,
    pub design_name: String,
    pub rel_path: String,
    /// `read`: the file could not be read (no checksum, move detection limited);
    /// `preview`: no preview could be made (the file is otherwise fully usable).
    pub kind: String,
    pub reason: String,
    /// Marked as known and unimportant (not counted any more).
    pub acknowledged: bool,
}

/// Files with problems (what the error count on the library card stands for).
pub async fn problems(
    State(app): State<AppState>,
    UrlPath(id): UrlPath<i64>,
) -> ApiResult<Json<Vec<Problem>>> {
    library::get(&app.db, id).await?;
    Ok(Json(
        sqlx::query_as(
            "SELECT x.*, EXISTS (SELECT 1 FROM problem_ack a WHERE a.file_id = x.file_id
                 AND a.kind = x.kind AND a.reason = x.reason) AS acknowledged
             FROM (
               SELECT f.id AS file_id, f.design_id, d.name AS design_name, f.rel_path,
                      'read' AS kind, f.error AS reason
               FROM file f JOIN design d ON d.id = f.design_id
               WHERE f.library_id = ?1 AND f.error IS NOT NULL
               UNION ALL
               SELECT f.id, f.design_id, d.name, f.rel_path, 'preview', COALESCE(p.reason, '')
               FROM file f JOIN design d ON d.id = f.design_id JOIN preview p ON p.file_id = f.id
               WHERE f.library_id = ?1 AND p.status = 'failed'
             ) x
             ORDER BY acknowledged, kind DESC, rel_path LIMIT 500",
        )
        .bind(id)
        .fetch_all(&app.db)
        .await?,
    ))
}

#[derive(Deserialize)]
pub struct AckReq {
    /// Only this file; otherwise all current problems of `kind` in the library.
    pub file_id: Option<i64>,
    pub kind: String,
    /// `false` takes the acknowledgement back.
    #[serde(default = "yes")]
    pub ack: bool,
}

fn yes() -> bool {
    true
}

/// Marks problems as known (they stop counting) or takes that back. The current reason
/// is stored, so a different failure later shows up again.
pub async fn acknowledge_problems(
    State(app): State<AppState>,
    UrlPath(id): UrlPath<i64>,
    Json(req): Json<AckReq>,
) -> ApiResult<Json<serde_json::Value>> {
    library::get(&app.db, id).await?;
    if req.kind != "read" && req.kind != "preview" {
        return Err(ApiError::bad_request("kind must be read or preview"));
    }
    let current = if req.kind == "read" {
        "SELECT f.id, f.error FROM file f WHERE f.library_id = ?1 AND f.error IS NOT NULL
         AND (?2 IS NULL OR f.id = ?2)"
    } else {
        "SELECT f.id, COALESCE(p.reason, '') FROM file f JOIN preview p ON p.file_id = f.id
         WHERE f.library_id = ?1 AND p.status = 'failed' AND (?2 IS NULL OR f.id = ?2)"
    };
    let rows: Vec<(i64, String)> = sqlx::query_as(current)
        .bind(id)
        .bind(req.file_id)
        .fetch_all(&app.db)
        .await?;
    let mut tx = app.db.begin().await?;
    for (file_id, reason) in &rows {
        if req.ack {
            sqlx::query(
                "INSERT OR REPLACE INTO problem_ack (file_id, kind, reason, created_at) VALUES (?, ?, ?, ?)",
            )
            .bind(file_id)
            .bind(&req.kind)
            .bind(reason)
            .bind(crate::db::now())
            .execute(&mut *tx)
            .await?;
        } else {
            sqlx::query("DELETE FROM problem_ack WHERE file_id = ? AND kind = ?")
                .bind(file_id)
                .bind(&req.kind)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(Json(serde_json::json!({ "changed": rows.len() })))
}
