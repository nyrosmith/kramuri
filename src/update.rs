//! Update check and self-update from GitHub Releases.
//!
//! Once a day Kramuri asks the GitHub API for the releases of its repository (one anonymous
//! GET, nothing about the instance is sent). Releases newer than the running version are
//! offered in the UI with their notes. The release body carries the notes per language,
//! separated by `<!-- lang:en -->` / `<!-- lang:de -->` markers (see `docs/releasing.md`).
//!
//! Only the Windows package updates itself: download the ZIP, verify its SHA-256 against
//! the digest GitHub publishes for the asset, back up the database, put the new
//! `kramuri.exe` in place of the running one (Windows allows renaming a running program)
//! and restart. Containers and other installations only get a notice.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::state::{App, AppState, VERSION};

pub const REPO: &str = "nyrosmith/kramuri";
const RELEASES_URL: &str = "https://api.github.com/repos/nyrosmith/kramuri/releases?per_page=20";
const CHECK_INTERVAL_SECS: i64 = 24 * 3600;
const ENABLED_KEY: &str = "update.check";
const CACHE_KEY: &str = "update.last";
/// Upper bound for the downloaded package (the real one is a few MB).
const MAX_PACKAGE_SIZE: u64 = 256 * 1024 * 1024;
/// Files taken from the package; everything else in it is ignored. `data` and
/// `kramuri.toml` are never part of the package and are never touched.
const PACKAGE_EXE: &str = "Kramuri/kramuri.exe";
const PACKAGE_EXTRAS: [&str; 2] = ["Kramuri/README.txt", "Kramuri/kramuri.toml.example"];

/// `major.minor.patch`, optionally with a leading `v`. Pre-release suffixes are rejected,
/// so such tags are never offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u64, u64, u64);

impl Version {
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let s = s.strip_prefix('v').unwrap_or(s);
        let mut parts = s.split('.').map(|p| {
            (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                .then(|| p.parse().ok())
                .flatten()
        });
        let v = Version(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(v)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Release notes per language; `raw` is the whole body (fallback without markers).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Notes {
    pub en: Option<String>,
    pub de: Option<String>,
    pub raw: String,
}

/// Splits a release body at `<!-- lang:xx -->` markers. Text before the first marker
/// only ends up in `raw`; unknown languages are ignored.
pub fn split_notes(body: &str) -> Notes {
    let body = body.replace("\r\n", "\n");
    let mut notes = Notes {
        raw: body.trim().to_string(),
        ..Notes::default()
    };
    let mut current: Option<String> = None;
    let mut sections: Vec<(String, String)> = Vec::new();
    for line in body.lines() {
        if let Some(lang) = marker(line) {
            current = Some(lang);
            sections.push((current.clone().unwrap(), String::new()));
            continue;
        }
        if current.is_some()
            && let Some((_, text)) = sections.last_mut()
        {
            text.push_str(line);
            text.push('\n');
        }
    }
    for (lang, text) in sections {
        let text = text.trim().to_string();
        if text.is_empty() {
            continue;
        }
        match lang.as_str() {
            "en" => notes.en = Some(text),
            "de" => notes.de = Some(text),
            _ => {}
        }
    }
    notes
}

fn marker(line: &str) -> Option<String> {
    let inner = line
        .trim()
        .strip_prefix("<!--")?
        .strip_suffix("-->")?
        .trim()
        .to_ascii_lowercase();
    let lang = inner.strip_prefix("lang:")?.trim();
    (!lang.is_empty()).then(|| lang.to_string())
}

/// The Windows package of a release.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Lower-case hex; `None` when GitHub published no digest (then no self-update).
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub name: Option<String>,
    pub published_at: Option<String>,
    pub html_url: String,
    pub notes: Notes,
    pub windows_asset: Option<Asset>,
    /// Debian package for the architecture of this machine.
    #[serde(default)]
    pub deb_asset: Option<Asset>,
}

#[derive(Clone, Deserialize)]
struct GhRelease {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    html_url: String,
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Clone, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

/// Published releases newer than `current`, newest first.
pub fn newer_releases(json: &str, current: Version) -> Result<Vec<Release>> {
    let list: Vec<GhRelease> = serde_json::from_str(json).context("parsing GitHub releases")?;
    let mut out: Vec<(Version, Release)> = list
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease)
        .filter_map(|r| {
            let v = Version::parse(&r.tag_name)?;
            (v > current).then(|| (v, to_release(v, r, deb_arch())))
        })
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.0));
    Ok(out.into_iter().map(|(_, r)| r).collect())
}

