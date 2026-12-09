//! External programs for "Open with". The user adds the programs (an executable, AppImage
//! or `.app` bundle); Kramuri only suggests what it finds and fills in name and file types
//! for programs it knows. A browser on another computer can still hand a file to a slicer
//! through the slicer's own `…://open?file=<url>` link.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

/// A program Kramuri knows: name and file types are filled in when the user picks it.
#[derive(Serialize)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    /// Lower-case alphanumeric part of the name that identifies the program in file
    /// names and desktop entries ("OrcaSlicer_Linux…AppImage", "orca-slicer.exe").
    pub key: &'static str,
    pub extensions: &'static [&'static str],
    #[serde(skip)]
    pub link: Option<LinkKind>,
}

/// A program's own link format: the program downloads the file from Kramuri itself.
pub struct LinkKind {
    /// `{url}` is replaced by the percent-encoded download URL.
    pub template: &'static str,
    pub template_mac: Option<&'static str>,
    pub extensions: &'static [&'static str],
}

const MODELS: &[&str] = &["stl", "3mf", "obj", "step", "stp", "amf"];

pub const PRESETS: &[Preset] = &[
    Preset {
        id: "lightburn",
        name: "LightBurn",
        key: "lightburn",
        extensions: &[
            "lbrn", "lbrn2", "svg", "dxf", "ai", "pdf", "plt", "hpgl", "png", "jpg", "jpeg", "bmp",
            "gif", "tif", "tiff",
        ],
        link: None,
    },
    Preset {
        id: "freecad",
        name: "FreeCAD",
        key: "freecad",
        extensions: &[
            "fcstd", "step", "stp", "iges", "igs", "brep", "stl", "obj", "dxf", "svg", "ifc",
        ],
        link: None,
    },
    Preset {
        id: "inkscape",
        name: "Inkscape",
        key: "inkscape",
        extensions: &[
            "svg", "svgz", "pdf", "ai", "eps", "dxf", "png", "jpg", "jpeg",
        ],
        link: None,
    },
    Preset {
        id: "orcaslicer",
        name: "OrcaSlicer",
        key: "orcaslicer",
        extensions: MODELS,
        // Downloads from any address, every format it can load (OrcaSlicer Downloader.cpp).
        link: Some(LinkKind {
            template: "orcaslicer://open?file={url}",
            template_mac: None,
            extensions: MODELS,
        }),
    },
    Preset {
        id: "bambustudio",
        name: "Bambu Studio",
        key: "bambustudio",
        extensions: MODELS,
        // Only 3MF by link; the file name comes from the URL (BambuStudio Plater.cpp).
        link: Some(LinkKind {
            template: "bambustudio://open?file={url}",
            template_mac: Some("bambustudioopen://{url}"),
            extensions: &["3mf"],
        }),
    },
    Preset {
        id: "prusaslicer",
        name: "PrusaSlicer",
        key: "prusaslicer",
        extensions: MODELS,
        // Its link only downloads from printables.com and thingiverse.com.
        link: None,
    },
];

pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// The preset whose key is in a file or program name.
pub fn recognise(name: &str) -> Option<&'static Preset> {
    let n = norm(name);
    PRESETS.iter().find(|p| n.contains(p.key))
}

/// A program the user added.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Program {
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// Executable, AppImage or `.app` bundle.
    pub path: String,
    /// Arguments before the file (from a desktop entry, e.g. `flatpak run …`).
    #[serde(default)]
    pub args: Vec<String>,
    pub extensions: Vec<String>,
    #[serde(default)]
    pub preset: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Settings {
    #[serde(default)]
    pub programs: Vec<Program>,
    /// Program links offered in every browser (preset id → on); missing = on.
    #[serde(default)]
    pub links: BTreeMap<String, bool>,
}

impl Settings {
    pub fn link_enabled(&self, id: &str) -> bool {
        self.links.get(id).copied().unwrap_or(true)
    }
    pub fn program(&self, id: &str) -> Option<&Program> {
        self.programs.iter().find(|p| p.id == id)
    }
}

const SETTING_KEY: &str = "external_programs";

pub async fn settings(db: &crate::db::Db) -> Result<Settings> {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT value FROM instance_setting WHERE key = ?")
            .bind(SETTING_KEY)
            .fetch_optional(db)
            .await?;
    Ok(raw
        .and_then(|r| serde_json::from_str(&r).ok())
        .unwrap_or_default())
}

