//! Configuration: defaults, optionally overridden by a TOML file, then by `KRAMURI_*` env vars.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Root for all data: database, preview cache, managed library, themes.
    pub data_dir: PathBuf,
    /// Preview cache elsewhere (e.g. on a NAS); default `<data_dir>/previews`.
    pub preview_dir: Option<PathBuf>,
    /// Uploads (managed library) elsewhere; default `<data_dir>/managed`.
    pub upload_dir: Option<PathBuf>,
    pub bind: String,
    /// Optional plaintext password. When set, it overrides a password set in the UI.
    pub password: Option<String>,
    /// Issue tracker URL shown as feedback link. Hidden when unset.
    pub feedback_url: Option<String>,
    /// Periodic rescan of all libraries, in seconds (0 disables).
    pub rescan_interval_secs: u64,
    /// Filesystem watcher debounce, in milliseconds.
    pub watch_debounce_ms: u64,
    /// Days after which missing files are removed from the index.
    pub missing_retention_days: u64,
    /// Number of parallel preview/metadata jobs.
    pub job_concurrency: usize,
    /// Timeout per preview/metadata job, in seconds.
    pub job_timeout_secs: u64,
    /// Files larger than this are not processed by handlers (bytes).
    pub job_max_file_size: u64,
    /// Run handler jobs in a separate process (killable on timeout). Disable only for debugging.
    pub job_subprocess: bool,
    /// Edge length of generated previews in pixels.
    pub preview_size: u32,
    /// STL/3MF files above this size are not rendered automatically in the browser (bytes).
    pub client_render_max_file_size: u64,
    /// Maximum size of a client-rendered preview upload (bytes).
    pub client_preview_max_bytes: u64,
    /// Maximum edge length of a client-rendered preview (pixels).
    pub client_preview_max_dimension: u32,
    /// Maximum size of one upload request (bytes).
    pub upload_max_size: u64,
    /// ZIP import: maximum total uncompressed size (bytes).
    pub zip_max_total_size: u64,
    /// ZIP import: maximum number of entries.
    pub zip_max_entries: usize,
    /// ZIP import: maximum compression ratio per entry (zip bomb protection).
    pub zip_max_ratio: u64,
    /// Session lifetime in days.
    pub session_days: u64,
    /// Daily check for new releases on GitHub. `None` = chosen in the UI (default on);
    /// a configured value locks the setting.
    pub update_check: Option<bool>,
    /// Executable used for handler subprocesses (default: the running binary).
    #[serde(skip)]
    #[doc(hidden)]
    pub job_worker_exe: Option<PathBuf>,
    /// Artificial delay per handler job (tests of the job timeout only).
    #[serde(skip)]
    #[doc(hidden)]
    pub job_test_delay_ms: u64,
    /// Open the web UI in the default browser after start (default on Windows, where the
    /// program is typically started by double-click).
    pub open_browser: bool,
    /// `bind` was set explicitly (env, CLI, file): then a busy port is an error instead of
    /// falling back to the next free one.
    #[serde(skip)]
    pub bind_explicit: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            data_dir: default_data_dir(),
            preview_dir: None,
            upload_dir: None,
            // Only this machine by default: without a password everyone on the network
            // could use the instance. Containers set KRAMURI_BIND=0.0.0.0:8080.
            bind: "127.0.0.1:8080".into(),
            password: None,
            feedback_url: None,
            rescan_interval_secs: 3600,
            watch_debounce_ms: 2000,
            missing_retention_days: 30,
            job_concurrency: 1,
            job_timeout_secs: 30,
            job_max_file_size: 256 * 1024 * 1024,
            job_subprocess: true,
            preview_size: 512,
            client_render_max_file_size: 50 * 1024 * 1024,
            client_preview_max_bytes: 4 * 1024 * 1024,
            client_preview_max_dimension: 1024,
            upload_max_size: 1024 * 1024 * 1024,
            zip_max_total_size: 2 * 1024 * 1024 * 1024,
            zip_max_entries: 10_000,
            zip_max_ratio: 200,
            session_days: 30,
            update_check: None,
            job_worker_exe: None,
            job_test_delay_ms: 0,
            open_browser: cfg!(windows),
            bind_explicit: false,
        }
    }
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(PathBuf::from)
}

/// `./data`; on Windows next to the program, so a double-click always finds its data.
fn default_data_dir() -> PathBuf {
    if cfg!(windows)
        && let Some(dir) = exe_dir()
    {
        return dir.join("data");
    }
    PathBuf::from("./data")
}

impl Config {
    /// Loads the configuration. The TOML file is taken from `KRAMURI_CONFIG`, or
    /// `<data_dir>/kramuri.toml` if that exists.
    pub fn load() -> Result<Self> {
        let env: Vec<(String, String)> = std::env::vars().collect();
        Self::load_from(&env)
    }