/// Debian architecture name of this build (`None` where no package exists).
fn deb_arch() -> Option<&'static str> {
    match std::env::consts::ARCH {
        "x86_64" => Some("amd64"),
        "aarch64" => Some("arm64"),
        _ => None,
    }
}

fn to_release(v: Version, r: GhRelease, deb_arch: Option<&str>) -> Release {
    let find = |name: &str| r.assets.iter().find(|a| a.name == name).map(to_asset);
    let windows_asset = find(&format!("kramuri-{v}-windows-x64.zip"));
    let deb_asset = deb_arch.and_then(|arch| find(&format!("kramuri_{v}_{arch}.deb")));
    Release {
        version: v.to_string(),
        name: r.name.filter(|n| !n.trim().is_empty()),
        published_at: r.published_at,
        html_url: r.html_url,
        notes: split_notes(r.body.as_deref().unwrap_or_default()),
        windows_asset,
        deb_asset,
    }
}

fn to_asset(a: &GhAsset) -> Asset {
    Asset {
        sha256: a
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_ascii_lowercase),
        name: a.name.clone(),
        url: a.browser_download_url.clone(),
        size: a.size,
    }
}

/// How this installation is updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallMode {
    /// Windows package: updates itself.
    Windows,
    /// Container image (`KRAMURI_CONTAINER` is set in the Dockerfile): pull the new image.
    Docker,
    /// Debian package (`KRAMURI_PACKAGE=deb` in its systemd units): install the new .deb.
    Deb,
    /// Anything else: download from the release page.
    Manual,
}

pub fn install_mode() -> InstallMode {
    if cfg!(windows) {
        InstallMode::Windows
    } else if std::env::var_os("KRAMURI_CONTAINER").is_some() {
        InstallMode::Docker
    } else if std::env::var("KRAMURI_PACKAGE").as_deref() == Ok("deb") {
        InstallMode::Deb
    } else {
        InstallMode::Manual
    }
}

/// Last check result, kept in `instance_setting` so a notice survives a restart.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Cached {
    pub checked_at: Option<i64>,
    pub error: Option<String>,
    pub releases: Vec<Release>,
}

#[derive(Debug, Default)]
struct Runtime {
    cache: Option<Cached>,
    checking: bool,
    installing: bool,
    install_error: Option<String>,
    /// Set once the new program is in place: `main` starts it after the shutdown.
    restart: Option<PathBuf>,
}

/// Update state of the running instance (part of `App`).
#[derive(Default)]
pub struct Updater {
    rt: Mutex<Runtime>,
    /// Ends the server for the restart after a self-update.
    pub shutdown: tokio::sync::Notify,
}

impl Updater {
    /// Program to start after the server has stopped (self-update done).
    pub fn restart_exe(&self) -> Option<PathBuf> {
        self.rt.lock().unwrap().restart.clone()
    }
}

#[derive(Debug, Serialize)]
pub struct Status {
    pub current: &'static str,
    pub enabled: bool,
    /// Set by the configuration (`KRAMURI_UPDATE_CHECK`); cannot be changed in the UI.
    pub locked: bool,
    pub install_mode: InstallMode,
    pub checked_at: Option<i64>,
    pub error: Option<String>,
    /// Newer releases, newest first; empty = up to date.
    pub releases: Vec<Release>,
    pub checking: bool,
    pub installing: bool,
    pub install_error: Option<String>,
    pub repo_url: String,
}

/// (enabled, locked by configuration).
pub async fn enabled(app: &App) -> Result<(bool, bool)> {
    if let Some(v) = app.cfg.update_check {
        return Ok((v, true));
    }
    let v: Option<String> = sqlx::query_scalar("SELECT value FROM instance_setting WHERE key = ?")
        .bind(ENABLED_KEY)
        .fetch_optional(&app.db)
        .await?;
    Ok((v.as_deref() != Some("0"), false))
}

pub async fn set_enabled(app: &App, on: bool) -> Result<()> {
    sqlx::query("INSERT OR REPLACE INTO instance_setting (key, value) VALUES (?, ?)")
        .bind(ENABLED_KEY)
        .bind(if on { "1" } else { "0" })
        .execute(&app.db)
        .await?;
    Ok(())
}

