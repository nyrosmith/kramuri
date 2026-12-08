use axum::Json;
use axum::extract::{Path, Query as UrlQuery, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::design;
use crate::error::{ApiError, ApiResult};
use crate::handlers;
use crate::library::grouping::{self, Strategy};
use crate::preview::cover;
use crate::registry::registry;
use crate::search::engine::{self, USER_ID};
use crate::search::query::{self, Lang, Sort};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct ListParams {
    #[serde(default)]
    pub q: String,
    /// Fixed context of the view (favorites, a collection); not shown in the search field.
    #[serde(default)]
    pub base: String,
    pub sort: Option<String>,
    #[serde(default)]
    pub offset: usize,
    pub limit: Option<usize>,
    pub lang: Option<String>,
}

pub fn lang(v: Option<&str>) -> Lang {
    match v {
        Some("en") => Lang::En,
        _ => Lang::De,
    }
}

pub async fn list(
    State(app): State<AppState>,
    UrlQuery(p): UrlQuery<ListParams>,
) -> ApiResult<Json<engine::SearchResponse>> {
    let mut q = query::parse(&p.q);
    if let Some(s) = p.sort.as_deref() {
        q.sort = Sort::parse(s).ok_or_else(|| ApiError::bad_request("unknown sort"))?;
    }
    let limit = p.limit.unwrap_or(60).clamp(1, 200);
    let user = q.clone();
    let merged = q.merged_with(&query::parse(&p.base));
    let mut resp = engine::search(&app, merged, p.offset, limit, lang(p.lang.as_deref())).await?;
    if !p.base.is_empty() {
        // The client edits the user part only; suggestions are relative to it as well.
        if resp.suggestion.is_some() {
            resp.suggestion = engine::suggest(&app, &user, lang(p.lang.as_deref())).await?;
        }
        resp.query = user;
    }
    Ok(Json(resp))
}

#[derive(Serialize)]
pub struct Detail {
    pub id: i64,
    pub name: String,
    /// Name derived from the files; differs from `name` when a custom title is set.
    pub default_name: Option<String>,
    pub description: String,
    pub source: String,
    pub license: String,
    /// Manually chosen cover (may be unset).
    pub manual_cover_file_id: Option<i64>,
    /// Effective cover after the ranking rules.
    pub cover_file_id: Option<i64>,
    pub icon_category: String,
    pub categories: Vec<String>,
    pub favorite: bool,
    pub tags: Vec<String>,
    /// Subset of `tags` assigned automatically from folder names.
    pub auto_tags: Vec<String>,
    pub collections: Vec<CollectionRef>,
    pub files: Vec<FileDto>,
    /// Why these files form a design (for explaining and correcting the grouping).
    pub origin: Origin,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Serialize)]
