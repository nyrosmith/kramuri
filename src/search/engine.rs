//! Executes a [`Query`]: text matching via the [`SearchIndex`](super::SearchIndex),
//! structured filters in SQL, sorting, paging, facets and "did you mean …?".

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use serde::Serialize;

use super::query::{self, Lang, Query, Sort};
use super::{MatchTier, text};
use crate::library::grouping;
use crate::preview::cover;
use crate::state::App;

pub const USER_ID: i64 = 1;

#[derive(Debug, Serialize)]
pub struct DesignSummary {
    pub id: i64,
    pub name: String,
    pub cover_file_id: Option<i64>,
    pub icon_category: String,
    pub categories: Vec<String>,
    pub tags: Vec<String>,
    pub favorite: bool,
    pub file_count: i64,
    pub missing_count: i64,
    pub has_duplicates: bool,
    /// Present files whose content is also in another design (not ignored).
    pub duplicate_files: i64,
    /// STL/3MF file the browser should render a preview for (no cover yet).
    pub client_render: Option<ClientRender>,
    /// Distinct file types of the present files (for the card).
    pub types: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
    /// Match quality for text searches.
    pub tier: Option<MatchTier>,
}

#[derive(Debug, Serialize)]
pub struct ClientRender {
    pub file_id: i64,
    pub file_type: String,
}

#[derive(Debug, Serialize, Default)]
pub struct FacetValue {
    pub value: String,
    pub count: i64,
}

#[derive(Debug, Serialize, Default)]
pub struct Facets {
    pub categories: Vec<FacetValue>,
    pub tags: Vec<FacetValue>,
    pub types: Vec<FacetValue>,
    pub libraries: Vec<FacetValue>,
    pub collections: Vec<FacetValue>,
    /// Next folder level below the folder filter (or top-level folders).
    pub folders: Vec<FacetValue>,
    /// Results without the category filter (the "All" entry of the category bar).
    pub all_categories: i64,
    pub favorite: i64,
    pub missing: i64,
    pub duplicates: i64,
}

#[derive(Debug, Serialize)]
pub struct SearchResponse {
    pub query: Query,
    pub total: usize,
    pub offset: usize,
    pub items: Vec<DesignSummary>,
    pub facets: Facets,
    /// Suggested query string when there are few exact hits.
    pub suggestion: Option<String>,
}

/// Filter dimension left out when computing its own (disjunctive) facet counts.
#[derive(Clone, Copy, PartialEq)]
enum Skip {
    None,
    Categories,
    Types,
    Libraries,
    Collections,
    Folders,
}

/// Category condition consistent with [`cover::visuals`]: present files count; designs
/// without present files use all their files.
const CATEGORY_FILES: &str = "(f.status = 'present' OR NOT EXISTS
    (SELECT 1 FROM file g WHERE g.design_id = f.design_id AND g.status = 'present'))";

/// File `f` is a duplicate the user has not ignored.
const DUPLICATE_FILE: &str = crate::active_duplicate_sql!();

/// Design `d` has a present duplicate the user has not ignored.
const DUPLICATE: &str = concat!(
    "EXISTS (SELECT 1 FROM file f WHERE f.design_id = d.id AND ",
    crate::active_duplicate_sql!(),
    ")"
);

struct Sql {
    clauses: Vec<String>,
    binds: Vec<String>,
}

impl Sql {
    fn add(&mut self, clause: String, values: &[String]) {
        self.clauses.push(clause);
        self.binds
            .push(serde_json::to_string(values).unwrap_or_default());
    }
    fn add_raw(&mut self, clause: &str) {
        self.clauses.push(clause.to_string());
    }
}

const IN: &str = "IN (SELECT value FROM json_each(?))";

