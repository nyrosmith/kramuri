//! Background hashing (phase 3 of the initialization, and after file changes).

use std::path::Path;

use anyhow::Result;

use crate::library;
use crate::state::App;

pub fn hash_file(path: &Path) -> Result<String> {
    let mut hasher = blake3::Hasher::new();
    let file = std::fs::File::open(path)?;
    hasher.update_reader(file)?;
    Ok(hasher.finalize().to_hex().to_string())
}

/// Hashes up to `limit` files that have no hash yet. Returns the number processed.
pub async fn hash_batch(app: &App, limit: i64) -> Result<usize> {
    let rows: Vec<(i64, String, i64, i64, String)> = sqlx::query_as(
        "SELECT f.id, f.rel_path, f.size, f.mtime, l.root_path
         FROM file f JOIN library l ON l.id = f.library_id
         WHERE f.hash IS NULL AND f.error IS NULL AND f.status = 'present' AND l.status = 'online'
         ORDER BY f.id LIMIT ?",
    )
    .bind(limit)
    .fetch_all(&app.db)
    .await?;
    let n = rows.len();
    for (id, rel, size, mtime, root) in rows {
        let root = std::path::PathBuf::from(root);
        let result = tokio::task::spawn_blocking(move || -> Result<String> {
            let path = library::resolve_within(&root, &rel)
                .ok_or_else(|| anyhow::anyhow!("unsafe path"))?;
            let real = library::ensure_inside(&root, &path)?;
            hash_file(&real)
        })
        .await?;
        app.indexer.count_hashed();
        match result {
            Ok(hash) => {
                // Only store if the file did not change in the meantime.
                sqlx::query("UPDATE file SET hash = ? WHERE id = ? AND size = ? AND mtime = ?")
                    .bind(hash)
                    .bind(id)
                    .bind(size)
                    .bind(mtime)
                    .execute(&app.db)
                    .await?;
            }
            Err(e) => {
                tracing::warn!("hashing file {id} failed: {e:#}");
                sqlx::query("UPDATE file SET error = ? WHERE id = ?")
                    .bind(format!("{e:#}"))
                    .bind(id)
                    .execute(&app.db)
                    .await?;
            }
        }
    }
    advance_phases(app).await?;
    if n > 0 {
        crate::duplicates::prune_ignores(&app.db).await?;
    }
    Ok(n)
}

/// Moves libraries to the next initialization phase once the current one is done.
pub async fn advance_phases(app: &App) -> Result<()> {
    sqlx::query(
        "UPDATE library SET init_phase = 'processing' WHERE init_phase = 'hashing' AND NOT EXISTS (
            SELECT 1 FROM file f WHERE f.library_id = library.id
            AND f.hash IS NULL AND f.error IS NULL AND f.status = 'present')",
    )
    .execute(&app.db)
    .await?;
    sqlx::query(
        "UPDATE library SET init_phase = 'ready' WHERE init_phase = 'processing' AND NOT EXISTS (
            SELECT 1 FROM file f JOIN preview p ON p.file_id = f.id
            WHERE f.library_id = library.id AND p.status = 'pending' AND f.status = 'present')",
    )
    .execute(&app.db)
    .await?;
    Ok(())
}