    pub fn load_from(env: &[(String, String)]) -> Result<Self> {
        let get = |key: &str| env.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());

        let data_dir = get("KRAMURI_DATA_DIR").map(PathBuf::from);
        let file = match get("KRAMURI_CONFIG") {
            Some(p) => Some(PathBuf::from(p)),
            // <data dir>/kramuri.toml, else kramuri.toml next to the program (handy on Windows).
            None => {
                let dir = data_dir.clone().unwrap_or_else(default_data_dir);
                [
                    Some(dir.join("kramuri.toml")),
                    exe_dir().map(|d| d.join("kramuri.toml")),
                ]
                .into_iter()
                .flatten()
                .find(|p| p.exists())
            }
        };

        let mut cfg = match file {
            Some(path) => Self::from_toml_file(&path)?,
            None => Config::default(),
        };

        if let Some(v) = data_dir {
            cfg.data_dir = v;
        }
        if let Some(v) = get("KRAMURI_PREVIEW_DIR").filter(|v| !v.is_empty()) {
            cfg.preview_dir = Some(v.into());
        }
        if let Some(v) = get("KRAMURI_UPLOAD_DIR").filter(|v| !v.is_empty()) {
            cfg.upload_dir = Some(v.into());
        }
        macro_rules! env_override {
            ($field:ident, $key:literal) => {
                if let Some(v) = get($key) {
                    cfg.$field = v
                        .parse()
                        .with_context(|| format!("invalid value for {}: {v:?}", $key))?;
                }
            };
        }
        cfg.bind_explicit = cfg.bind != Config::default().bind || get("KRAMURI_BIND").is_some();
        env_override!(bind, "KRAMURI_BIND");
        env_override!(open_browser, "KRAMURI_OPEN_BROWSER");
        if let Some(port) = get("KRAMURI_PORT") {
            let port: u16 = port
                .parse()
                .with_context(|| format!("invalid value for KRAMURI_PORT: {port:?}"))?;
            let host = cfg
                .bind
                .rsplit_once(':')
                .map(|(h, _)| h.to_string())
                .unwrap_or_else(|| "127.0.0.1".into());
            cfg.bind = format!("{host}:{port}");
            cfg.bind_explicit = true;
        }
        env_override!(rescan_interval_secs, "KRAMURI_RESCAN_INTERVAL_SECS");
        env_override!(watch_debounce_ms, "KRAMURI_WATCH_DEBOUNCE_MS");
        env_override!(missing_retention_days, "KRAMURI_MISSING_RETENTION_DAYS");
        env_override!(job_concurrency, "KRAMURI_JOB_CONCURRENCY");
        env_override!(job_timeout_secs, "KRAMURI_JOB_TIMEOUT_SECS");
        env_override!(job_max_file_size, "KRAMURI_JOB_MAX_FILE_SIZE");
        env_override!(job_subprocess, "KRAMURI_JOB_SUBPROCESS");
        env_override!(preview_size, "KRAMURI_PREVIEW_SIZE");
        env_override!(
            client_render_max_file_size,
            "KRAMURI_CLIENT_RENDER_MAX_FILE_SIZE"
        );
        env_override!(client_preview_max_bytes, "KRAMURI_CLIENT_PREVIEW_MAX_BYTES");
        env_override!(
            client_preview_max_dimension,
            "KRAMURI_CLIENT_PREVIEW_MAX_DIMENSION"
        );
        env_override!(upload_max_size, "KRAMURI_UPLOAD_MAX_SIZE");
        env_override!(zip_max_total_size, "KRAMURI_ZIP_MAX_TOTAL_SIZE");
        env_override!(zip_max_entries, "KRAMURI_ZIP_MAX_ENTRIES");
        env_override!(zip_max_ratio, "KRAMURI_ZIP_MAX_RATIO");
        env_override!(session_days, "KRAMURI_SESSION_DAYS");
        if let Some(v) = get("KRAMURI_UPDATE_CHECK").filter(|v| !v.is_empty()) {
            cfg.update_check = Some(
                v.parse()
                    .with_context(|| format!("invalid value for KRAMURI_UPDATE_CHECK: {v:?}"))?,
            );
        }
        if let Some(v) = get("KRAMURI_PASSWORD").filter(|v| !v.is_empty()) {
            cfg.password = Some(v);
        }
        if let Some(v) = get("KRAMURI_FEEDBACK_URL") {
            cfg.feedback_url = (!v.is_empty()).then_some(v);
        }

