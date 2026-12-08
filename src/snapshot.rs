//! Snapshot of all user data (designs with metadata, tags, favorites, manual assignments,
//! collections with order, settings). Used by the migration test: a database from an
//! older release must yield the same snapshot after migrating with the current version.

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::db::Db;

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    pub designs: Vec<DesignSnap>,
    pub collections: Vec<CollectionSnap>,
    pub libraries: Vec<LibrarySnap>,
    pub user_settings: Vec<(String, String)>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct DesignSnap {
    pub name: String,
    pub description: String,
    pub source: String,
    pub license: String,
    pub name_manual: bool,
    pub cover: Option<String>,
    pub tags: Vec<String>,
    pub favorite: bool,
    /// (library name, rel path, assignment, hash)
    pub files: Vec<(String, String, String, Option<String>)>,
    /// (app, external id) of external tools that imported this design.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<(String, String)>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct CollectionSnap {
    pub name: String,
    pub description: String,
    pub cover: Option<String>,
    /// Design names in manual order.
    pub items: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct LibrarySnap {
    pub name: String,
    pub kind: String,
    pub grouping: String,
    pub ignore_patterns: String,
    /// (folder, grouping) overrides
    pub folders: Vec<(String, String)>,
}

type DesignRow = (i64, String, String, String, String, bool, Option<String>);

pub async fn take(db: &Db) -> Result<Snapshot> {
    let designs: Vec<DesignRow> = sqlx::query_as(
        "SELECT d.id, d.name, d.description, d.source, d.license, d.name_manual != 0,
                (SELECT rel_path FROM file WHERE id = d.cover_file_id)
         FROM design d",
    )
    .fetch_all(db)
    .await?;
    let mut out = Vec::new();
    for (id, name, description, source, license, name_manual, cover) in designs {
        let tags: Vec<String> = sqlx::query_scalar(
            "SELECT t.name FROM design_tag dt JOIN tag t ON t.id = dt.tag_id WHERE dt.design_id = ? ORDER BY t.name",
        )
        .bind(id)
        .fetch_all(db)
        .await?;
        let favorite: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM favorite WHERE design_id = ?)")
                .bind(id)
                .fetch_one(db)
                .await?;
        let files: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
            "SELECT l.name, f.rel_path, f.assignment, f.hash FROM file f JOIN library l ON l.id = f.library_id
             WHERE f.design_id = ? ORDER BY l.name, f.rel_path",
        )
        .bind(id)
        .fetch_all(db)
        .await?;
        let sources: Vec<(String, String)> = sqlx::query_as(
            "SELECT app, external_id FROM design_source WHERE design_id = ? ORDER BY app, external_id",
        )
        .bind(id)
        .fetch_all(db)
        .await?;
        out.push(DesignSnap {
            name,
            description,
            source,
            license,
            name_manual,
            cover,
            tags,
            favorite,
            files,
            sources,
        });
    }
    out.sort_by(|a, b| (&a.name, &a.files).cmp(&(&b.name, &b.files)));

    let cols: Vec<(i64, String, String, Option<String>)> = sqlx::query_as(
        "SELECT c.id, c.name, c.description, (SELECT name FROM design WHERE id = c.cover_design_id)
         FROM collection c ORDER BY c.name",
    )
    .fetch_all(db)
    .await?;
    let mut collections = Vec::new();
    for (id, name, description, cover) in cols {
        let items: Vec<String> = sqlx::query_scalar(
            "SELECT d.name FROM collection_item ci JOIN design d ON d.id = ci.design_id
             WHERE ci.collection_id = ? ORDER BY ci.position, ci.added_at",
        )
        .bind(id)
        .fetch_all(db)
        .await?;
        collections.push(CollectionSnap {
            name,
            description,
            cover,
            items,
        });
    }

    let libs: Vec<(i64, String, String, String, String)> = sqlx::query_as(
        "SELECT id, name, kind, CASE grouping_subfolders WHEN 1 THEN 'tree' WHEN 2 THEN 'auto' WHEN 3 THEN 'whole' ELSE grouping END,
         ignore_patterns FROM library ORDER BY name",
    )
    .fetch_all(db)
    .await?;
    let mut libraries = Vec::new();
    for (id, name, kind, grouping, ignore_patterns) in libs {
        let folders = sqlx::query_as(
            "SELECT folder, CASE subfolders WHEN 1 THEN 'tree' WHEN 2 THEN 'auto' WHEN 3 THEN 'whole' ELSE grouping END
             FROM library_folder_grouping WHERE library_id = ? ORDER BY folder",
        )
        .bind(id)
        .fetch_all(db)
        .await?;
        libraries.push(LibrarySnap {
            name,
            kind,
            grouping,
            ignore_patterns,
            folders,
        });
    }
    let user_settings = sqlx::query_as("SELECT key, value FROM user_setting ORDER BY key")
        .fetch_all(db)
        .await?;
    Ok(Snapshot {
        designs: out,
        collections,
        libraries,
        user_settings,
    })
}
