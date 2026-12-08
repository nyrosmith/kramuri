//! Cover image of a design and the design's categories.
//!
//! Cover: 1. manually chosen file (if it has a ready preview), 2. first file with a ready
//! preview by category rank image → vector → mesh → machine_code → cad, 3. generic icon of
//! the most important category.

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;

use crate::db::Db;
use crate::registry::registry;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DesignVisual {
    /// File whose preview is the cover; `None` → generic icon of `icon_category`.
    pub cover_file_id: Option<i64>,
    pub icon_category: String,
    /// Categories of the design's present files (all files if none is present).
    pub categories: Vec<String>,
}

#[derive(sqlx::FromRow)]
struct Row {
    design_id: i64,
    file_id: i64,
    category: String,
    file_status: String,
    preview_status: Option<String>,
    manual_cover: Option<i64>,
}

pub async fn visuals(
    db: &Db,
    design_ids: &[i64],
) -> Result<HashMap<i64, DesignVisual>, sqlx::Error> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT f.design_id, f.id AS file_id, f.category, f.status AS file_status,
                p.status AS preview_status, d.cover_file_id AS manual_cover
         FROM file f JOIN design d ON d.id = f.design_id LEFT JOIN preview p ON p.file_id = f.id
         WHERE f.design_id IN (SELECT value FROM json_each(?))
         ORDER BY f.id",
    )
    .bind(serde_json::to_string(design_ids).unwrap_or_default())
    .fetch_all(db)
    .await?;
    let mut grouped: HashMap<i64, Vec<Row>> = HashMap::new();
    for r in rows {
        grouped.entry(r.design_id).or_default().push(r);
    }
    Ok(grouped
        .into_iter()
        .map(|(id, rows)| (id, compute(&rows)))
        .collect())
}

fn compute(rows: &[Row]) -> DesignVisual {
    let reg = registry();
    let ready = |r: &&Row| r.preview_status.as_deref() == Some("ready");

    let manual = rows
        .first()
        .and_then(|r| r.manual_cover)
        .filter(|id| rows.iter().filter(ready).any(|r| r.file_id == *id));
    let auto = || {
        rows.iter()
            .filter(ready)
            .filter_map(|r| {
                reg.category(&r.category)?
                    .cover_rank
                    .map(|rank| (rank, r.file_id))
            })
            .min()
            .map(|(_, id)| id)
    };

    let present: BTreeSet<&str> = rows
        .iter()
        .filter(|r| r.file_status == "present")
        .map(|r| r.category.as_str())
        .collect();
    let cats: BTreeSet<&str> = if present.is_empty() {
        rows.iter().map(|r| r.category.as_str()).collect()
    } else {
        present
    };
    let mut categories: Vec<String> = cats.iter().map(|s| s.to_string()).collect();
    categories.sort_by_key(|c| reg.category(c).map(|c| c.importance).unwrap_or(u8::MAX));
    DesignVisual {
        cover_file_id: manual.or_else(auto),
        icon_category: categories
            .first()
            .cloned()
            .unwrap_or_else(|| "other".into()),
        categories,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(file_id: i64, category: &str, ready: bool) -> Row {
        Row {
            design_id: 1,
            file_id,
            category: category.into(),
            file_status: "present".into(),
            preview_status: Some(if ready { "ready" } else { "unsupported" }.into()),
            manual_cover: None,
        }
    }

    #[test]
    fn cover_ranking() {
        // cad, mesh, vector, image — all ready → image wins
        let rows = vec![
            row(1, "cad", true),
            row(2, "mesh", true),
            row(3, "vector", true),
            row(4, "image", true),
        ];
        assert_eq!(compute(&rows).cover_file_id, Some(4));
        // without image → vector
        assert_eq!(compute(&rows[..3]).cover_file_id, Some(3));
        // mesh preview not ready → cad
        let rows = vec![
            row(1, "cad", true),
            row(2, "mesh", false),
            row(5, "machine_code", true),
        ];
        assert_eq!(compute(&rows).cover_file_id, Some(5));
        // documents never become covers
        let rows = vec![row(1, "document", true)];
        assert_eq!(compute(&rows).cover_file_id, None);
    }

    #[test]
    fn manual_cover_wins_if_ready() {
        let mut rows = vec![
            row(1, "image", true),
            row(2, "cad", true),
            row(3, "vector", false),
        ];
        for r in &mut rows {
            r.manual_cover = Some(2);
        }
        assert_eq!(compute(&rows).cover_file_id, Some(2));
        for r in &mut rows {
            r.manual_cover = Some(3);
        }
        assert_eq!(compute(&rows).cover_file_id, Some(1));
    }

    #[test]
    fn icon_and_categories() {
        let rows = vec![
            row(1, "machine_code", false),
            row(2, "mesh", false),
            row(3, "cad", false),
        ];
        let v = compute(&rows);
        assert_eq!(v.cover_file_id, None);
        assert_eq!(v.icon_category, "cad");
        assert_eq!(v.categories, vec!["cad", "mesh", "machine_code"]);
    }

    #[test]
    fn missing_files_do_not_count_for_categories() {
        let mut rows = vec![row(1, "vector", false), row(2, "image", true)];
        rows[1].file_status = "missing".into();
        assert_eq!(compute(&rows).categories, vec!["vector"]);
        rows[0].file_status = "missing".into();
        assert_eq!(compute(&rows).categories, vec!["vector", "image"]);
    }
}
