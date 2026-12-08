//! Import from external tools (`POST /api/v1/import`). A project of a tool is identified
//! by (app, external id); sending it again replaces the files of the previous import in
//! the same design. What the user changed stays: added files, a hand-picked cover, a
//! custom title, a filled description, and tags (also removed ones do not come back).

use anyhow::{Context, Result};

use crate::db::now;
use crate::library;
use crate::managed::{self, Received};
use crate::state::App;

pub struct Import {
    pub app: String,
    pub external_id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    /// Validated tags.
    pub tags: Vec<String>,
    pub files: Vec<Received>,
    pub cover: Option<Received>,
}

pub struct Imported {
    pub design_id: i64,
    pub created: bool,
}

/// `[a-z0-9_-]{1,32}`
pub fn valid_app(app: &str) -> bool {
    !app.is_empty()
        && app.len() <= 32
        && app
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

pub fn valid_external_id(id: &str) -> bool {
    !id.trim().is_empty() && id.chars().count() <= 128 && !id.chars().any(char::is_control)
}

pub fn is_cover_image(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".png", ".jpg", ".jpeg", ".webp"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

pub async fn run(app: &App, imp: Import) -> Result<Imported> {
    let lib = library::managed(&app.db).await?;
    // IMMEDIATE: the transaction reads before it writes; a deferred one could not take the
    // write lock while the indexer writes meanwhile (SQLITE_BUSY without waiting).
    let mut tx = app.db.begin_with("BEGIN IMMEDIATE").await?;
    let existing: Option<i64> =
        sqlx::query_scalar("SELECT design_id FROM design_source WHERE app = ? AND external_id = ?")
            .bind(&imp.app)
            .bind(&imp.external_id)
            .fetch_optional(&mut *tx)
            .await?;
    let name = imp
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string);
    let ts = now();

    let mut old_previews: Vec<String> = Vec::new();
    let mut cover_is_ours = true;
    let (design_id, created) = match existing {
        Some(id) => {
            // Files of the previous import that are still in this design (a split may
            // have moved some elsewhere; those stay where they are).
            let old: Vec<(i64, String)> = sqlx::query_as(
                "SELECT f.id, f.rel_path FROM import_file i JOIN file f ON f.id = i.file_id
                 WHERE i.app = ? AND i.external_id = ? AND f.design_id = ? AND f.library_id = ?",
            )
            .bind(&imp.app)
            .bind(&imp.external_id)
            .bind(id)
            .bind(lib.id)
            .fetch_all(&mut *tx)
            .await?;
            let cover: Option<i64> =
                sqlx::query_scalar("SELECT cover_file_id FROM design WHERE id = ?")
                    .bind(id)
                    .fetch_one(&mut *tx)
                    .await?;
            cover_is_ours = cover.is_none_or(|c| old.iter().any(|(fid, _)| *fid == c));
            for (fid, rel) in &old {
                let preview: Option<Option<String>> =
                    sqlx::query_scalar("SELECT path FROM preview WHERE file_id = ?")
                        .bind(fid)
                        .fetch_optional(&mut *tx)
                        .await?;
                old_previews.extend(preview.flatten());
                sqlx::query("DELETE FROM file WHERE id = ?")
                    .bind(fid)
                    .execute(&mut *tx)
                    .await?;
                // Removed before the new files are placed, so their names stay unchanged.
                managed::remove_physical(&lib, rel)?;
            }
            if let Some(n) = &name {
                // A custom title set by the user stays; otherwise the name follows.
                sqlx::query("UPDATE design SET name = ? WHERE id = ? AND name = default_name")
                    .bind(n)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query("UPDATE design SET default_name = ? WHERE id = ?")
                    .bind(n)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
            }
            sqlx::query(
                "UPDATE design_source SET updated_at = ? WHERE app = ? AND external_id = ?",
            )
            .bind(ts)
            .bind(&imp.app)
            .bind(&imp.external_id)
            .execute(&mut *tx)
            .await?;
            (id, false)
        }
        None => {
            let n = name.clone().unwrap_or_else(|| {
                imp.files
                    .first()
                    .map(|f| crate::library::grouping::stem(&f.name).to_string())
                    .unwrap_or_else(|| imp.external_id.clone())
            });
            let id = crate::design::create_named(&mut tx, &n, &n).await?;
            sqlx::query(
                "INSERT INTO design_source (design_id, app, external_id, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?)",
            )
            .bind(id)
            .bind(&imp.app)
            .bind(&imp.external_id)
            .bind(ts)
            .bind(ts)
            .execute(&mut *tx)
            .await?;
            (id, true)
        }
    };

    let placed = managed::place_files(&mut tx, &lib, design_id, &imp.files).await?;
    let cover = match &imp.cover {
        Some(c) => Some(
            managed::place_files(&mut tx, &lib, design_id, std::slice::from_ref(c))
                .await?
                .remove(0),
        ),
        None => None,
    };
    for (fid, _) in placed.iter().chain(cover.iter()) {
        sqlx::query("INSERT INTO import_file (file_id, app, external_id) VALUES (?, ?, ?)")
            .bind(fid)
            .bind(&imp.app)
            .bind(&imp.external_id)
            .execute(&mut *tx)
            .await?;
    }
    if cover_is_ours {
        // Shown once its preview is ready; NULL falls back to the automatic cover.
        sqlx::query("UPDATE design SET cover_file_id = ? WHERE id = ?")
            .bind(cover.map(|(id, _)| id))
            .bind(design_id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(d) = imp
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        sqlx::query("UPDATE design SET description = ? WHERE id = ? AND description = ''")
            .bind(d)
            .bind(design_id)
            .execute(&mut *tx)
            .await?;
    }
    for t in &imp.tags {
        let tag_id = crate::tags::tag_id(&mut tx, t).await?;
        // A tag the user removed from this design is not added again.
        sqlx::query(
            "INSERT INTO design_tag (design_id, tag_id, source) SELECT ?, ?, 'manual'
             WHERE NOT EXISTS (SELECT 1 FROM design_tag_tombstone WHERE design_id = ? AND tag = ?)
             ON CONFLICT (design_id, tag_id) DO NOTHING",
        )
        .bind(design_id)
        .bind(tag_id)
        .bind(design_id)
        .bind(t)
        .execute(&mut *tx)
        .await?;
    }
    crate::tags::delete_unused(&mut tx).await?;
    crate::design::touch(&mut tx, design_id).await?;
    tx.commit().await.context("committing import")?;

    let preview_dir = app.preview_dir();
    for p in old_previews {
        let _ = std::fs::remove_file(preview_dir.join(p));
    }
    app.search.index_designs(&[design_id]).await?;
    app.indexer.wake();
    Ok(Imported { design_id, created })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_ids() {
        assert!(valid_app("shapesmith"));
        assert!(valid_app("my_tool-2"));
        assert!(!valid_app(""));
        assert!(!valid_app("ShapeSmith"));
        assert!(!valid_app("a/b"));
        assert!(valid_external_id("3f2b6c1e-8a7d-4c1e-9b0a-1d2e3f4a5b6c"));
        assert!(!valid_external_id("  "));
        assert!(!valid_external_id(&"x".repeat(129)));
        assert!(is_cover_image("Vorschau.PNG"));
        assert!(!is_cover_image("model.3mf"));
    }
}
