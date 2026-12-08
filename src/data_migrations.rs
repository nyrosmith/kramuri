//! One-time data migrations that need application logic (SQL migrations cannot express
//! them). Each step runs once; completion is recorded in `instance_setting`. Steps must be
//! idempotent, so an interrupted run simply repeats.

use anyhow::Result;

use crate::library;
use crate::state::App;

async fn done(app: &App, key: &str) -> Result<bool> {
    Ok(sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM instance_setting WHERE key = ?)",
    )
    .bind(format!("data_migration.{key}"))
    .fetch_one(&app.db)
    .await?)
}

async fn mark(app: &App, key: &str) -> Result<()> {
    sqlx::query("INSERT OR REPLACE INTO instance_setting (key, value) VALUES (?, ?)")
        .bind(format!("data_migration.{key}"))
        .bind(crate::db::now().to_string())
        .execute(&app.db)
        .await?;
    Ok(())
}

/// `default_name` for designs from before the column existed: the automatic name, or for
/// renamed designs the name derived from their oldest file (the edited name is kept).
async fn derive_default_name(app: &App) -> Result<()> {
    let mut strategies = std::collections::HashMap::new();
    for lib in library::list(&app.db).await? {
        let s = library::folder_strategies(&app.db, &lib).await?;
        strategies.insert(lib.id, (lib, s));
    }
    let designs: Vec<(i64, String, bool)> =
        sqlx::query_as("SELECT id, name, name_is_auto != 0 FROM design WHERE default_name IS NULL")
            .fetch_all(&app.db)
            .await?;
    let mut tx = app.db.begin().await?;
    for (id, name, auto) in designs {
        let default = if auto {
            Some(name)
        } else {
            let first: Option<(i64, String)> = sqlx::query_as(
                "SELECT library_id, rel_path FROM file WHERE design_id = ? ORDER BY id LIMIT 1",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
            first.and_then(|(lib_id, rel)| {
                strategies
                    .get(&lib_id)
                    .map(|(lib, s)| crate::indexer::rename::derived_name(lib, s, &rel))
            })
        };
        sqlx::query("UPDATE design SET default_name = ? WHERE id = ?")
            .bind(default)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// `name_is_auto` for designs from before the column existed: automatic when the name was
/// never edited and equals the name derived from one of the design's files.
async fn derive_name_is_auto(app: &App) -> Result<()> {
    use crate::library::grouping::{self, group_key};
    let mut strategies = std::collections::HashMap::new();
    for lib in library::list(&app.db).await? {
        let s = library::folder_strategies(&app.db, &lib).await?;
        strategies.insert(lib.id, (lib, s));
    }
    let designs: Vec<(i64, String, bool)> =
        sqlx::query_as("SELECT id, name, name_manual != 0 FROM design")
            .fetch_all(&app.db)
            .await?;
    let mut tx = app.db.begin().await?;
    for (id, name, manual) in designs {
        let mut auto = false;
        if !manual {
            let files: Vec<(i64, String)> =
                sqlx::query_as("SELECT library_id, rel_path FROM file WHERE design_id = ?")
                    .bind(id)
                    .fetch_all(&mut *tx)
                    .await?;
            auto = files.iter().any(|(lib_id, rel)| {
                strategies.get(lib_id).is_some_and(|(lib, s)| {
                    let derived = if lib.is_managed() {
                        grouping::stem(grouping::split_rel(rel).1).to_string()
                    } else {
                        group_key(s, rel, &lib.name).name
                    };
                    derived == name
                })
            });
        }
        sqlx::query("UPDATE design SET name_is_auto = ? WHERE id = ?")
            .bind(auto)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn run(app: &App) -> Result<()> {
    // Previews are now cropped to their content: regenerate the technical ones (photos
    // stay), and let the browser re-render 3D previews.
    const TRIM: &str = "reprocess_trimmed_previews";
    if !done(app, TRIM).await? {
        sqlx::query(
            "UPDATE preview SET status = 'pending', reason = NULL
             WHERE origin = 'server' AND file_id IN
                (SELECT id FROM file WHERE file_type NOT IN ('png', 'jpeg', 'webp'))",
        )
        .execute(&app.db)
        .await?;
        let client: Vec<(i64, Option<String>)> =
            sqlx::query_as("SELECT file_id, path FROM preview WHERE origin = 'client'")
                .fetch_all(&app.db)
                .await?;
        for (id, path) in client {
            if let Some(p) = path {
                let _ = std::fs::remove_file(app.preview_dir().join(p));
            }
            sqlx::query(
                "UPDATE preview SET status = 'unsupported', reason = 'client', path = NULL, origin = NULL
                 WHERE file_id = ?",
            )
            .bind(id)
            .execute(&app.db)
            .await?;
        }
        mark(app, TRIM).await?;
    }
    // New handlers (LightBurn, DXF): files indexed before get processed again.
    const THREEMF: &str = "reprocess_3mf_plate_render";
    if !done(app, THREEMF).await? {
        // 3MF: plate render preferred, metadata cleaned.
        sqlx::query(
            "UPDATE preview SET status = 'pending', reason = NULL
             WHERE origin IS NOT 'client' AND file_id IN (SELECT id FROM file WHERE file_type = '3mf')",
        )
        .execute(&app.db)
        .await?;
        mark(app, THREEMF).await?;
    }
    const NEW_HANDLERS: &str = "reprocess_lightburn_dxf";
    if !done(app, NEW_HANDLERS).await? {
        sqlx::query(
            "UPDATE preview SET status = 'pending', reason = NULL
             WHERE file_id IN (SELECT id FROM file WHERE file_type IN ('lbrn', 'lbrn2', 'dxf'))",
        )
        .execute(&app.db)
        .await?;
        mark(app, NEW_HANDLERS).await?;
    }
    // Windows network libraries were stored as `\\?\UNC\nas\share` (unusable in Explorer).
    const UNC_ROOTS: &str = "strip_unc_verbatim_roots";
    if !done(app, UNC_ROOTS).await? {
        sqlx::query(
            r"UPDATE library SET root_path = '\\' || substr(root_path, 9)
              WHERE substr(root_path, 1, 8) = '\\?\UNC\'",
        )
        .execute(&app.db)
        .await?;
        mark(app, UNC_ROOTS).await?;
    }
    // Transparent previews get a background by content (dark lines on white, light
    // content on dark), thin lines of large images survive. JPEGs cannot be transparent.
    const BACKDROP: &str = "reprocess_adaptive_backdrop";
    if !done(app, BACKDROP).await? {
        sqlx::query(
            "UPDATE preview SET status = 'pending', reason = NULL
             WHERE origin IS NOT 'client' AND status = 'ready'
               AND file_id IN (SELECT id FROM file WHERE file_type != 'jpeg')",
        )
        .execute(&app.db)
        .await?;
        mark(app, BACKDROP).await?;
    }
    // SVG previews: hairlines made visible, white paper background.
    const SVG_PAPER: &str = "reprocess_svg_paper";
    if !done(app, SVG_PAPER).await? {
        sqlx::query(
            "UPDATE preview SET status = 'pending', reason = NULL
             WHERE origin IS NOT 'client' AND file_id IN (SELECT id FROM file WHERE file_type = 'svg')",
        )
        .execute(&app.db)
        .await?;
        mark(app, SVG_PAPER).await?;
    }
    // New file types (Sure Cuts A Lot with preview; Silhouette, Graphtec, EPS labelled):
    // files indexed as unknown before get their type and are processed again.
    const RETYPE: &str = "retype_cutter_formats";
    if !done(app, RETYPE).await? {
        let rows: Vec<(i64, i64, String)> =
            sqlx::query_as("SELECT id, design_id, rel_path FROM file WHERE file_type = 'unknown'")
                .fetch_all(&app.db)
                .await?;
        let reg = crate::registry::registry();
        let mut designs = Vec::new();
        let mut tx = app.db.begin().await?;
        for (id, design, rel) in rows {
            let ft = reg.detect(std::path::Path::new(&rel), None);
            if ft.id == reg.unknown().id {
                continue;
            }
            sqlx::query("UPDATE file SET file_type = ?, category = ? WHERE id = ?")
                .bind(&ft.id)
                .bind(&ft.category)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            crate::indexer::scan::requeue_preview(&mut tx, id).await?;
            designs.push(design);
        }
        tx.commit().await?;
        app.search.index_designs(&designs).await?;
        mark(app, RETYPE).await?;
    }
    // DWG, AI/EPS (embedded thumbnails) and binary DXF have previews now.
    const DWG_BACKGROUND: &str = "dwg_transparent_background_2x";
    if !done(app, DWG_BACKGROUND).await? {
        sqlx::query(
            "UPDATE preview SET status = 'pending', reason = NULL
             WHERE file_id IN (SELECT id FROM file WHERE file_type = 'dwg')",
        )
        .execute(&app.db)
        .await?;
        mark(app, DWG_BACKGROUND).await?;
    }
    const NEW_PREVIEWS: &str = "previews_dwg_ai_eps_binary_dxf";
    if !done(app, NEW_PREVIEWS).await? {
        sqlx::query(
            "UPDATE preview SET status = 'pending', reason = NULL
             WHERE status IN ('unsupported', 'failed')
               AND file_id IN (SELECT id FROM file WHERE file_type IN ('dwg', 'ai', 'eps', 'dxf'))",
        )
        .execute(&app.db)
        .await?;
        mark(app, NEW_PREVIEWS).await?;
    }
    // CorelDRAW (was "zip"), Illustrator (was "pdf") and DWG (was unknown) are
    // construction files now; CorelDRAW gets its embedded preview.
    const RETYPE_CAD: &str = "retype_cdr_ai_dwg";
    if !done(app, RETYPE_CAD).await? {
        let rows: Vec<(i64, i64, String)> = sqlx::query_as(
            "SELECT id, design_id, rel_path FROM file
             WHERE lower(rel_path) LIKE '%.cdr' OR lower(rel_path) LIKE '%.ai' OR lower(rel_path) LIKE '%.dwg'",
        )
        .fetch_all(&app.db)
        .await?;
        let reg = crate::registry::registry();
        let mut designs = Vec::new();
        let mut tx = app.db.begin().await?;
        for (id, design, rel) in rows {
            let ft = reg.detect(std::path::Path::new(&rel), None);
            sqlx::query("UPDATE file SET file_type = ?, category = ? WHERE id = ?")
                .bind(&ft.id)
                .bind(&ft.category)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            crate::indexer::scan::requeue_preview(&mut tx, id).await?;
            designs.push(design);
        }
        tx.commit().await?;
        designs.sort_unstable();
        designs.dedup();
        app.search.index_designs(&designs).await?;
        mark(app, RETYPE_CAD).await?;
    }
    const NAME_IS_AUTO: &str = "name_is_auto";
    if !done(app, NAME_IS_AUTO).await? {
        derive_name_is_auto(app).await?;
        mark(app, NAME_IS_AUTO).await?;
    }
    const DEFAULT_NAME: &str = "default_name";
    if !done(app, DEFAULT_NAME).await? {
        derive_default_name(app).await?;
        mark(app, DEFAULT_NAME).await?;
    }
    const CAD_EXPORTS: &str = "regroup_cad_exports";
    if !done(app, CAD_EXPORTS).await? {
        // FreeCAD exports (`Doc-Body.stl`) join their document; only automatic
        // assignments move, metadata of merged designs is carried over.
        for lib in library::list(&app.db).await? {
            if !lib.is_managed() {
                crate::design::regroup_library(app, &lib).await?;
            }
        }
        mark(app, CAD_EXPORTS).await?;
    }
    Ok(())
}