pub struct Origin {
    /// `tree`, `split`, `stem`, `folder` (automatic grouping), `manual` (all files
    /// assigned by hand) or `managed` (uploaded).
    pub kind: &'static str,
    pub library_id: Option<i64>,
    /// Folder of the rule's result ("" = library root).
    pub folder: String,
    /// Shared file name (`stem`).
    pub name: Option<String>,
    /// Strategy that produced the key.
    pub strategy: Option<Strategy>,
    /// Folder the strategy is set on; `None` = library default.
    pub rule_folder: Option<String>,
    pub manual_files: usize,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct CollectionRef {
    pub id: i64,
    pub name: String,
}

#[derive(Serialize)]
pub struct FileDto {
    pub id: i64,
    pub name: String,
    pub rel_path: String,
    /// Absolute location on the server's file system (with the OS path separator).
    pub path: String,
    pub library_id: i64,
    pub library_name: String,
    pub library_kind: String,
    pub library_online: bool,
    pub size: i64,
    pub mtime: i64,
    pub hash: Option<String>,
    pub file_type: String,
    pub type_label: String,
    pub category: String,
    pub metadata: serde_json::Value,
    pub status: String,
    pub missing_since: Option<i64>,
    pub assignment: String,
    pub error: Option<String>,
    pub preview_status: Option<String>,
    pub preview_reason: Option<String>,
    pub preview_origin: Option<String>,
    /// The browser may render/view this file in 3D automatically (below the size limit).
    pub client_render: bool,
    /// STL/3MF that can be shown in the 3D viewer at all.
    pub viewable_3d: bool,
    pub downloadable: bool,
    pub duplicates: Vec<Duplicate>,
    /// The user ignored these duplicates (still listed, but not flagged).
    pub duplicates_ignored: bool,
    /// Unreadable file or failed preview (see the library's problem list).
    pub problem: Option<FileProblem>,
}

#[derive(Serialize)]
pub struct FileProblem {
    /// `read` or `preview`.
    pub kind: &'static str,
    pub reason: String,
    pub acknowledged: bool,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Duplicate {
    pub file_id: i64,
    pub design_id: i64,
    pub design_name: String,
    pub library_name: String,
    pub rel_path: String,
}

#[derive(sqlx::FromRow)]
struct FileRow {
    id: i64,
    rel_path: String,
    library_id: i64,
    library_name: String,
    library_kind: String,
    root_path: String,
    library_status: String,
    size: i64,
    mtime: i64,
    hash: Option<String>,
    file_type: String,
    category: String,
    metadata: String,
    status: String,
    missing_since: Option<i64>,
    assignment: String,
    error: Option<String>,
    preview_status: Option<String>,
    preview_reason: Option<String>,
    preview_origin: Option<String>,
    group_key: String,
}

/// Explains a design from its files: the most common automatic group key of external files,
/// with the strategy that applies to its folder.
async fn origin(app: &AppState, rows: &[FileRow]) -> ApiResult<Origin> {
    let manual_files = rows.iter().filter(|r| r.assignment == "manual").count();
    let mut out = Origin {
        kind: "manual",
        library_id: None,
        folder: String::new(),
        name: None,
        strategy: None,
        rule_folder: None,
        manual_files,
    };
    let external: Vec<&FileRow> = rows
        .iter()
        .filter(|r| r.library_kind == "external")
        .collect();
    if external.is_empty() {
        out.kind = if rows.is_empty() { "manual" } else { "managed" };
        return Ok(out);
    }
    let mut counts: Vec<((i64, &str), usize)> = Vec::new();
    for r in external.iter().filter(|r| r.assignment == "auto") {
        let k = (r.library_id, r.group_key.as_str());
        match counts.iter_mut().find(|(x, _)| *x == k) {
            Some((_, n)) => *n += 1,
            None => counts.push((k, 1)),
        }
    }
    let Some(((lib_id, key), _)) = counts.into_iter().max_by_key(|(_, n)| *n) else {
        out.library_id = Some(external[0].library_id);
        return Ok(out);
    };
    out.library_id = Some(lib_id);
    let anchor = external
        .iter()
        .find(|r| r.library_id == lib_id && r.group_key == key)
        .expect("key comes from these files");
    let Some(o) = grouping::key_origin(key, &anchor.rel_path) else {
        return Ok(out);
    };
    let lib = crate::library::get(&app.db, lib_id).await?;
    let strategies = crate::library::folder_overrides(&app.db, &lib).await?;
    let (rule, strategy) = strategies.scope(grouping::split_rel(&anchor.rel_path).0);
    out.kind = match o.kind {
        grouping::OriginKind::Tree => "tree",
        grouping::OriginKind::Split => "split",
        grouping::OriginKind::Stem => "stem",
        grouping::OriginKind::Folder => "folder",
    };
    out.folder = o.folder;
    out.name = o.name;
    out.strategy = Some(strategy);
    out.rule_folder = strategies
        .overrides
        .contains_key(rule)
        .then(|| rule.to_string());
    Ok(out)
}

/// `root/rel` as the OS shows it; the managed library's root may be relative to the
/// working directory.
fn absolute_path(root: &str, rel: &str) -> String {
    let mut p = crate::library::strip_unc_verbatim(
        std::path::absolute(root).unwrap_or_else(|_| root.into()),
    );
    p.extend(rel.split('/'));
    p.display().to_string()
}

pub async fn detail(State(app): State<AppState>, Path(id): Path<i64>) -> ApiResult<Json<Detail>> {
    let (name, default_name, description, source, license, manual_cover, created_at, updated_at): (
        String,
        Option<String>,
        String,
        String,
        String,
        Option<i64>,
        i64,
        i64,
    ) = sqlx::query_as(
        "SELECT name, default_name, description, source, license, cover_file_id, created_at, updated_at
         FROM design WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&app.db)
    .await?;
    let favorite: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM favorite WHERE design_id = ? AND user_id = ?)",
    )
    .bind(id)
    .bind(USER_ID)
    .fetch_one(&app.db)
    .await?;
    let tags: Vec<String> = sqlx::query_scalar(
        "SELECT t.name FROM design_tag dt JOIN tag t ON t.id = dt.tag_id WHERE dt.design_id = ? ORDER BY t.name",
    )
    .bind(id)
    .fetch_all(&app.db)
    .await?;
    let auto_tags: Vec<String> = sqlx::query_scalar(
        "SELECT t.name FROM design_tag dt JOIN tag t ON t.id = dt.tag_id
         WHERE dt.design_id = ? AND dt.source = 'auto_folder' ORDER BY t.name",
    )
    .bind(id)
    .fetch_all(&app.db)
    .await?;
    let collections: Vec<CollectionRef> = sqlx::query_as(
        "SELECT c.id, c.name FROM collection_item ci JOIN collection c ON c.id = ci.collection_id
         WHERE ci.design_id = ? AND c.user_id = ? ORDER BY c.name",
    )
    .bind(id)
    .bind(USER_ID)
    .fetch_all(&app.db)
    .await?;
    let mut rows: Vec<FileRow> = sqlx::query_as(
        "SELECT f.id, f.rel_path, f.library_id, l.name AS library_name, l.kind AS library_kind, l.root_path,
                l.status AS library_status, f.size, f.mtime, f.hash, f.file_type, f.category, f.metadata,
                f.status, f.missing_since, f.assignment, f.error,
                p.status AS preview_status, p.reason AS preview_reason, p.origin AS preview_origin,
                f.group_key
         FROM file f JOIN library l ON l.id = f.library_id LEFT JOIN preview p ON p.file_id = f.id
         WHERE f.design_id = ?",
    )
    .bind(id)
    .fetch_all(&app.db)
    .await?;
    rows.sort_by(|a, b| {
        crate::design::file_order_key(&a.category)
            .cmp(&crate::design::file_order_key(&b.category))
            .then_with(|| crate::design::natural_cmp(&a.rel_path, &b.rel_path))
            .then(a.id.cmp(&b.id))
    });
    let origin = origin(&app, &rows).await?;
    let reg = registry();
    let mut files = Vec::new();
    for r in rows {
        let duplicates: Vec<Duplicate> = match &r.hash {
            Some(h) if r.status == "present" => {
                sqlx::query_as(
                    "SELECT o.id AS file_id, o.design_id, d.name AS design_name, l.name AS library_name, o.rel_path
                     FROM file o JOIN design d ON d.id = o.design_id JOIN library l ON l.id = o.library_id
                     WHERE o.hash = ? AND o.design_id != ? AND o.status = 'present' ORDER BY d.name",
                )
                .bind(h)
                .bind(id)
                .fetch_all(&app.db)
                .await?
            }
            _ => Vec::new(),
        };
        let duplicates_ignored = !duplicates.is_empty()
            && sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM duplicate_ignore WHERE hash = ? AND designs >= ?)",
            )
            .bind(&r.hash)
            .bind(
                1 + duplicates
                    .iter()
                    .map(|d| d.design_id)
                    .collect::<std::collections::BTreeSet<_>>()
                    .len() as i64,
            )
            .fetch_one(&app.db)
            .await?;
        let problem = match (&r.error, r.preview_status.as_deref()) {
            (Some(e), _) => Some(("read", e.clone())),
            (None, Some("failed")) => {
                Some(("preview", r.preview_reason.clone().unwrap_or_default()))
            }
            _ => None,
        };
        let problem = match problem {
            Some((kind, reason)) => Some(FileProblem {
                acknowledged: sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM problem_ack WHERE file_id = ? AND kind = ? AND reason = ?)",
                )
                .bind(r.id)
                .bind(kind)
                .bind(&reason)
                .fetch_one(&app.db)
                .await?,
                kind,
                reason,
            }),
            None => None,
        };
        let online = r.library_status == "online";
        let present = r.status == "present";
        let viewable_3d = handlers::client_renderable(&r.file_type) && present && online;
        files.push(FileDto {
            name: crate::library::grouping::split_rel(&r.rel_path)
                .1
                .to_string(),
            type_label: reg
                .file_type(&r.file_type)
                .map(|t| t.label.clone())
                .unwrap_or_default(),
            metadata: serde_json::from_str(&r.metadata).unwrap_or(json!({})),
            client_render: viewable_3d && r.size as u64 <= app.cfg.client_render_max_file_size,
            viewable_3d,
            downloadable: present && online,
            duplicates,
            duplicates_ignored,
            problem,
            id: r.id,
            path: absolute_path(&r.root_path, &r.rel_path),
            rel_path: r.rel_path,
            library_id: r.library_id,
            library_name: r.library_name,
            library_kind: r.library_kind,
            library_online: online,
            size: r.size,
            mtime: r.mtime,
            hash: r.hash,
            file_type: r.file_type,
            category: r.category,
            status: r.status,
            missing_since: r.missing_since,
            assignment: r.assignment,
            error: r.error,
            preview_status: r.preview_status,
            preview_reason: r.preview_reason,
            preview_origin: r.preview_origin,
        });
    }
    let visual = cover::visuals(&app.db, &[id])
        .await?
        .remove(&id)
        .unwrap_or(cover::DesignVisual {
            cover_file_id: None,
            icon_category: "other".into(),
            categories: Vec::new(),
        });
    Ok(Json(Detail {
        id,
        name,
        default_name,
        description,
        source,
        license,
        manual_cover_file_id: manual_cover,
        cover_file_id: visual.cover_file_id,
        icon_category: visual.icon_category,
        categories: visual.categories,
        favorite,
        tags,
        auto_tags,
        collections,
        files,
        origin,
        created_at,
        updated_at,
    }))
}