/// Checks and stores the settings; new programs get an id.
pub async fn save(db: &crate::db::Db, mut s: Settings) -> Result<Settings> {
    for p in &mut s.programs {
        p.name = p.name.trim().to_string();
        if p.name.is_empty() {
            bail!("a program needs a name");
        }
        check_program(Path::new(&p.path))?;
        p.extensions = clean_extensions(&p.extensions);
        if p.extensions.is_empty() {
            bail!("{}: no file types", p.name);
        }
        if p.preset.as_deref().is_some_and(|id| preset(id).is_none()) {
            p.preset = None;
        }
        if p.id.is_empty() {
            p.id = crate::auth::random_token()[..12].to_string();
        }
    }
    s.links
        .retain(|id, _| preset(id).is_some_and(|p| p.link.is_some()));
    sqlx::query("INSERT OR REPLACE INTO instance_setting (key, value) VALUES (?, ?)")
        .bind(SETTING_KEY)
        .bind(serde_json::to_string(&s)?)
        .execute(db)
        .await?;
    Ok(s)
}

/// ".STL", " svg " → "stl", "svg"; only letters and digits, no duplicates.
fn clean_extensions(exts: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in exts {
        let e = e.trim().trim_start_matches('.').to_lowercase();
        if !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric()) && !out.contains(&e) {
            out.push(e);
        }
    }
    out
}

/// A path the user enters must be a program (or an app bundle on macOS).
fn check_program(p: &Path) -> Result<()> {
    if !p.is_absolute() {
        bail!("the path must be absolute: {}", p.display());
    }
    if is_app_bundle(p) {
        return Ok(());
    }
    if !p.is_file() {
        bail!("no such file: {}", p.display());
    }
    if !is_executable(p) {
        bail!(
            "the file is not executable: {} (for an AppImage: chmod +x)",
            p.display()
        );
    }
    Ok(())
}

fn is_app_bundle(p: &Path) -> bool {
    cfg!(target_os = "macos") && p.extension().is_some_and(|e| e == "app") && p.is_dir()
}

