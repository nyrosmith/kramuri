//! Free tags. Stored normalized (trimmed, lowercase, NFC, single spaces). `:` is allowed
//! and reserved as separator for future structured tags (`material:sperrholz`); the MVP
//! does not interpret it. `,` is not allowed (it separates OR values in the search syntax).

use std::collections::HashSet;

use anyhow::{Result, bail};
use serde::Serialize;
use sqlx::SqliteConnection;
use unicode_normalization::UnicodeNormalization;

use crate::state::App;

pub const MAX_LEN: usize = 64;

pub fn normalize(raw: &str) -> String {
    let nfc: String = raw.nfc().collect();
    nfc.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .nfc()
        .collect()
}

pub fn validate(raw: &str) -> Result<String> {
    let t = normalize(raw);
    if t.is_empty() {
        bail!("tag must not be empty");
    }
    if t.contains(',') || t.contains('"') {
        bail!("tag must not contain ',' or '\"'");
    }
    if t.chars().count() > MAX_LEN {
        bail!("tag is too long (max {MAX_LEN} characters)");
    }
    Ok(t)
}

pub async fn tag_id(conn: &mut SqliteConnection, name: &str) -> Result<i64> {
    sqlx::query("INSERT OR IGNORE INTO tag (name) VALUES (?)")
        .bind(name)
        .execute(&mut *conn)
        .await?;
    Ok(sqlx::query_scalar("SELECT id FROM tag WHERE name = ?")
        .bind(name)
        .fetch_one(&mut *conn)
        .await?)
}

/// Adds and removes tags on several designs at once.
pub async fn apply(app: &App, design_ids: &[i64], add: &[String], remove: &[String]) -> Result<()> {
    let add: Vec<String> = add.iter().map(|t| validate(t)).collect::<Result<_>>()?;
    let remove: Vec<String> = remove.iter().map(|t| normalize(t)).collect();
    let mut tx = app.db.begin().await?;
    for t in &add {
        let id = tag_id(&mut tx, t).await?;
        for d in design_ids {
            // Adding by hand makes an automatic assignment manual.
            sqlx::query(
                "INSERT INTO design_tag (design_id, tag_id, source) SELECT id, ?, 'manual' FROM design WHERE id = ?
                 ON CONFLICT (design_id, tag_id) DO UPDATE SET source = 'manual'",
            )
            .bind(id)
            .bind(d)
            .execute(&mut *tx)
            .await?;
        }
    }
    for t in &remove {
        for d in design_ids {
            let removed = sqlx::query(
                "DELETE FROM design_tag WHERE design_id = ? AND tag_id = (SELECT id FROM tag WHERE name = ?)",
            )
            .bind(d)
            .bind(t)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            // Remembered, so folder tags never bring it back for this design.
            if removed > 0 {
                tombstone(&mut tx, *d, t).await?;
            }
        }
    }
    for d in design_ids {
        crate::design::touch(&mut tx, *d).await?;
    }
    delete_unused(&mut tx).await?;
    tx.commit().await?;
    app.search.index_designs(design_ids).await?;
    Ok(())
}

pub async fn tombstone(conn: &mut SqliteConnection, design_id: i64, tag: &str) -> Result<()> {
    sqlx::query(
        "INSERT OR IGNORE INTO design_tag_tombstone (design_id, tag, created_at) VALUES (?, ?, ?)",
    )
    .bind(design_id)
    .bind(tag)
    .bind(crate::db::now())
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn delete_unused(conn: &mut SqliteConnection) -> Result<()> {
    sqlx::query(
        "DELETE FROM tag WHERE NOT EXISTS (SELECT 1 FROM design_tag WHERE tag_id = tag.id)",
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// Renames a tag. If the new name already exists, both are merged.
pub async fn rename(app: &App, from: &str, to: &str) -> Result<()> {
    merge(app, &[from.to_string()], to).await
}

/// Merges tags into `into` (created if needed).
pub async fn merge(app: &App, sources: &[String], into: &str) -> Result<()> {
    let into = validate(into)?;
    let mut tx = app.db.begin().await?;
    let target = tag_id(&mut tx, &into).await?;
    let mut affected: HashSet<i64> = HashSet::new();
    for s in sources {
        let s = normalize(s);
        if s == into {
            continue;
        }
        let Some(src): Option<i64> = sqlx::query_scalar("SELECT id FROM tag WHERE name = ?")
            .bind(&s)
            .fetch_optional(&mut *tx)
            .await?
        else {
            continue;
        };
        let designs: Vec<i64> =
            sqlx::query_scalar("SELECT design_id FROM design_tag WHERE tag_id = ?")
                .bind(src)
                .fetch_all(&mut *tx)
                .await?;
        affected.extend(&designs);
        // Renamed/merged tags are the user's choice: they become manual, and the old
        // name is tombstoned where it was automatic so folder tags don't re-add it.
        let auto: Vec<i64> = sqlx::query_scalar(
            "SELECT design_id FROM design_tag WHERE tag_id = ? AND source = 'auto_folder'",
        )
        .bind(src)
        .fetch_all(&mut *tx)
        .await?;
        for d in auto {
            tombstone(&mut tx, d, &s).await?;
        }
        sqlx::query(
            "INSERT INTO design_tag (design_id, tag_id, source) SELECT design_id, ?, 'manual' FROM design_tag WHERE tag_id = ?
             ON CONFLICT (design_id, tag_id) DO UPDATE SET source = 'manual'",
        )
        .bind(target)
        .bind(src)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM tag WHERE id = ?")
            .bind(src)
            .execute(&mut *tx)
            .await?;
    }
    delete_unused(&mut tx).await?;
    tx.commit().await?;
    let ids: Vec<i64> = affected.into_iter().collect();
    app.search.index_designs(&ids).await?;
    Ok(())
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct TagCount {
    pub name: String,
    pub count: i64,
}

pub async fn list(app: &App) -> Result<Vec<TagCount>> {
    Ok(sqlx::query_as(
        "SELECT t.name, COUNT(dt.design_id) AS count FROM tag t
         LEFT JOIN design_tag dt ON dt.tag_id = t.id GROUP BY t.id ORDER BY t.name",
    )
    .fetch_all(&app.db)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization() {
        assert_eq!(normalize("  Holz  "), "holz");
        assert_eq!(normalize("Rote   Farbe"), "rote farbe");
        assert_eq!(normalize("Material:Sperrholz"), "material:sperrholz");
        // Combining diaeresis → precomposed (NFC)
        assert_eq!(normalize("Schlu\u{308}ssel"), "schl\u{fc}ssel");
        assert!(validate("  ").is_err());
        assert!(validate("a,b").is_err());
    }
}