fn build_filters(q: &Query, skip: Skip) -> Sql {
    let mut s = Sql {
        clauses: Vec::new(),
        binds: Vec::new(),
    };
    let cat = |neg: bool| {
        format!(
            "{}EXISTS (SELECT 1 FROM file f WHERE f.design_id = d.id AND f.category {IN} AND {CATEGORY_FILES})",
            if neg { "NOT " } else { "" }
        )
    };
    if skip != Skip::Categories && !q.categories.is_empty() {
        s.add(cat(false), &q.categories);
    }
    if !q.not_categories.is_empty() {
        s.add(cat(true), &q.not_categories);
    }
    for group in &q.tags {
        s.add(
            format!("EXISTS (SELECT 1 FROM design_tag dt JOIN tag t ON t.id = dt.tag_id WHERE dt.design_id = d.id AND t.name {IN})"),
            group,
        );
    }
    if !q.not_tags.is_empty() {
        s.add(
            format!("NOT EXISTS (SELECT 1 FROM design_tag dt JOIN tag t ON t.id = dt.tag_id WHERE dt.design_id = d.id AND t.name {IN})"),
            &q.not_tags,
        );
    }
    let typ = |neg: bool| {
        format!(
            "{}EXISTS (SELECT 1 FROM file f WHERE f.design_id = d.id AND f.file_type {IN})",
            if neg { "NOT " } else { "" }
        )
    };
    if skip != Skip::Types && !q.types.is_empty() {
        s.add(typ(false), &q.types);
    }
    if !q.not_types.is_empty() {
        s.add(typ(true), &q.not_types);
    }
    let lib = |neg: bool| {
        format!(
            "{}EXISTS (SELECT 1 FROM file f JOIN library l ON l.id = f.library_id WHERE f.design_id = d.id
             AND lower(l.name) IN (SELECT lower(value) FROM json_each(?)))",
            if neg { "NOT " } else { "" }
        )
    };
    if skip != Skip::Libraries && !q.libraries.is_empty() {
        s.add(lib(false), &q.libraries);
    }
    if !q.not_libraries.is_empty() {
        s.add(lib(true), &q.not_libraries);
    }
    let col = |neg: bool| {
        format!(
            "{}EXISTS (SELECT 1 FROM collection_item ci JOIN collection c ON c.id = ci.collection_id
             WHERE ci.design_id = d.id AND c.user_id = {USER_ID} AND lower(c.name) IN (SELECT lower(value) FROM json_each(?)))",
            if neg { "NOT " } else { "" }
        )
    };
    if skip != Skip::Collections && !q.collections.is_empty() {
        s.add(col(false), &q.collections);
    }
    if !q.not_collections.is_empty() {
        s.add(col(true), &q.not_collections);
    }
    let fav =
        format!("EXISTS (SELECT 1 FROM favorite WHERE design_id = d.id AND user_id = {USER_ID})");
    match q.favorite {
        Some(true) => s.add_raw(&fav),
        Some(false) => s.add_raw(&format!("NOT {fav}")),
        None => {}
    }
    let missing = "EXISTS (SELECT 1 FROM file f WHERE f.design_id = d.id AND f.status = 'missing')";
    match q.missing {
        Some(true) => s.add_raw(missing),
        Some(false) => s.add_raw(&format!("NOT {missing}")),
        None => {}
    }
    match q.duplicates {
        Some(true) => s.add_raw(DUPLICATE),
        Some(false) => s.add_raw(&format!("NOT {DUPLICATE}")),
        None => {}
    }
    s
}

#[derive(sqlx::FromRow)]
struct Row {
    id: i64,
    name: String,
    created_at: i64,
    updated_at: i64,
}

/// (design id, user-visible folder path) of all files.
async fn file_folders(app: &App) -> Result<Vec<(i64, String)>> {
    let rows: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT f.design_id, f.rel_path, l.kind FROM file f JOIN library l ON l.id = f.library_id",
    )
    .fetch_all(&app.db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(d, rel, kind)| (d, grouping::user_folder(&kind, &rel).to_string()))
        .collect())
}

fn norm_folder(f: &str) -> String {
    grouping::normalize(f.trim_matches('/'))
}

fn in_folder(folder_norm: &str, prefix_norm: &str) -> bool {
    folder_norm == prefix_norm
        || (folder_norm.len() > prefix_norm.len()
            && folder_norm.starts_with(prefix_norm)
            && folder_norm.as_bytes()[prefix_norm.len()] == b'/')
}