        cfg.job_concurrency = cfg.job_concurrency.max(1);
        Ok(cfg)
    }

    fn from_toml_file(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading config file {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing config file {}", path.display()))
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("kramuri.db")
    }
    /// Preview folder from the config alone; at runtime use `App::preview_dir` (the folder
    /// may also be chosen in the UI).
    pub fn preview_dir(&self) -> PathBuf {
        self.preview_dir
            .clone()
            .unwrap_or_else(|| self.data_dir.join("previews"))
    }
    /// Upload folder from the config alone; at runtime use `App::managed_dir`.
    pub fn managed_dir(&self) -> PathBuf {
        self.upload_dir
            .clone()
            .unwrap_or_else(|| self.data_dir.join("managed"))
    }
    /// Daily log files (kept 14 days), part of the diagnostics package.
    pub fn log_dir(&self) -> PathBuf {
        self.data_dir.join("logs")
    }
    pub fn themes_dir(&self) -> PathBuf {
        self.data_dir.join("themes")
    }
    pub fn tmp_dir(&self) -> PathBuf {
        self.data_dir.join("tmp")
    }
    pub fn job_timeout(&self) -> Duration {
        Duration::from_secs(self.job_timeout_secs.max(1))
    }
    pub fn missing_retention(&self) -> Duration {
        Duration::from_secs(self.missing_retention_days * 24 * 3600)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_overrides_defaults() {
        let env = vec![
            (
                "KRAMURI_DATA_DIR".to_string(),
                "/nonexistent/kramuri".to_string(),
            ),
            ("KRAMURI_JOB_CONCURRENCY".to_string(), "3".to_string()),
            ("KRAMURI_FEEDBACK_URL".to_string(), "".to_string()),
        ];
        let cfg = Config::load_from(&env).unwrap();
        assert_eq!(cfg.data_dir, PathBuf::from("/nonexistent/kramuri"));
        assert_eq!(cfg.job_concurrency, 3);
        assert_eq!(cfg.feedback_url, None);
        assert_eq!(cfg.update_check, None);
        let env = vec![("KRAMURI_UPDATE_CHECK".to_string(), "false".to_string())];
        assert_eq!(Config::load_from(&env).unwrap().update_check, Some(false));
    }

    #[test]
    fn preview_and_upload_dirs_default_to_the_data_dir() {
        let env = vec![("KRAMURI_DATA_DIR".to_string(), "/d".to_string())];
        let cfg = Config::load_from(&env).unwrap();
        assert_eq!(cfg.preview_dir(), PathBuf::from("/d/previews"));
        assert_eq!(cfg.managed_dir(), PathBuf::from("/d/managed"));
        let env = vec![
            ("KRAMURI_DATA_DIR".to_string(), "/d".to_string()),
            (
                "KRAMURI_PREVIEW_DIR".to_string(),
                "/nas/previews".to_string(),
            ),
            ("KRAMURI_UPLOAD_DIR".to_string(), "/nas/uploads".to_string()),
        ];
        let cfg = Config::load_from(&env).unwrap();
        assert_eq!(cfg.preview_dir(), PathBuf::from("/nas/previews"));
        assert_eq!(cfg.managed_dir(), PathBuf::from("/nas/uploads"));
        assert_eq!(cfg.db_path(), PathBuf::from("/d/kramuri.db"));
    }

    #[test]
    fn toml_file_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k.toml");
        std::fs::write(
            &path,
            "bind = \"127.0.0.1:9000\"\nmissing_retention_days = 7\n",
        )
        .unwrap();
        let env = vec![("KRAMURI_CONFIG".to_string(), path.display().to_string())];
        let cfg = Config::load_from(&env).unwrap();
        assert_eq!(cfg.bind, "127.0.0.1:9000");
        assert_eq!(cfg.missing_retention_days, 7);
    }

    #[test]
    fn port_option_and_explicit_bind() {
        let cfg = Config::load_from(&[]).unwrap();
        assert_eq!(cfg.bind, "127.0.0.1:8080");
        assert!(
            !cfg.bind_explicit,
            "default port may fall back to the next free one"
        );
        let env = vec![("KRAMURI_PORT".to_string(), "9123".to_string())];
        let cfg = Config::load_from(&env).unwrap();
        assert_eq!(cfg.bind, "127.0.0.1:9123");
        assert!(cfg.bind_explicit);
        let env = vec![
            ("KRAMURI_BIND".to_string(), "0.0.0.0:8080".to_string()),
            ("KRAMURI_PORT".to_string(), "9000".to_string()),
        ];
        assert_eq!(Config::load_from(&env).unwrap().bind, "0.0.0.0:9000");
        let env = vec![("KRAMURI_PORT".to_string(), "abc".to_string())];
        assert!(Config::load_from(&env).is_err());
    }

    #[test]
    fn invalid_env_value_is_an_error() {
        let env = vec![("KRAMURI_JOB_CONCURRENCY".to_string(), "many".to_string())];
        assert!(Config::load_from(&env).is_err());
    }
}