async fn load_cache(app: &App) -> Result<Cached> {
    if let Some(c) = app.update.rt.lock().unwrap().cache.clone() {
        return Ok(c);
    }
    let v: Option<String> = sqlx::query_scalar("SELECT value FROM instance_setting WHERE key = ?")
        .bind(CACHE_KEY)
        .fetch_optional(&app.db)
        .await?;
    let mut c: Cached = v
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default();
    // After an update the stored releases may include the running version.
    let current = Version::parse(VERSION);
    c.releases
        .retain(|r| Version::parse(&r.version).is_some_and(|v| Some(v) > current));
    app.update.rt.lock().unwrap().cache = Some(c.clone());
    Ok(c)
}

async fn store_cache(app: &App, c: &Cached) -> Result<()> {
    sqlx::query("INSERT OR REPLACE INTO instance_setting (key, value) VALUES (?, ?)")
        .bind(CACHE_KEY)
        .bind(serde_json::to_string(c)?)
        .execute(&app.db)
        .await?;
    app.update.rt.lock().unwrap().cache = Some(c.clone());
    Ok(())
}

pub async fn status(app: &App) -> Result<Status> {
    let (enabled, locked) = enabled(app).await?;
    let cache = load_cache(app).await?;
    let rt = app.update.rt.lock().unwrap();
    Ok(Status {
        current: VERSION,
        enabled,
        locked,
        install_mode: install_mode(),
        checked_at: cache.checked_at,
        error: cache.error,
        releases: cache.releases,
        checking: rt.checking,
        installing: rt.installing,
        install_error: rt.install_error.clone(),
        repo_url: format!("https://github.com/{REPO}"),
    })
}

// ring has no post-quantum key exchange (hence deprecated); irrelevant here: only public
// release data is fetched. aws-lc-rs would need cmake/nasm for the Windows cross-build.
#[allow(deprecated)]
fn agent(timeout: Duration) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::WebPki)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(timeout))
        .user_agent(format!("kramuri/{VERSION}"))
        .build()
        .into()
}

fn fetch_releases() -> Result<String> {
    let mut resp = agent(Duration::from_secs(30))
        .get(RELEASES_URL)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .context("requesting GitHub releases")?;
    resp.body_mut()
        .with_config()
        .limit(10 * 1024 * 1024)
        .read_to_string()
        .context("reading GitHub releases")
}

/// Asks GitHub now (also when the automatic check is off: "Check now").
pub async fn check(app: &App) -> Result<()> {
    {
        let mut rt = app.update.rt.lock().unwrap();
        if rt.checking {
            return Ok(());
        }
        rt.checking = true;
    }
    let current = Version::parse(VERSION).context("own version is not x.y.z")?;
    let result = tokio::task::spawn_blocking(fetch_releases)
        .await
        .map_err(anyhow::Error::from)
        .and_then(|r| r)
        .and_then(|json| newer_releases(&json, current));
    let mut cache = load_cache(app).await.unwrap_or_default();
    cache.checked_at = Some(crate::db::now());
    match result {
        Ok(releases) => {
            if let Some(r) = releases.first() {
                tracing::info!("update available: {VERSION} -> {}", r.version);
            }
            cache.releases = releases;
            cache.error = None;
        }
        Err(e) => {
            // Keep the releases found earlier; just note the failure.
            tracing::warn!("update check failed: {e:#}");
            cache.error = Some(format!("{e:#}"));
        }
    }
    let stored = store_cache(app, &cache).await;
    app.update.rt.lock().unwrap().checking = false;
    stored
}

/// Background loop: leftovers of a previous update are removed, then a check once a day
/// while enabled.
pub async fn scheduler(app: AppState) {
    cleanup(&app);
    tokio::time::sleep(Duration::from_secs(60)).await;
    // The old program may still have been running at startup.
    cleanup(&app);
    loop {
        if let Err(e) = tick(&app).await {
            tracing::warn!("update check: {e:#}");
        }
        tokio::time::sleep(Duration::from_secs(3600)).await;
    }
}

async fn tick(app: &App) -> Result<()> {
    if !enabled(app).await?.0 {
        return Ok(());
    }
    let last = load_cache(app).await?.checked_at.unwrap_or(0);
    if crate::db::now() - last >= CHECK_INTERVAL_SECS {
        check(app).await?;
    }
    Ok(())
}

fn staging_dir(app: &App) -> PathBuf {
    app.cfg.tmp_dir().join("update")
}