/// Designs with at least one file in (or below) one of the folders. Compared after
/// Unicode normalization and case folding (SQLite's `lower` only folds ASCII).
async fn designs_in_folders(app: &App, prefixes: &[String]) -> Result<HashSet<i64>> {
    let prefixes: Vec<String> = prefixes.iter().map(|p| norm_folder(p)).collect();
    Ok(file_folders(app)
        .await?
        .into_iter()
        .filter(|(_, f)| {
            let f = norm_folder(f);
            prefixes.iter().any(|p| in_folder(&f, p))
        })
        .map(|(d, _)| d)
        .collect())
}

/// Folder facet: the next level below a single folder filter, otherwise top-level folders.
async fn folder_facet(app: &App, q: &Query, ids: &[i64]) -> Result<Vec<FacetValue>> {
    let ids: HashSet<i64> = ids.iter().copied().collect();
    let base = match q.folders.as_slice() {
        [one] => Some(one.trim_matches('/').to_string()),
        _ => None,
    };
    let base_norm = base.as_deref().map(norm_folder);
    // normalized value → (display value, designs)
    let mut counts: HashMap<String, (String, HashSet<i64>)> = HashMap::new();
    for (d, folder) in file_folders(app).await? {
        if !ids.contains(&d) || folder.is_empty() {
            continue;
        }
        // Segment-based, so differently cased prefixes never cut inside a character.
        let depth = match (&base, &base_norm) {
            (Some(b), Some(bn)) => {
                if !in_folder(&norm_folder(&folder), bn) {
                    continue;
                }
                b.split('/').count()
            }
            _ => 0,
        };
        let seg = folder.split('/').nth(depth).unwrap_or("");
        if seg.is_empty() {
            continue;
        }
        let value = match &base {
            Some(b) => format!("{b}/{seg}"),
            None => seg.to_string(),
        };
        counts
            .entry(norm_folder(&value))
            .or_insert_with(|| (value, HashSet::new()))
            .1
            .insert(d);
    }
    let mut out: Vec<FacetValue> = counts
        .into_values()
        .map(|(value, set)| FacetValue {
            value,
            count: set.len() as i64,
        })
        .collect();
    out.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then(a.value.to_lowercase().cmp(&b.value.to_lowercase()))
    });
    out.truncate(50);
    Ok(out)
}

/// Ids (with sort keys) of all designs matching the filters and the text candidates.
async fn filtered(
    app: &App,
    q: &Query,
    skip: Skip,
    candidates: Option<&HashMap<i64, (MatchTier, f64)>>,
    excluded: &HashSet<i64>,
) -> Result<Vec<Row>> {
    let mut sql = build_filters(q, skip);
    if skip != Skip::Folders && !q.folders.is_empty() {
        let ids: Vec<i64> = designs_in_folders(app, &q.folders)
            .await?
            .into_iter()
            .collect();
        sql.clauses.push(format!("d.id {IN}"));
        sql.binds.push(serde_json::to_string(&ids)?);
    }
    if !q.not_folders.is_empty() {
        let ids: Vec<i64> = designs_in_folders(app, &q.not_folders)
            .await?
            .into_iter()
            .collect();
        sql.clauses.push(format!("d.id NOT {IN}"));
        sql.binds.push(serde_json::to_string(&ids)?);
    }
    if let Some(c) = candidates {
        let ids: Vec<i64> = c.keys().copied().collect();
        sql.clauses.push(format!("d.id {IN}"));
        sql.binds.push(serde_json::to_string(&ids)?);
    }
    if !excluded.is_empty() {
        let ids: Vec<i64> = excluded.iter().copied().collect();
        sql.clauses.push(format!("d.id NOT {IN}"));
        sql.binds.push(serde_json::to_string(&ids)?);
    }
    let where_ = if sql.clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", sql.clauses.join(" AND "))
    };
    let stmt = format!("SELECT d.id, d.name, d.created_at, d.updated_at FROM design d {where_}");
    let mut query = sqlx::query_as::<_, Row>(&stmt);
    for b in &sql.binds {
        query = query.bind(b);
    }
    Ok(query.fetch_all(&app.db).await?)
}

