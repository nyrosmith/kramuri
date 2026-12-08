//! Database backups (tags, collections, assignments, settings – everything that is not
//! derived from the files). Manual at any time; automatic on a configurable interval,
//! off by default. Backups are consistent copies made with `VACUUM INTO` while running.
//! Restoring: stop Kramuri and copy a backup over `<data>/kramuri.db`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::state::{App, AppState};

const SETTINGS_KEY: &str = "backup.settings";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Hours between automatic backups; 0 = off.
    pub interval_hours: u32,
    /// Automatic backups kept (older ones are deleted; manual ones never).
    pub keep: u32,
    /// Target folder; `None` = `<data>/backups`.
    pub dir: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            interval_hours: 0,
            keep: 7,
            dir: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Auto,
    Manual,
}

#[derive(Debug, Serialize)]
pub struct Backup {
    pub name: String,
    pub size: u64,
    pub created: i64,
    pub kind: Kind,
}

pub async fn settings(app: &App) -> Result<Settings> {
    let v: Option<String> = sqlx::query_scalar("SELECT value FROM instance_setting WHERE key = ?")
        .bind(SETTINGS_KEY)
        .fetch_optional(&app.db)
        .await?;
    Ok(v.and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default())
}

pub async fn save_settings(app: &App, s: &Settings) -> Result<()> {
    sqlx::query("INSERT OR REPLACE INTO instance_setting (key, value) VALUES (?, ?)")
        .bind(SETTINGS_KEY)
        .bind(serde_json::to_string(s)?)
        .execute(&app.db)
        .await?;
    Ok(())
}

pub fn dir(app: &App, s: &Settings) -> PathBuf {
    s.dir
        .clone()
        .unwrap_or_else(|| app.cfg.data_dir.join("backups"))
}

/// `2026-10-02 14:05:09` UTC as `20261002-140509` (no time zone crate needed).
fn stamp(unix: i64) -> String {
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}{m:02}{d:02}-{:02}{:02}{:02}",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

fn parse_name(name: &str) -> Option<Kind> {
    let rest = name.strip_prefix("kramuri-")?.strip_suffix(".db")?;
    let (stamp, kind) = rest.rsplit_once('-')?;
    if stamp.len() != 15 || !stamp.chars().all(|c| c.is_ascii_digit() || c == '-') {
        return None;
    }
    match kind {
        "auto" => Some(Kind::Auto),
        "manual" => Some(Kind::Manual),
        _ => None,
    }
}

/// Backups in the folder, newest first.
pub fn list(dir: &Path) -> Vec<Backup> {
    let mut out: Vec<Backup> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    let kind = parse_name(&name)?;
                    let meta = e.metadata().ok()?;
                    let created = meta
                        .modified()
                        .ok()?
                        .duration_since(std::time::UNIX_EPOCH)
                        .ok()?
                        .as_secs() as i64;
                    Some(Backup {
                        name,
                        size: meta.len(),
                        created,
                        kind,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| b.name.cmp(&a.name));
    out
}

/// A file of the backup folder by name (only backup names, no paths).
pub fn path_of(dir: &Path, name: &str) -> Option<PathBuf> {
    parse_name(name).map(|_| dir.join(name))
}

/// Makes a backup now; automatic ones beyond `keep` are deleted afterwards.
pub async fn run(app: &App, kind: Kind) -> Result<Backup> {
    let s = settings(app).await?;
    let dir = dir(app, &s);
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let suffix = if kind == Kind::Auto { "auto" } else { "manual" };
    let name = format!("kramuri-{}-{suffix}.db", stamp(crate::db::now()));
    let target = dir.join(&name);
    // VACUUM INTO refuses existing files; write under a temporary name, then rename, so
    // an interrupted backup never looks like a complete one.
    let tmp = dir.join(format!(".{name}.part"));
    let _ = std::fs::remove_file(&tmp);
    sqlx::query("VACUUM INTO ?")
        .bind(tmp.to_string_lossy().into_owned())
        .execute(&app.db)
        .await
        .with_context(|| format!("writing backup to {}", dir.display()))?;
    std::fs::rename(&tmp, &target)?;
    let size = std::fs::metadata(&target)?.len();
    tracing::info!("database backup {} ({} KB)", target.display(), size / 1024);
    if kind == Kind::Auto {
        for old in list(&dir)
            .into_iter()
            .filter(|b| b.kind == Kind::Auto)
            .skip(s.keep.max(1) as usize)
        {
            let _ = std::fs::remove_file(dir.join(&old.name));
        }
    }
    Ok(Backup {
        name,
        size,
        created: crate::db::now(),
        kind,
    })
}

/// Background loop: an automatic backup when the newest one is older than the interval.
pub async fn scheduler(app: AppState) {
    loop {
        if let Err(e) = tick(&app).await {
            tracing::error!("automatic backup failed: {e:#}");
        }
        tokio::time::sleep(Duration::from_secs(600)).await;
    }
}

async fn tick(app: &App) -> Result<()> {
    let s = settings(app).await?;
    if s.interval_hours == 0 {
        return Ok(());
    }
    let last = list(&dir(app, &s))
        .into_iter()
        .filter(|b| b.kind == Kind::Auto)
        .map(|b| b.created)
        .max()
        .unwrap_or(0);
    if crate::db::now() - last >= i64::from(s.interval_hours) * 3600 {
        run(app, Kind::Auto).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_and_names() {
        assert_eq!(stamp(0), "19700101-000000");
        assert_eq!(stamp(1_790_946_309), "20261002-130509");
        assert_eq!(
            parse_name("kramuri-20261002-110509-auto.db"),
            Some(Kind::Auto)
        );
        assert_eq!(
            parse_name("kramuri-20261002-110509-manual.db"),
            Some(Kind::Manual)
        );
        assert_eq!(parse_name("../kramuri.db"), None);
        assert_eq!(parse_name("kramuri-x/../../etc-auto.db"), None);
    }
}