fn old_exe(exe: &Path) -> PathBuf {
    exe.with_extension("exe.old")
}

fn new_exe(exe: &Path) -> PathBuf {
    exe.with_extension("exe.new")
}

fn cleanup(app: &App) {
    let _ = std::fs::remove_dir_all(staging_dir(app));
    if install_mode() == InstallMode::Windows
        && let Ok(exe) = std::env::current_exe()
    {
        for p in [old_exe(&exe), new_exe(&exe)] {
            if p.exists() && std::fs::remove_file(&p).is_ok() {
                tracing::info!("removed {}", p.display());
            }
        }
    }
}

/// Starts the self-update of the Windows package in the background. The caller polls
/// `status` (`installing`, `install_error`); on success the server restarts.
pub async fn start_install(app: AppState) -> Result<(), String> {
    if install_mode() != InstallMode::Windows {
        return Err("this installation cannot update itself".into());
    }
    let cache = load_cache(&app).await.map_err(|e| format!("{e:#}"))?;
    let Some(release) = cache.releases.first().cloned() else {
        return Err("no newer release known".into());
    };
    let Some(asset) = release.windows_asset.clone() else {
        return Err("the release has no Windows package".into());
    };
    if asset.sha256.is_none() {
        return Err("the release publishes no checksum for its package".into());
    }
    {
        let mut rt = app.update.rt.lock().unwrap();
        if rt.installing || rt.restart.is_some() {
            return Err("an update is already running".into());
        }
        rt.installing = true;
        rt.install_error = None;
    }
    tokio::spawn(async move {
        tracing::info!("updating {VERSION} -> {}", release.version);
        match install(&app, &asset).await {
            Ok(exe) => {
                tracing::info!("update to {} installed, restarting", release.version);
                app.update.rt.lock().unwrap().restart = Some(exe);
                app.update.shutdown.notify_one();
            }
            Err(e) => {
                tracing::error!("update failed: {e:#}");
                let mut rt = app.update.rt.lock().unwrap();
                rt.installing = false;
                rt.install_error = Some(format!("{e:#}"));
            }
        }
    });
    Ok(())
}

async fn install(app: &App, asset: &Asset) -> Result<PathBuf> {
    let exe = std::env::current_exe().context("locating the running program")?;
    let exe = crate::library::strip_unc_verbatim(exe);
    crate::backup::run(app, crate::backup::Kind::Manual)
        .await
        .context("backing up the database before the update")?;
    let staging = staging_dir(app);
    let asset = asset.clone();
    let exe2 = exe.clone();
    tokio::task::spawn_blocking(move || -> Result<()> {
        let _ = std::fs::remove_dir_all(&staging);
        std::fs::create_dir_all(&staging)?;
        let zip = staging.join(&asset.name);
        download(&asset, &zip)?;
        unpack(&zip, &exe2)?;
        swap(&exe2)?;
        let _ = std::fs::remove_dir_all(&staging);
        Ok(())
    })
    .await??;
    Ok(exe)
}

fn download(asset: &Asset, target: &Path) -> Result<()> {
    let expected = asset.sha256.as_deref().context("no checksum")?;
    if asset.size > MAX_PACKAGE_SIZE {
        bail!("package too large ({} bytes)", asset.size);
    }
    let mut resp = agent(Duration::from_secs(600))
        .get(&asset.url)
        .call()
        .with_context(|| format!("downloading {}", asset.url))?;
    let mut reader = resp
        .body_mut()
        .with_config()
        .limit(MAX_PACKAGE_SIZE)
        .reader();
    let mut file = std::fs::File::create(target)?;
    let hash = copy_hashed(&mut reader, &mut file)?;
    file.sync_all()?;
    verify(&hash, expected)
}

fn copy_hashed(r: &mut impl Read, w: &mut impl Write) -> Result<String> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        w.write_all(&buf[..n])?;
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn verify(actual: &str, expected: &str) -> Result<()> {
    if !actual.eq_ignore_ascii_case(expected) {
        bail!("checksum mismatch: expected {expected}, got {actual}");
    }
    Ok(())
}