async fn text_matches(
    app: &App,
    words: &[String],
) -> Result<Option<HashMap<i64, (MatchTier, f64)>>> {
    let tokens: Vec<String> = words.iter().flat_map(|w| text::tokens(w)).collect();
    if tokens.is_empty() {
        return Ok(None);
    }
    let mut acc: Option<HashMap<i64, (MatchTier, f64)>> = None;
    for t in &tokens {
        let m = app.search.match_term(t).await?;
        acc = Some(match acc {
            None => m,
            Some(prev) => prev
                .into_iter()
                .filter_map(|(id, (tier, score))| {
                    m.get(&id).map(|(t2, s2)| (id, (tier.max(*t2), score + s2)))
                })
                .collect(),
        });
    }
    Ok(acc)
}

async fn excluded_by_text(app: &App, words: &[String]) -> Result<HashSet<i64>> {
    let mut out = HashSet::new();
    for t in words.iter().flat_map(|w| text::tokens(w)) {
        for (id, (tier, _)) in app.search.match_term(&t).await? {
            if tier <= MatchTier::Partial {
                out.insert(id);
            }
        }
    }
    Ok(out)
}

pub async fn search(
    app: &App,
    q: Query,
    offset: usize,
    limit: usize,
    lang: Lang,
) -> Result<SearchResponse> {
    let matches = text_matches(app, &q.text).await?;
    let excluded = excluded_by_text(app, &q.not_text).await?;
    let mut rows = filtered(app, &q, Skip::None, matches.as_ref(), &excluded).await?;

    // Sorting
    let sort = match (q.sort, &matches) {
        (Sort::Relevance, None) => Sort::Name,
        (Sort::Manual, _) if q.collections.len() != 1 => Sort::Name,
        (s, _) => s,
    };
    let by_name = |a: &Row, b: &Row| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.id.cmp(&b.id))
    };
    match sort {
        Sort::Relevance => {
            let m = matches.as_ref().unwrap();
            rows.sort_by(|a, b| {
                let (ta, sa) = m[&a.id];
                let (tb, sb) = m[&b.id];
                ta.cmp(&tb).then(sa.total_cmp(&sb)).then(by_name(a, b))
            });
        }
        Sort::Name => rows.sort_by(by_name),
        Sort::Added => rows.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id))),
        Sort::Modified => {
            rows.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(b.id.cmp(&a.id)))
        }
        Sort::Manual => {
            let positions: HashMap<i64, (i64, i64)> = sqlx::query_as::<_, (i64, i64, i64)>(
                "SELECT ci.design_id, ci.position, ci.added_at FROM collection_item ci JOIN collection c ON c.id = ci.collection_id
                 WHERE c.user_id = ? AND lower(c.name) = lower(?)",
            )
            .bind(USER_ID)
            .bind(&q.collections[0])
            .fetch_all(&app.db)
            .await?
            .into_iter()
            .map(|(d, p, a)| (d, (p, a)))
            .collect();
            rows.sort_by_key(|r| (positions.get(&r.id).copied().unwrap_or((i64::MAX, 0)), r.id));
        }
    }

    let total = rows.len();
    let all_ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    let page: Vec<i64> = all_ids.iter().skip(offset).take(limit).copied().collect();
    let mut items = summaries(app, &page).await?;
    if let Some(m) = &matches {
        for it in &mut items {
            it.tier = m.get(&it.id).map(|x| x.0);
        }
    }

    let facets = facets(app, &q, &all_ids, matches.as_ref(), &excluded).await?;

    let suggestion = match &matches {
        Some(m) if !q.text.is_empty() => {
            let exact = rows
                .iter()
                .filter(|r| m.get(&r.id).map(|x| x.0) == Some(MatchTier::Exact))
                .count();
            if exact < 3 {
                suggest(app, &q, lang).await?
            } else {
                None
            }
        }
        _ => None,
    };

    Ok(SearchResponse {
        query: q,
        total,
        offset,
        items,
        facets,
        suggestion,
    })
}