#[cfg(unix)]
pub fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata()
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
pub fn is_executable(p: &Path) -> bool {
    p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

/// What the program picker offers: executables, and `.app` bundles on macOS.
pub fn is_program(p: &Path) -> bool {
    is_app_bundle(p) || is_executable(p)
}

/// Starts `program` with `file`; the child is reaped in the background.
pub fn launch(program: &Program, file: &Path) -> Result<()> {
    use std::process::{Command, Stdio};
    let path = Path::new(&program.path);
    check_program(path)?;
    let mut cmd = if is_app_bundle(path) {
        let mut c = Command::new("open");
        c.arg("-a").arg(path);
        c
    } else {
        Command::new(path)
    };
    cmd.args(&program.args)
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = file.parent() {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Lower-case extension of a file name.
pub fn extension(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// "OrcaSlicer_Linux_AppImage" → "orcaslicerlinuxappimage".
fn norm(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

// --- Suggestions --------------------------------------------------------------------

/// A known program found on this machine.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Suggestion {
    pub preset: &'static str,
    pub name: &'static str,
    pub path: String,
    pub args: Vec<String>,
    pub extensions: &'static [&'static str],
}

/// Known programs found where each system usually keeps them; at most one per program
/// (the newest), none for programs or paths the user already added.
pub fn suggestions(current: &Settings) -> Vec<Suggestion> {
    let env = Env::current();
    let added: HashSet<&str> = current.programs.iter().map(|p| p.path.as_str()).collect();
    let presets: HashSet<&str> = current
        .programs
        .iter()
        .filter_map(|p| p.preset.as_deref())
        .collect();
    find_all(&env)
        .into_iter()
        .filter(|s| !added.contains(s.path.as_str()) && !presets.contains(s.preset))
        .collect()
}

/// Where to look (separate for tests).
struct Env {
    home: Option<PathBuf>,
    path: Vec<PathBuf>,
    /// XDG data dirs (`…/applications/*.desktop`).
    xdg_data: Vec<PathBuf>,
    /// Program Files and `%LOCALAPPDATA%\Programs`.
    windows: Vec<PathBuf>,
    mac_apps: Vec<PathBuf>,
    /// System-wide AppImage folders (`/opt`).
    opt: Vec<PathBuf>,
}

impl Env {
    fn current() -> Env {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
        let home = var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
        let mut env = Env {
            home: home.clone(),
            path: Vec::new(),
            xdg_data: Vec::new(),
            windows: Vec::new(),
            mac_apps: Vec::new(),
            opt: Vec::new(),
        };
        if cfg!(windows) {
            for k in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
                env.windows.extend(var(k).map(PathBuf::from));
            }
            env.windows
                .extend(var("LOCALAPPDATA").map(|l| PathBuf::from(l).join("Programs")));
            env.windows.sort();
            env.windows.dedup();
        } else if cfg!(target_os = "macos") {
            env.mac_apps.push("/Applications".into());
            env.mac_apps.extend(home.map(|h| h.join("Applications")));
        } else {
            env.path = var("PATH")
                .map(|p| std::env::split_paths(&p).collect())
                .unwrap_or_default();
            let data_home = var("XDG_DATA_HOME")
                .map(PathBuf::from)
                .or_else(|| home.as_ref().map(|h| h.join(".local/share")));
            if let Some(d) = data_home {
                env.xdg_data.push(d.join("flatpak/exports/share"));
                env.xdg_data.insert(0, d);
            }
            env.xdg_data.extend(
                var("XDG_DATA_DIRS")
                    .map(|v| std::env::split_paths(&v).collect::<Vec<_>>())
                    .unwrap_or_else(|| vec!["/usr/local/share".into(), "/usr/share".into()]),
            );
            env.xdg_data.push("/var/lib/flatpak/exports/share".into());
            env.xdg_data.push("/var/lib/snapd/desktop".into());
            env.opt.push("/opt".into());
        }
        env
    }
}

/// Candidates: (preset, path, args, modified); the best per preset wins.
fn find_all(env: &Env) -> Vec<Suggestion> {
    let mut found: Vec<(&'static Preset, PathBuf, Vec<String>, SystemTime)> = Vec::new();
    let mtime = |p: &Path| {
        p.metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH)
    };
    // Linux: menu entries (packages, flatpak, snap, integrated AppImages) …
    for (name, program, args) in desktop_entries(env) {
        if let Some(p) = recognise(&name) {
            let t = mtime(&program);
            found.push((p, program, args, t));
        }
    }
    // … AppImages lying in the usual folders …
    for p in appimages(env) {
        if let Some(pre) = p.file_name().and_then(|n| recognise(&n.to_string_lossy()))
            && is_executable(&p)
        {
            let t = mtime(&p);
            found.push((pre, p, Vec::new(), t));
        }
    }
    // … and programs in PATH.
    for dir in &env.path {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if let Some(pre) = recognise(&e.file_name().to_string_lossy())
                && is_executable(&p)
            {
                let t = mtime(&p);
                found.push((pre, p, Vec::new(), t));
            }
        }
    }
    // Windows: `*.exe` up to three levels below the program folders.
    for dir in &env.windows {
        for p in files_below(dir, 3, &|p| {
            p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        }) {
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase());
            if let Some(pre) = stem.as_deref().and_then(recognise)
                && !stem.is_some_and(|s| s.contains("unins"))
            {
                let t = mtime(&p);
                found.push((pre, p, Vec::new(), t));
            }
        }
    }
    // macOS: app bundles.
    for dir in &env.mac_apps {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "app")
                && let Some(pre) = recognise(&e.file_name().to_string_lossy())
            {
                let t = mtime(&p);
                found.push((pre, p, Vec::new(), t));
            }
        }
    }
    // Per program the newest; menu entries keep their (older) order position only on ties.
    let mut best: HashMap<&str, (PathBuf, Vec<String>, SystemTime)> = HashMap::new();
    for (pre, path, args, t) in found {
        match best.get(pre.id) {
            Some((_, _, old)) if *old >= t => {}
            _ => {
                best.insert(pre.id, (path, args, t));
            }
        }
    }
    PRESETS
        .iter()
        .filter_map(|pre| {
            let (path, args, _) = best.remove(pre.id)?;
            Some(Suggestion {
                preset: pre.id,
                name: pre.name,
                path: path.to_string_lossy().into_owned(),
                args,
                extensions: pre.extensions,
            })
        })
        .collect()
}

