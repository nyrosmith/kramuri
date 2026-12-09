pub mod api;
pub mod apps;
pub mod auth;
pub mod backup;
pub mod config;
pub mod data_migrations;
pub mod db;
pub mod design;
pub mod duplicates;
pub mod error;
pub mod folder_tags;
pub mod handlers;
pub mod import;
pub mod indexer;
pub mod library;
pub mod managed;
pub mod manifest;
pub mod preview;
pub mod registry;
pub mod relink;
pub mod search;
pub mod snapshot;
pub mod state;
pub mod storage;
pub mod tags;
pub mod update;
pub mod web;

use std::sync::Arc;

use anyhow::{Context, Result};

use crate::config::Config;
use crate::state::{App, AppState};

/// Creates the data directories, opens the database and builds the shared state.
pub async fn init(cfg: Config) -> Result<AppState> {
    std::fs::create_dir_all(&cfg.data_dir)
        .with_context(|| format!("creating {}", cfg.data_dir.display()))?;
    let db = db::open(&cfg.db_path()).await?;
    let dirs = storage::load(&cfg, &db).await?;
    for dir in [
        dirs.previews.clone(),
        dirs.uploads.clone(),
        cfg.themes_dir(),
        cfg.tmp_dir(),
    ] {
        std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    library::ensure_managed(&db, &dirs.uploads).await?;
    let fts = search::fts::FtsIndex::new(db.clone());
    // A migration may ask for a full rebuild of the search index (new columns).
    let rebuild: Option<String> =
        sqlx::query_scalar("SELECT value FROM instance_setting WHERE key = 'search_rebuild'")
            .fetch_optional(&db)
            .await?;
    if rebuild.is_some() {
        use search::SearchIndex;
        fts.rebuild().await?;
        sqlx::query("DELETE FROM instance_setting WHERE key = 'search_rebuild'")
            .execute(&db)
            .await?;
    } else {
        fts.warm().await?;
    }
    let app = Arc::new(App {
        cfg,
        dirs: std::sync::RwLock::new(dirs),
        db,
        indexer: indexer::Indexer::new(),
        search: Arc::new(fts),
        env_password_hash: std::sync::OnceLock::new(),
        update: update::Updater::default(),
        tickets: apps::Tickets::default(),
    });
    data_migrations::run(&app).await?;
    preview::follow_preview_dir(&app).await?;
    Ok(app)
}