pub async fn suggest(app: &App, q: &Query, lang: Lang) -> Result<Option<String>> {
    let mut changed = false;
    let mut text = Vec::new();
    for word in &q.text {
        let mut out = Vec::new();
        for tok in text::tokens(word) {
            match app.search.suggest(&tok).await? {
                Some(s) => {
                    changed = true;
                    out.push(s);
                }
                None => out.push(tok),
            }
        }
        text.push(out.join(" "));
    }
    if !changed {
        return Ok(None);
    }
    let sq = Query { text, ..q.clone() };
    Ok(Some(query::format(&sq, lang)))
}

async fn count_values(app: &App, sql: &str, ids: &[i64]) -> Result<Vec<FacetValue>> {
    let rows: Vec<(String, i64)> = sqlx::query_as(sql)
        .bind(serde_json::to_string(ids)?)
        .fetch_all(&app.db)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(value, count)| FacetValue { value, count })
        .collect())
}

async fn facets(
    app: &App,
    q: &Query,
    ids: &[i64],
    matches: Option<&HashMap<i64, (MatchTier, f64)>>,
    excluded: &HashSet<i64>,
) -> Result<Facets> {
    // Disjunctive facets (OR within the dimension) are counted without their own filter.
    let ids_without = |skip: Skip, active: bool| async move {
        if active {
            filtered(app, q, skip, matches, excluded)
                .await
                .map(|r| r.into_iter().map(|r| r.id).collect::<Vec<_>>())
        } else {
            Ok(ids.to_vec())
        }
    };
    let cat_ids = ids_without(Skip::Categories, !q.categories.is_empty()).await?;
    let type_ids = ids_without(Skip::Types, !q.types.is_empty()).await?;
    let lib_ids = ids_without(Skip::Libraries, !q.libraries.is_empty()).await?;
    let col_ids = ids_without(Skip::Collections, !q.collections.is_empty()).await?;
    let folder_ids = ids_without(Skip::Folders, !q.folders.is_empty()).await?;
    let folders = folder_facet(app, q, &folder_ids).await?;

    let categories = count_values(
        app,
        &format!(
            "SELECT f.category, COUNT(DISTINCT f.design_id) FROM file f
             WHERE f.design_id {IN} AND {CATEGORY_FILES} GROUP BY f.category"
        ),
        &cat_ids,
    )
    .await?;
    let tags = count_values(
        app,
        &format!(
            "SELECT t.name, COUNT(*) AS n FROM design_tag dt JOIN tag t ON t.id = dt.tag_id
             WHERE dt.design_id {IN} GROUP BY t.id ORDER BY n DESC, t.name LIMIT 100"
        ),
        ids,
    )
    .await?;
    let types = count_values(
        app,
        &format!("SELECT f.file_type, COUNT(DISTINCT f.design_id) FROM file f WHERE f.design_id {IN} GROUP BY f.file_type"),
        &type_ids,
    )
    .await?;
    let libraries = count_values(
        app,
        &format!(
            "SELECT l.name, COUNT(DISTINCT f.design_id) FROM file f JOIN library l ON l.id = f.library_id
             WHERE f.design_id {IN} GROUP BY l.id ORDER BY l.name"
        ),
        &lib_ids,
    )
    .await?;
    let collections = count_values(
        app,
        &format!(
            "SELECT c.name, COUNT(*) FROM collection_item ci JOIN collection c ON c.id = ci.collection_id
             WHERE c.user_id = {USER_ID} AND ci.design_id {IN} GROUP BY c.id ORDER BY c.name"
        ),
        &col_ids,
    )
    .await?;
    let json = serde_json::to_string(ids)?;
    let count = |sql: String| {
        let json = json.clone();
        async move {
            sqlx::query_scalar::<_, i64>(&sql)
                .bind(json)
                .fetch_one(&app.db)
                .await
        }
    };
    let favorite = count(format!(
        "SELECT COUNT(*) FROM favorite WHERE user_id = {USER_ID} AND design_id {IN}"
    ))
    .await?;
    let missing = count(format!(
        "SELECT COUNT(DISTINCT design_id) FROM file WHERE status = 'missing' AND design_id {IN}"
    ))
    .await?;
    let duplicates = count(format!(
        "SELECT COUNT(*) FROM design d WHERE d.id {IN} AND {DUPLICATE}"
    ))
    .await?;
    Ok(Facets {
        all_categories: cat_ids.len() as i64,
        categories,
        tags,
        types,
        libraries,
        collections,
        folders,
        favorite,
        missing,
        duplicates,
    })
}