/// Files below `dir` up to `depth` levels that satisfy `keep` (bounded: a few thousand).
fn files_below(dir: &Path, depth: usize, keep: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0)];
    let mut visited = 0;
    while let Some((d, level)) = stack.pop() {
        visited += 1;
        if visited > 5000 {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if level + 1 < depth {
                    stack.push((p, level + 1));
                }
            } else if keep(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// Folders where AppImages usually lie (they have no install location).
fn appimage_dirs(env: &Env) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(h) = &env.home {
        for d in [
            "Applications",
            "AppImages",
            "appImages",
            "appimages",
            "Apps",
            "apps",
            "bin",
            ".local/bin",
            "Downloads",
            "Desktop",
            "Schreibtisch",
        ] {
            dirs.push(h.join(d));
        }
    }
    dirs.extend(env.opt.iter().cloned());
    dirs
}

/// `*.AppImage` in the usual folders and one level below (`/opt/orca/…`). Linux only.
fn appimages(env: &Env) -> Vec<PathBuf> {
    if !env.windows.is_empty() || !env.mac_apps.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for dir in appimage_dirs(env) {
        // A case-insensitive file system lists "Apps" and "apps" twice.
        let Ok(canon) = dir.canonicalize() else {
            continue;
        };
        if !seen.insert(canon) {
            continue;
        }
        out.extend(files_below(&dir, 2, &|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("appimage"))
        }));
    }
    out
}

/// Desktop entries (`applications/*.desktop`): name + executable name, program, args.
/// Earlier data dirs win (user entries before system ones).
fn desktop_entries(env: &Env) -> Vec<(String, PathBuf, Vec<String>)> {
    let mut out = Vec::new();
    let mut ids = HashSet::new();
    for dir in &env.xdg_data {
        let Ok(entries) = std::fs::read_dir(dir.join("applications")) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
            .collect();
        files.sort();
        for p in files {
            if !ids.insert(p.file_name().map(|n| n.to_os_string())) {
                continue;
            }
            if let Some(e) = std::fs::read_to_string(&p)
                .ok()
                .as_deref()
                .and_then(parse_desktop)
            {
                out.push(e);
            }
        }
    }
    out
}

/// Name, program and arguments of a visible application entry; the name includes the
/// executable's file name, so "Orca Slicer" and "orca-slicer" both match.
fn parse_desktop(text: &str) -> Option<(String, PathBuf, Vec<String>)> {
    let mut in_entry = false;
    let mut fields: HashMap<&str, &str> = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if in_entry && let Some((k, v)) = line.split_once('=') {
            fields.entry(k.trim()).or_insert(v.trim());
        }
    }
    if fields.get("Type").is_some_and(|t| *t != "Application")
        || fields.get("NoDisplay") == Some(&"true")
        || fields.get("Hidden") == Some(&"true")
    {
        return None;
    }
    let mut args = split_exec(fields.get("Exec")?)
        .into_iter()
        // Field codes (%f, %U, …) and flatpak's file-forwarding markers (@@u … @@).
        .filter(|a| !(a.len() == 2 && a.starts_with('%')) && !a.starts_with("@@"))
        .map(|a| a.replace("%%", "%"));
    let program = PathBuf::from(args.next()?);
    // A bare command ("inkscape") is resolved by the desktop through PATH.
    let program = if program.is_absolute() {
        program
    } else {
        std::env::var_os("PATH")
            .and_then(|p| {
                std::env::split_paths(&p)
                    .map(|d| d.join(&program))
                    .find(|c| is_executable(c))
            })
            .unwrap_or(program)
    };
    let exe = program
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = format!("{} {exe}", fields.get("Name").unwrap_or(&""));
    Some((name, program, args.collect()))
}

/// Splits an `Exec` value: whitespace-separated, double quotes group, backslash escapes
/// inside quotes (Desktop Entry Specification).
fn split_exec(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut started = false;
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' if quoted => cur.extend(chars.next()),
            c if c.is_whitespace() && !quoted => {
                if started {
                    out.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            c => {
                cur.push(c);
                started = true;
            }
        }
    }
    if started {
        out.push(cur);
    }
    out
}

// --- Tickets ------------------------------------------------------------------------

/// Short-lived download tickets for program links: the program fetches the file without
/// the browser's session cookie.
#[derive(Default)]
pub struct Tickets(Mutex<HashMap<String, (i64, Instant)>>);

const TICKET_TTL: Duration = Duration::from_secs(15 * 60);

impl Tickets {
    pub fn issue(&self, file_id: i64) -> String {
        let token = crate::auth::random_token();
        let mut map = self.0.lock().unwrap();
        let now = Instant::now();
        map.retain(|_, (_, t)| now.duration_since(*t) < TICKET_TTL);
        map.insert(token.clone(), (file_id, now));
        token
    }

