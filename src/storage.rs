//! Preview and upload folders. Fixed when set in the config (env, TOML, CLI); otherwise
//! chosen in the UI at runtime (stored in `instance_setting`), else inside the data
//! directory. The database always stays in the data directory (D28).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::config::Config;
use crate::db::Db;
use crate::state::App;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Previews,
    Uploads,
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Kind::Previews => "storage.preview_dir",
            Kind::Uploads => "storage.upload_dir",
        }
    }

    /// Set in the config: not changeable in the UI.
    pub fn configured(self, cfg: &Config) -> Option<&PathBuf> {
        match self {
            Kind::Previews => cfg.preview_dir.as_ref(),
            Kind::Uploads => cfg.upload_dir.as_ref(),
        }
    }

    pub fn default_dir(self, cfg: &Config) -> PathBuf {
        match self {
            Kind::Previews => cfg.data_dir.join("previews"),
            Kind::Uploads => cfg.data_dir.join("managed"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Dirs {
    pub previews: PathBuf,
    pub uploads: PathBuf,
}

impl Dirs {
    pub fn get(&self, kind: Kind) -> &PathBuf {
        match kind {
            Kind::Previews => &self.previews,
            Kind::Uploads => &self.uploads,
        }
    }

    fn set(&mut self, kind: Kind, dir: PathBuf) {
        match kind {
            Kind::Previews => self.previews = dir,
            Kind::Uploads => self.uploads = dir,
        }
    }
}

async fn stored(db: &Db, kind: Kind) -> Result<Option<PathBuf>> {
    let v: Option<String> = sqlx::query_scalar("SELECT value FROM instance_setting WHERE key = ?")
        .bind(kind.key())
        .fetch_optional(db)
        .await?;
    Ok(v.map(PathBuf::from))
}

/// Effective folders at startup: config, then UI setting, then default.
pub async fn load(cfg: &Config, db: &Db) -> Result<Dirs> {
    let pick = async |kind: Kind| -> Result<PathBuf> {
        Ok(match kind.configured(cfg) {
            Some(p) => p.clone(),
            None => stored(db, kind)
                .await?
                .unwrap_or_else(|| kind.default_dir(cfg)),
        })
    };
    Ok(Dirs {
        previews: pick(Kind::Previews).await?,
        uploads: pick(Kind::Uploads).await?,
    })
}

/// Checks a folder chosen in the UI: an existing, writable directory that does not overlap
/// with a library, the other storage folder or (as parent) the data directory.
pub async fn validate(app: &App, kind: Kind, dir: &Path) -> Result<PathBuf, String> {
    if !dir.is_absolute() {
        return Err("path must be absolute".into());
    }
    let canon = crate::library::canonicalize(dir)
        .map_err(|_| "path does not exist or is not accessible".to_string())?;
    if !canon.is_dir() {
        return Err("path is not a directory".into());
    }
    let overlaps = |other: &Path| canon.starts_with(other) || other.starts_with(&canon);
    if let Ok(data) = crate::library::canonicalize(&app.cfg.data_dir)
        && data.starts_with(&canon)
    {
        return Err("path must not contain the data directory".into());
    }
    let other = match kind {
        Kind::Previews => Kind::Uploads,
        Kind::Uploads => Kind::Previews,
    };
    if let Ok(o) = crate::library::canonicalize(app.dirs().get(other))
        && overlaps(&o)
    {
        return Err("previews and uploads need separate folders".into());
    }
    let libs = crate::library::list(&app.db)
        .await
        .map_err(|e| e.to_string())?;
    for lib in libs.iter().filter(|l| !l.is_managed()) {
        if let Ok(root) = crate::library::canonicalize(lib.root())
            && overlaps(&root)
        {
            return Err(format!("path overlaps with the library {:?}", lib.name));
        }
    }
    let probe = canon.join(format!(".kramuri-write-test-{}", rand::random::<u32>()));
    std::fs::write(&probe, b"")
        .and_then(|_| std::fs::remove_file(&probe))
        .map_err(|_| "folder is not writable".to_string())?;
    Ok(canon)
}

/// Switches a folder at runtime (`None` = back to the default). The content is not
/// moved: previews missing in the new folder are generated again; a still empty upload
/// folder shows the uploads as offline until they are copied over.
pub async fn switch(app: &crate::state::AppState, kind: Kind, dir: Option<PathBuf>) -> Result<()> {
    let target = dir.clone().unwrap_or_else(|| kind.default_dir(&app.cfg));
    std::fs::create_dir_all(&target).with_context(|| format!("creating {}", target.display()))?;
    match &dir {
        Some(d) => {
            sqlx::query("INSERT OR REPLACE INTO instance_setting (key, value) VALUES (?, ?)")
                .bind(kind.key())
                .bind(d.display().to_string())
                .execute(&app.db)
                .await?;
        }
        None => {
            sqlx::query("DELETE FROM instance_setting WHERE key = ?")
                .bind(kind.key())
                .execute(&app.db)
                .await?;
        }
    }
    match kind {
        Kind::Previews => {
            app.dirs.write().unwrap().set(kind, target);
            crate::preview::follow_preview_dir(app).await?;
            app.indexer.wake();
        }
        Kind::Uploads => {
            let _scan = app.indexer.lock_scans("switch upload folder").await;
            app.dirs.write().unwrap().set(kind, target.clone());
            let lib = crate::library::ensure_managed(&app.db, &target).await?;
            drop(_scan);
            crate::indexer::refresh_watches(app).await;
            app.indexer.request_scan(lib.id);
        }
    }
    Ok(())
}