#[derive(Deserialize)]
pub struct UpdateDesign {
    pub name: Option<String>,
    pub description: Option<String>,
    pub source: Option<String>,
    pub license: Option<String>,
    /// `Some(None)` resets to the automatic cover.
    #[serde(default, deserialize_with = "serde_with_double_option::deserialize")]
    pub cover_file_id: Option<Option<i64>>,
}

/// Minimal "double option" support: absent → None, null → Some(None), value → Some(Some).
mod serde_with_double_option {
    use serde::{Deserialize, Deserializer};

    pub fn deserialize<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de>,
    {
        Option::<T>::deserialize(d).map(Some)
    }
}

pub async fn update(
    State(app): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<UpdateDesign>,
) -> ApiResult<Json<Detail>> {
    let mut tx = app.db.begin().await?;
    sqlx::query("SELECT id FROM design WHERE id = ?")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    // Empty name = back to the name derived from the files.
    if let Some(name) = &req.name
        && !crate::design::set_name(&mut tx, id, name).await?
    {
        return Err(ApiError::bad_request("name must not be empty"));
    }
    for (field, value) in [
        ("description", &req.description),
        ("source", &req.source),
        ("license", &req.license),
    ] {
        if let Some(v) = value {
            sqlx::query(&format!("UPDATE design SET {field} = ? WHERE id = ?"))
                .bind(v.trim())
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
    }
    if let Some(cover) = req.cover_file_id {
        if let Some(fid) = cover {
            let ok: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM file f JOIN preview p ON p.file_id = f.id
                 WHERE f.id = ? AND f.design_id = ? AND p.status = 'ready')",
            )
            .bind(fid)
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            if !ok {
                return Err(ApiError::bad_request(
                    "cover must be a file of this design with a preview",
                ));
            }
        }
        sqlx::query("UPDATE design SET cover_file_id = ? WHERE id = ?")
            .bind(cover)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    design::touch(&mut tx, id).await?;
    tx.commit().await?;
    app.search.index_designs(&[id]).await?;
    detail(State(app), Path(id)).await
}

