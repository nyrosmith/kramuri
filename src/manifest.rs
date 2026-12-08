//! `DesignManifest` v1: all user metadata of a design plus its file list. Used for the
//! JSON export now; later the sidecar and exchange format. The schema is documented in
//! `docs/manifest.md` and must stay backwards compatible (new optional fields only).

use std::collections::HashSet;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::db::{Db, now};
use crate::library::grouping;

pub const SCHEMA: &str = "https://kramuri.invalid/schema/design-manifest";
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DesignManifest {
    #[serde(rename = "$schema")]
    pub schema: String,
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Path (as in `files`) of the manually chosen cover, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    pub files: Vec<ManifestFile>,
    /// Unix seconds.
    pub created_at: i64,
    pub updated_at: i64,
    pub exported_at: i64,
    pub generator: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ManifestFile {
    /// Relative, `/`-separated path inside the design (same as in the ZIP export).
    pub path: String,
    /// `blake3:<hex>`; absent if the file was not hashed yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    pub size: u64,
    #[serde(rename = "type")]
    pub file_type: String,
    pub category: String,
}

/// A file of a design with its path inside the export.
pub struct ExportFile {
    pub id: i64,
    pub library_id: i64,
    pub rel_path: String,
    pub export_path: String,
    pub size: i64,
    pub hash: Option<String>,
    pub file_type: String,
    pub category: String,
    pub status: String,
}

/// Export paths: managed files keep their structure below the design folder, external
/// files use their file name. Collisions get a ` (2)` suffix.
pub async fn export_files(db: &Db, design_id: i64) -> Result<Vec<ExportFile>> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: i64,
        library_id: i64,
        kind: String,
        rel_path: String,
        size: i64,
        hash: Option<String>,
        file_type: String,
        category: String,
        status: String,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT f.id, f.library_id, l.kind, f.rel_path, f.size, f.hash, f.file_type, f.category, f.status
         FROM file f JOIN library l ON l.id = f.library_id WHERE f.design_id = ? ORDER BY f.rel_path",
    )
    .bind(design_id)
    .fetch_all(db)
    .await?;
    let mut used: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for Row {
        id,
        library_id,
        kind,
        rel_path: rel,
        size,
        hash,
        file_type,
        category,
        status,
    } in rows
    {
        let base = if kind == "managed" {
            rel.split_once('/')
                .map(|x| x.1.to_string())
                .unwrap_or(rel.clone())
        } else {
            grouping::split_rel(&rel).1.to_string()
        };
        let mut path = base.clone();
        let mut n = 2;
        while !used.insert(path.to_lowercase()) {
            path = crate::managed::with_suffix(&base, n);
            n += 1;
        }
        out.push(ExportFile {
            id,
            library_id,
            rel_path: rel,
            export_path: path,
            size,
            hash,
            file_type,
            category,
            status,
        });
    }
    Ok(out)
}

pub async fn build(db: &Db, design_id: i64) -> Result<DesignManifest> {
    let (name, description, source, license, cover, created_at, updated_at): (
        String,
        String,
        String,
        String,
        Option<i64>,
        i64,
        i64,
    ) = sqlx::query_as(
        "SELECT name, description, source, license, cover_file_id, created_at, updated_at FROM design WHERE id = ?",
    )
    .bind(design_id)
    .fetch_one(db)
    .await?;
    let tags: Vec<String> = sqlx::query_scalar(
        "SELECT t.name FROM design_tag dt JOIN tag t ON t.id = dt.tag_id WHERE dt.design_id = ? ORDER BY t.name",
    )
    .bind(design_id)
    .fetch_all(db)
    .await?;
    let files = export_files(db, design_id).await?;
    Ok(DesignManifest {
        schema: SCHEMA.into(),
        version: VERSION,
        name,
        description,
        source,
        license,
        tags,
        cover: cover.and_then(|c| {
            files
                .iter()
                .find(|f| f.id == c)
                .map(|f| f.export_path.clone())
        }),
        files: files
            .iter()
            .map(|f| ManifestFile {
                path: f.export_path.clone(),
                hash: f.hash.as_ref().map(|h| format!("blake3:{h}")),
                size: f.size as u64,
                file_type: f.file_type.clone(),
                category: f.category.clone(),
            })
            .collect(),
        created_at,
        updated_at,
        exported_at: now(),
        generator: format!("kramuri {}", crate::state::VERSION),
    })
}
