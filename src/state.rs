use std::path::PathBuf;
use std::sync::Arc;

use crate::config::Config;
use crate::db::Db;
use crate::indexer::Indexer;
use crate::search::SearchIndex;

pub type AppState = Arc<App>;

pub struct App {
    pub cfg: Config,
    /// Effective preview and upload folders (changeable at runtime, see `storage`).
    pub dirs: std::sync::RwLock<crate::storage::Dirs>,
    pub db: Db,
    pub indexer: Indexer,
    pub search: Arc<dyn SearchIndex>,
    pub env_password_hash: std::sync::OnceLock<Option<String>>,
    pub update: crate::update::Updater,
    /// Download tickets for program links ("Open in OrcaSlicer").
    pub tickets: crate::apps::Tickets,
}

impl App {
    pub fn dirs(&self) -> crate::storage::Dirs {
        self.dirs.read().unwrap().clone()
    }
    pub fn preview_dir(&self) -> PathBuf {
        self.dirs.read().unwrap().previews.clone()
    }
    pub fn managed_dir(&self) -> PathBuf {
        self.dirs.read().unwrap().uploads.clone()
    }
    /// Folders owned by Kramuri; external libraries must neither contain nor lie inside them.
    pub fn own_dirs(&self) -> [PathBuf; 3] {
        [
            self.cfg.data_dir.clone(),
            self.preview_dir(),
            self.managed_dir(),
        ]
    }
}

/// Runs a longer change to completion even when the browser gives up on the request
/// (axum drops a handler whose connection closes, which could stop it halfway).
pub async fn detached<T, F>(fut: F) -> anyhow::Result<T>
where
    F: std::future::Future<Output = anyhow::Result<T>> + Send + 'static,
    T: Send + 'static,
{
    tokio::spawn(fut).await?
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GIT_COMMIT: &str = env!("KRAMURI_GIT_COMMIT");