#[derive(Deserialize)]
pub struct MergeRequest {
    pub design_ids: Vec<i64>,
    pub target_id: Option<i64>,
}

pub async fn merge(
    State(app): State<AppState>,
    Json(req): Json<MergeRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    if req.design_ids.len() < 2 {
        return Err(ApiError::bad_request("select at least two designs"));
    }
    let target = req.target_id.unwrap_or(req.design_ids[0]);
    if !req.design_ids.contains(&target) {
        return Err(ApiError::bad_request("target must be one of the designs"));
    }
    design::merge(&app, &req.design_ids, target)
        .await
        .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(json!({ "design_id": target })))
}

#[derive(Deserialize)]
pub struct SplitRequest {
    #[serde(default)]
    pub file_ids: Vec<i64>,
    #[serde(default)]
    pub each: bool,
    /// One new design per group; when the groups cover the whole design, the first group
    /// stays. Takes precedence over `file_ids`/`each`.
    pub groups: Option<Vec<Vec<i64>>>,
}

pub async fn split(
    State(app): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<SplitRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let created = match &req.groups {
        Some(groups) => design::split_groups(&app, id, groups).await,
        None => design::split(&app, id, &req.file_ids, req.each).await,
    }
    .map_err(|e| ApiError::bad_request(e.to_string()))?;
    Ok(Json(json!({ "design_ids": created })))
}