#[derive(sqlx::FromRow)]
struct SummaryRow {
    id: i64,
    name: String,
    created_at: i64,
    updated_at: i64,
    favorite: bool,
    file_count: i64,
    missing_count: i64,
    duplicate_files: i64,
    tags: String,
    types: String,
}

/// Grid entries for the given designs, in the given order.
pub async fn summaries(app: &App, ids: &[i64]) -> Result<Vec<DesignSummary>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let json = serde_json::to_string(ids)?;
    let rows: Vec<SummaryRow> = sqlx::query_as(&format!(
        "SELECT d.id, d.name, d.created_at, d.updated_at,
            EXISTS (SELECT 1 FROM favorite WHERE design_id = d.id AND user_id = {USER_ID}) AS favorite,
            (SELECT COUNT(*) FROM file WHERE design_id = d.id) AS file_count,
            (SELECT COUNT(*) FROM file WHERE design_id = d.id AND status = 'missing') AS missing_count,
            (SELECT COUNT(*) FROM file f WHERE f.design_id = d.id AND {DUPLICATE_FILE}) AS duplicate_files,
            COALESCE((SELECT json_group_array(t.name) FROM (SELECT t.name FROM design_tag dt JOIN tag t ON t.id = dt.tag_id
                WHERE dt.design_id = d.id ORDER BY t.name) t), '[]') AS tags,
            COALESCE((SELECT json_group_array(ft.file_type) FROM (SELECT DISTINCT file_type FROM file
                WHERE design_id = d.id AND status = 'present' ORDER BY file_type) ft), '[]') AS types
         FROM design d WHERE d.id {IN}"
    ))
    .bind(&json)
    .fetch_all(&app.db)
    .await?;
    let visuals = cover::visuals(&app.db, ids).await?;
    let clients: Vec<(i64, i64, String)> = sqlx::query_as(&format!(
        "SELECT f.design_id, f.id, f.file_type FROM file f JOIN preview p ON p.file_id = f.id
         JOIN library l ON l.id = f.library_id
         WHERE f.design_id {IN} AND p.status = 'unsupported' AND p.reason = 'client'
           AND f.status = 'present' AND l.status = 'online' AND f.size <= ?
         ORDER BY f.id"
    ))
    .bind(&json)
    .bind(app.cfg.client_render_max_file_size as i64)
    .fetch_all(&app.db)
    .await?;
    let mut client_map: HashMap<i64, ClientRender> = HashMap::new();
    for (d, f, t) in clients {
        client_map.entry(d).or_insert(ClientRender {
            file_id: f,
            file_type: t,
        });
    }
    let mut by_id: HashMap<i64, DesignSummary> = rows
        .into_iter()
        .map(|r| {
            let v = visuals.get(&r.id).cloned().unwrap_or(cover::DesignVisual {
                cover_file_id: None,
                icon_category: "other".into(),
                categories: Vec::new(),
            });
            let client_render = if v.cover_file_id.is_none() {
                client_map.remove(&r.id)
            } else {
                None
            };
            (
                r.id,
                DesignSummary {
                    id: r.id,
                    name: r.name,
                    cover_file_id: v.cover_file_id,
                    icon_category: v.icon_category,
                    categories: v.categories,
                    tags: serde_json::from_str(&r.tags).unwrap_or_default(),
                    favorite: r.favorite,
                    file_count: r.file_count,
                    missing_count: r.missing_count,
                    has_duplicates: r.duplicate_files > 0,
                    duplicate_files: r.duplicate_files,
                    client_render,
                    types: serde_json::from_str(&r.types).unwrap_or_default(),
                    created_at: r.created_at,
                    updated_at: r.updated_at,
                    tier: None,
                },
            )
        })
        .collect();
    Ok(ids.iter().filter_map(|id| by_id.remove(id)).collect())
}