    /// The file of a valid ticket; usable several times until it expires (a program may
    /// retry).
    pub fn file(&self, token: &str) -> Option<i64> {
        let map = self.0.lock().unwrap();
        map.get(token)
            .filter(|(_, t)| t.elapsed() < TICKET_TTL)
            .map(|(id, _)| *id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(home: &Path) -> Env {
        Env {
            home: Some(home.into()),
            path: vec![],
            xdg_data: vec![],
            windows: vec![],
            mac_apps: vec![],
            opt: vec![],
        }
    }

    #[test]
    fn exec_lines() {
        assert_eq!(
            split_exec(r#""/opt/Orca Slicer/orca" --x %U"#),
            vec!["/opt/Orca Slicer/orca", "--x", "%U"]
        );
        let (name, program, args) = parse_desktop(
            "[Desktop Entry]\nType=Application\nName=Bambu Studio\nExec=/usr/bin/flatpak run --branch=stable com.bambulab.BambuStudio @@u %U @@\n[Desktop Action new]\nExec=other",
        )
        .unwrap();
        assert_eq!(recognise(&name).unwrap().id, "bambustudio");
        assert_eq!(program, PathBuf::from("/usr/bin/flatpak"));
        assert_eq!(
            args,
            vec!["run", "--branch=stable", "com.bambulab.BambuStudio"]
        );
        assert!(parse_desktop("[Desktop Entry]\nName=X\nExec=x\nNoDisplay=true").is_none());
    }

    #[test]
    fn extensions_are_cleaned() {
        let e = clean_extensions(&[".STL".into(), " svg ".into(), "stl".into(), "a/b".into()]);
        assert_eq!(e, vec!["stl", "svg"]);
    }

    #[cfg(unix)]
    #[test]
    fn suggests_executable_appimages() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        for (dir, f, mode) in [
            (
                "appImages",
                "OrcaSlicer_Linux_AppImage_Ubuntu2404_V2.3.1.AppImage",
                0o755,
            ),
            ("appImages", "FreeCAD_26.3-Linux-x86_64.AppImage", 0o755),
            // A fresh download that was never made executable is no suggestion.
            ("Downloads", "FreeCAD_26.4-Linux-x86_64.AppImage", 0o644),
        ] {
            let p = home.join(dir).join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"").unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
        }
        let found = find_all(&env(home));
        let ids: Vec<&str> = found.iter().map(|s| s.preset).collect();
        assert_eq!(ids, vec!["freecad", "orcaslicer"]);
        assert!(
            found[0]
                .path
                .ends_with("appImages/FreeCAD_26.3-Linux-x86_64.AppImage")
        );
    }

    /// The Windows scan is plain directory walking, so it can be tested anywhere.
    #[test]
    fn suggests_windows_programs() {
        let tmp = tempfile::tempdir().unwrap();
        let pf = tmp.path();
        for f in [
            "FreeCAD 1.0/bin/freecad.exe",
            "Prusa3D/PrusaSlicer/prusa-slicer.exe",
            "Bambu Studio/bambu-studio.exe",
            "Bambu Studio/uninstall-bambustudio.exe",
            "Other/tool.exe",
        ] {
            let p = pf.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"").unwrap();
        }
        let mut e = env(pf);
        e.home = None;
        e.windows = vec![pf.into()];
        let found = find_all(&e);
        let got: Vec<(&str, &str)> = found
            .iter()
            .map(|s| (s.preset, s.path.rsplit(['/', '\\']).next().unwrap()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("freecad", "freecad.exe"),
                ("bambustudio", "bambu-studio.exe"),
                ("prusaslicer", "prusa-slicer.exe"),
            ]
        );
    }

    #[test]
    fn suggests_mac_bundles() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("OrcaSlicer.app/Contents")).unwrap();
        std::fs::create_dir_all(tmp.path().join("Notes.app")).unwrap();
        let mut e = env(tmp.path());
        e.home = None;
        e.mac_apps = vec![tmp.path().into()];
        let ids: Vec<&str> = find_all(&e).iter().map(|s| s.preset).collect();
        assert_eq!(ids, vec!["orcaslicer"]);
    }

    #[test]
    fn tickets_resolve() {
        let t = Tickets::default();
        let a = t.issue(7);
        assert_eq!(t.file(&a), Some(7));
        assert_eq!(t.file("nope"), None);
    }
}