#[derive(Serialize)]
pub struct Neighbour {
    pub id: i64,
    pub name: String,
    pub cover_file_id: Option<i64>,
    pub icon_category: String,
    pub file_count: i64,
    pub updated_at: i64,
    pub relation: design::Relation,
    /// The neighbour's folder ("" = library root).
    pub folder: String,
    /// Name similar to this design's name.
    pub similar: bool,
}

/// Designs at most one folder away (same folder, subfolders, parent, siblings) in the
/// library holding most of this design's files: candidates for merging. Similar names
/// first, then by distance.
pub async fn neighbours(
    State(app): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Vec<Neighbour>>> {
    let name: String = sqlx::query_scalar("SELECT name FROM design WHERE id = ?")
        .bind(id)
        .fetch_one(&app.db)
        .await?;
    let own: Vec<(i64, String)> = sqlx::query_as(
        "SELECT f.library_id, f.rel_path FROM file f JOIN library l ON l.id = f.library_id
         WHERE f.design_id = ? AND l.kind = 'external'",
    )
    .bind(id)
    .fetch_all(&app.db)
    .await?;
    let mut counts: std::collections::HashMap<i64, usize> = Default::default();
    own.iter()
        .for_each(|(l, _)| *counts.entry(*l).or_default() += 1);
    let Some((&lib, _)) = counts.iter().max_by_key(|(l, n)| (**n, -**l)) else {
        return Ok(Json(Vec::new()));
    };
    let base = design::common_dir(
        own.iter()
            .filter(|(l, _)| *l == lib)
            .map(|(_, p)| p.as_str()),
    );
    // Everything below the parent folder (the whole library at the top levels).
    let scope = if base.is_empty() {
        String::new()
    } else {
        grouping::parent(&base).to_string()
    };
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT design_id, rel_path FROM file
         WHERE library_id = ?1 AND design_id != ?2 AND status = 'present'
           AND (?3 = '' OR substr(rel_path, 1, length(?3) + 1) = ?3 || '/')",
    )
    .bind(lib)
    .bind(id)
    .bind(&scope)
    .fetch_all(&app.db)
    .await?;
    // Folder of each design from its files below the parent folder (a design that also
    // spans other folders is judged on the part here).
    let mut by_design: std::collections::BTreeMap<i64, Vec<&str>> = Default::default();
    for (did, p) in &rows {
        by_design.entry(*did).or_default().push(p);
    }
    let mut found = Vec::new();
    for (did, paths) in by_design {
        let folder = design::common_dir(paths);
        let Some(relation) = design::relation(&base, &folder) else {
            continue;
        };
        let (dname, updated_at, file_count): (String, i64, i64) = sqlx::query_as(
            "SELECT d.name, d.updated_at, (SELECT COUNT(*) FROM file WHERE design_id = d.id)
             FROM design d WHERE d.id = ?",
        )
        .bind(did)
        .fetch_one(&app.db)
        .await?;
        found.push((did, dname, updated_at, file_count, relation, folder));
    }
    let ids: Vec<i64> = found.iter().map(|f| f.0).collect();
    let mut visuals = cover::visuals(&app.db, &ids).await?;
    let mut out: Vec<Neighbour> = found
        .into_iter()
        .map(|(did, dname, updated_at, file_count, relation, folder)| {
            let v = visuals.remove(&did);
            Neighbour {
                similar: crate::library::auto::similar_names(&name, &dname),
                id: did,
                name: dname,
                cover_file_id: v.as_ref().and_then(|v| v.cover_file_id),
                icon_category: v.map(|v| v.icon_category).unwrap_or_else(|| "other".into()),
                file_count,
                updated_at,
                relation,
                folder,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.similar
            .cmp(&a.similar)
            .then(a.relation.cmp(&b.relation))
            .then_with(|| design::natural_cmp(&a.name, &b.name))
    });
    out.truncate(60);
    Ok(Json(out))
}

/// Suggested split "by file name" (see `design::split_by_name`).
pub async fn split_preview(
    State(app): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<Json<serde_json::Value>> {
    let files: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, rel_path FROM file WHERE design_id = ? ORDER BY rel_path")
            .bind(id)
            .fetch_all(&app.db)
            .await?;
    if files.is_empty() {
        return Err(ApiError::NotFound);
    }
    Ok(Json(json!({ "by_name": design::split_by_name(&files) })))
}

#[derive(Deserialize)]
pub struct UnpinRequest {
    pub file_ids: Vec<i64>,
}

/// Hands manually assigned files back to automatic grouping. Answers with the design the
/// first file belongs to afterwards (this design may be gone).
pub async fn unpin(
    State(app): State<AppState>,
    Path(id): Path<i64>,
    Json(req): Json<UnpinRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let Some(&first) = req.file_ids.first() else {
        return Err(ApiError::bad_request("select at least one file"));
    };
    let app2 = app.clone();
    crate::state::detached(async move {
        let _scan = app2
            .indexer
            .lock_scans(format!("unpin files of design {id}"))
            .await;
        design::unpin(&app2, id, &req.file_ids).await
    })
    .await
    .map_err(|e| ApiError::bad_request(e.to_string()))?;
    let design_id: Option<i64> = sqlx::query_scalar("SELECT design_id FROM file WHERE id = ?")
        .bind(first)
        .fetch_optional(&app.db)
        .await?;
    Ok(Json(json!({ "design_id": design_id })))
}

pub async fn set_favorite(
    State(app): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    sqlx::query(
        "INSERT OR IGNORE INTO favorite (user_id, design_id, created_at) SELECT ?, id, ? FROM design WHERE id = ?",
    )
    .bind(USER_ID)
    .bind(crate::db::now())
    .bind(id)
    .execute(&app.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn unset_favorite(
    State(app): State<AppState>,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    sqlx::query("DELETE FROM favorite WHERE user_id = ? AND design_id = ?")
        .bind(USER_ID)
        .bind(id)
        .execute(&app.db)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Categories and file types for the UI (names, navigation counts).
pub async fn catalog(State(app): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let reg = registry();
    let counts: Vec<(String, i64)> = sqlx::query_as(
        "SELECT f.category, COUNT(DISTINCT f.design_id) FROM file f
         WHERE (f.status = 'present' OR NOT EXISTS
            (SELECT 1 FROM file g WHERE g.design_id = f.design_id AND g.status = 'present'))
         GROUP BY f.category",
    )
    .fetch_all(&app.db)
    .await?;
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM design")
        .fetch_one(&app.db)
        .await?;
    let favorites: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM favorite WHERE user_id = ?")
        .bind(USER_ID)
        .fetch_one(&app.db)
        .await?;
    let missing: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM file WHERE status = 'missing'")
        .fetch_one(&app.db)
        .await?;
    let counts: std::collections::HashMap<String, i64> = counts.into_iter().collect();
    let duplicate_groups = crate::duplicates::open_count(&app).await?;
    Ok(Json(json!({
        "missing_files": missing,
        "duplicate_groups": duplicate_groups,
        "categories": reg.categories().iter().map(|c| json!({
            "id": c.id,
            "name_de": c.name_de,
            "name_en": c.name_en,
            "count": counts.get(&c.id).copied().unwrap_or(0),
        })).collect::<Vec<_>>(),
        "types": reg.types(),
        "total": total,
        "favorites": favorites,
    })))
}