/// Writes the new program as `kramuri.exe.new` next to the running one (same folder, so
/// the swap is a rename) and refreshes the shipped text files.
fn unpack(zip_path: &Path, exe: &Path) -> Result<()> {
    let dir = exe.parent().context("program has no folder")?;
    let mut archive = zip::ZipArchive::new(std::fs::File::open(zip_path)?)
        .context("opening the update package")?;
    {
        let mut entry = archive
            .by_name(PACKAGE_EXE)
            .context("the package contains no Kramuri/kramuri.exe")?;
        let target = new_exe(exe);
        let mut out = std::fs::File::create(&target)?;
        std::io::copy(&mut (&mut entry).take(MAX_PACKAGE_SIZE), &mut out)?;
        out.sync_all()?;
    }
    for name in PACKAGE_EXTRAS {
        let Ok(mut entry) = archive.by_name(name) else {
            continue;
        };
        let file = name.rsplit('/').next().unwrap_or(name);
        let mut text = Vec::new();
        (&mut entry).take(1024 * 1024).read_to_end(&mut text)?;
        // Not critical: a locked README must not stop the update.
        if let Err(e) = std::fs::write(dir.join(file), text) {
            tracing::warn!("could not refresh {file}: {e}");
        }
    }
    Ok(())
}

/// `kramuri.exe` → `kramuri.exe.old`, `kramuri.exe.new` → `kramuri.exe`. The old program
/// stays until the next start as a manual fallback.
fn swap(exe: &Path) -> Result<()> {
    let old = old_exe(exe);
    let new = new_exe(exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).context("moving the running program aside")?;
    if let Err(e) = std::fs::rename(&new, exe) {
        let _ = std::fs::rename(&old, exe);
        return Err(e).context("putting the new program in place");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(Version::parse("v1.2.3"), Some(Version(1, 2, 3)));
        assert_eq!(Version::parse("1.10.0"), Some(Version(1, 10, 0)));
        assert!(Version::parse("1.10.0") > Version::parse("1.9.9"));
        assert!(Version::parse("2.0.0") > Version::parse("1.99.99"));
        assert_eq!(Version::parse("1.2"), None);
        assert_eq!(Version::parse("1.2.3.4"), None);
        assert_eq!(Version::parse("1.2.3-rc1"), None);
        assert_eq!(Version::parse("v.1.2"), None);
        assert_eq!(Version(1, 0, 0).to_string(), "1.0.0");
        assert!(Version::parse(VERSION).is_some());
    }

    #[test]
    fn notes_by_language() {
        let body = "Intro\r\n<!-- lang:en -->\r\n### Added\r\n- Updates\r\n\r\n<!--  LANG:de  -->\n### Neu\n- Aktualisierungen\n<!-- lang:fr -->\nNouveau\n";
        let n = split_notes(body);
        assert_eq!(n.en.as_deref(), Some("### Added\n- Updates"));
        assert_eq!(n.de.as_deref(), Some("### Neu\n- Aktualisierungen"));
        assert!(n.raw.starts_with("Intro"));

        let n = split_notes("Initial Version");
        assert_eq!(n.en, None);
        assert_eq!(n.de, None);
        assert_eq!(n.raw, "Initial Version");

        let n = split_notes("<!-- lang:de -->\n\n<!-- lang:en -->\nOnly English");
        assert_eq!(n.de, None);
        assert_eq!(n.en.as_deref(), Some("Only English"));
    }

    const RELEASES: &str = r#"[
      {"tag_name":"v1.2.0","name":"","body":"<!-- lang:en -->\nNew","draft":false,"prerelease":false,
       "html_url":"https://github.com/nyrosmith/kramuri/releases/tag/v1.2.0","published_at":"2027-01-02T10:00:00Z",
       "assets":[
         {"name":"kramuri-1.2.0-windows-x64.zip","browser_download_url":"https://example.invalid/a.zip","size":123,
          "digest":"sha256:ABCDEF0123456789abcdef0123456789abcdef0123456789abcdef0123456789"},
         {"name":"kramuri_1.2.0_amd64.deb","browser_download_url":"https://example.invalid/amd64.deb","size":7,"digest":null},
         {"name":"kramuri_1.2.0_arm64.deb","browser_download_url":"https://example.invalid/arm64.deb","size":8,"digest":null},
         {"name":"other.zip","browser_download_url":"https://example.invalid/o.zip","size":1,"digest":null}]},
      {"tag_name":"v1.3.0-beta","body":"","draft":false,"prerelease":true,"html_url":"x","published_at":null,"assets":[]},
      {"tag_name":"v1.4.0","body":"","draft":true,"prerelease":false,"html_url":"x","published_at":null,"assets":[]},
      {"tag_name":"v1.1.0","name":"Second","body":null,"html_url":"y","published_at":null,
       "assets":[{"name":"kramuri-1.1.0-windows-x64.zip","browser_download_url":"u","size":5}]},
      {"tag_name":"v1.0.0","body":"Initial Version","html_url":"z","published_at":null,"assets":[]},
      {"tag_name":"nightly","body":"","html_url":"n","published_at":null,"assets":[]}
    ]"#;

    #[test]
    fn newer_releases_are_filtered_and_sorted() {
        let r = newer_releases(RELEASES, Version(1, 0, 0)).unwrap();
        let versions: Vec<&str> = r.iter().map(|r| r.version.as_str()).collect();
        assert_eq!(versions, ["1.2.0", "1.1.0"]);
        assert_eq!(r[0].name, None);
        assert_eq!(r[1].name.as_deref(), Some("Second"));
        let a = r[0].windows_asset.as_ref().unwrap();
        assert_eq!(a.url, "https://example.invalid/a.zip");
        assert_eq!(
            a.sha256.as_deref(),
            Some("abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789")
        );
        // No digest published: no checksum, so no self-update for that release.
        assert_eq!(r[1].windows_asset.as_ref().unwrap().sha256, None);
        assert!(r[1].deb_asset.is_none());
        assert!(
            newer_releases(RELEASES, Version(1, 2, 0))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn deb_package_follows_the_architecture() {
        let list: Vec<GhRelease> = serde_json::from_str(RELEASES).unwrap();
        let r = list.into_iter().next().unwrap();
        let v = Version(1, 2, 0);
        let assets = |arch| to_release(v, r.clone(), arch).deb_asset.map(|a| a.url);
        assert_eq!(
            assets(Some("amd64")).as_deref(),
            Some("https://example.invalid/amd64.deb")
        );
        assert_eq!(
            assets(Some("arm64")).as_deref(),
            Some("https://example.invalid/arm64.deb")
        );
        assert_eq!(assets(Some("armhf")), None);
        assert_eq!(assets(None), None);
    }

    #[test]
    fn hashing_and_verification() {
        let mut out = Vec::new();
        let h = copy_hashed(&mut &b"abc"[..], &mut out).unwrap();
        assert_eq!(
            h,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(out, b"abc");
        assert!(verify(&h, &h.to_ascii_uppercase()).is_ok());
        assert!(verify(&h, &"0".repeat(64)).is_err());
    }

    fn package(path: &Path, with_exe: bool) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        if with_exe {
            z.start_file("Kramuri/kramuri.exe", opts).unwrap();
            z.write_all(b"new program").unwrap();
        }
        z.start_file("Kramuri/README.txt", opts).unwrap();
        z.write_all(b"new readme").unwrap();
        z.start_file("Kramuri/data/kramuri.db", opts).unwrap();
        z.write_all(b"must not be written").unwrap();
        z.start_file("../evil.txt", opts).unwrap();
        z.write_all(b"must not be written").unwrap();
        z.finish().unwrap();
    }

    #[test]
    fn unpack_and_swap() {
        let dir = tempfile::tempdir().unwrap();
        let app_dir = dir.path().join("Kramuri");
        std::fs::create_dir_all(app_dir.join("data")).unwrap();
        let exe = app_dir.join("kramuri.exe");
        std::fs::write(&exe, b"old program").unwrap();
        std::fs::write(app_dir.join("data/kramuri.db"), b"user data").unwrap();
        std::fs::write(app_dir.join("kramuri.toml"), b"own config").unwrap();
        let zip = dir.path().join("p.zip");
        package(&zip, true);

        unpack(&zip, &exe).unwrap();
        swap(&exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new program");
        assert_eq!(std::fs::read(old_exe(&exe)).unwrap(), b"old program");
        assert!(!new_exe(&exe).exists());
        assert_eq!(
            std::fs::read(app_dir.join("README.txt")).unwrap(),
            b"new readme"
        );
        assert_eq!(
            std::fs::read(app_dir.join("data/kramuri.db")).unwrap(),
            b"user data"
        );
        assert_eq!(
            std::fs::read(app_dir.join("kramuri.toml")).unwrap(),
            b"own config"
        );
        assert!(!dir.path().join("evil.txt").exists());

        let broken = dir.path().join("broken.zip");
        package(&broken, false);
        assert!(unpack(&broken, &exe).is_err());
    }
}
