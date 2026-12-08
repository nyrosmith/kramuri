//! The managed library: uploads, ZIP imports and deletions. Layout:
//! `<data>/managed/<design-id>/<original file name>` (ZIP imports keep their structure).
//! Original names are kept so the files stay understandable outside the app.

use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use sqlx::SqliteConnection;

use crate::config::Config;
use crate::indexer::scan::{self, mtime_secs};
use crate::library::{self, Library};
use crate::registry::{MAGIC_LEN, registry};
use crate::state::App;

/// Keeps only the final component of a client-supplied file name and drops anything that
/// is not allowed in a file name. Returns `None` if nothing usable is left.
pub fn sanitize_file_name(raw: &str) -> Option<String> {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = last
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        .collect();
    let clean = clean.trim().trim_start_matches('.').trim().to_string();
    if clean.is_empty() || clean == "." || clean == ".." {
        return None;
    }
    // Keep names reasonably short (bytes), cutting at a char boundary.
    let mut end = clean.len().min(200);
    while !clean.is_char_boundary(end) {
        end -= 1;
    }
    Some(clean[..end].to_string())
}

/// `fuchs.svg` → `fuchs (2).svg`
pub fn with_suffix(name: &str, n: usize) -> String {
    let (dir, file) = match name.rfind('/') {
        Some(i) => (&name[..=i], &name[i + 1..]),
        None => ("", name),
    };
    match file.rfind('.') {
        Some(i) if i > 0 => format!("{dir}{} ({n}){}", &file[..i], &file[i..]),
        _ => format!("{dir}{file} ({n})"),
    }
}

/// First name in `dir` that does not exist yet.
pub fn unique_name(dir: &Path, name: &str) -> String {
    let mut candidate = name.to_string();
    let mut n = 2;
    while dir.join(&candidate).exists() {
        candidate = with_suffix(name, n);
        n += 1;
    }
    candidate
}

fn detect(path: &Path) -> (String, String) {
    let reg = registry();
    let head = if reg.needs_magic(path) {
        let mut buf = vec![0u8; MAGIC_LEN];
        std::fs::File::open(path)
            .and_then(|mut f| f.read(&mut buf))
            .map(|n| {
                buf.truncate(n);
                buf
            })
            .ok()
    } else {
        None
    };
    let t = reg.detect(path, head.as_deref());
    (t.id.clone(), t.category.clone())
}

/// Registers a file that already lies at `<managed>/<design_id>/<rel_in_design>`.
async fn register(
    conn: &mut SqliteConnection,
    lib: &Library,
    design_id: i64,
    rel_in_design: &str,
    hash: Option<&str>,
) -> Result<i64> {
    let rel = format!("{design_id}/{rel_in_design}");
    let path = lib.resolve(&rel).context("invalid path")?;
    let meta = std::fs::metadata(&path)?;
    let (file_type, category) = detect(&path);
    scan::insert_file(
        conn,
        lib.id,
        design_id,
        &rel,
        meta.len() as i64,
        mtime_secs(&meta),
        &file_type,
        &category,
        &format!("m:{design_id}"),
        hash,
        "manual",
    )
    .await
}

/// A file received from an upload, stored in the tmp directory.
pub struct Received {
    pub name: String,
    pub tmp: PathBuf,
    pub hash: String,
}

impl Drop for Received {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.tmp);
    }
}

pub fn is_zip(name: &str) -> bool {
    name.to_lowercase().ends_with(".zip")
}

/// Stores uploaded files. Without `design_id`, ZIPs become one design each and all other
/// files together form one new design; with `design_id`, everything is added to that
/// design (also if its other files live in an external library). Returns the design ids.
pub async fn store_upload(
    app: &App,
    files: Vec<Received>,
    design_id: Option<i64>,
    name: Option<String>,
    as_cover: bool,
) -> Result<Vec<i64>> {
    let lib = library::managed(&app.db).await?;
    let mut designs = Vec::new();
    let (zips, plain): (Vec<Received>, Vec<Received>) = if design_id.is_some() {
        (Vec::new(), files)
    } else {
        files.into_iter().partition(|f| is_zip(&f.name))
    };
    for z in zips {
        designs.push(import_zip(app, &lib, &z).await?);
    }
    if !plain.is_empty() {
        let mut tx = app.db.begin().await?;
        let target = match design_id {
            Some(id) => {
                sqlx::query("SELECT id FROM design WHERE id = ?")
                    .bind(id)
                    .fetch_optional(&mut *tx)
                    .await?
                    .context("design not found")?;
                id
            }
            None => match name.filter(|n| !n.trim().is_empty()) {
                Some(n) => {
                    let default = crate::library::grouping::stem(&plain[0].name);
                    crate::design::create_named(&mut tx, n.trim(), default).await?
                }
                None => {
                    let n = crate::library::grouping::stem(&plain[0].name).to_string();
                    crate::design::create(&mut tx, &n).await?
                }
            },
        };
        let placed = place_files(&mut tx, &lib, target, &plain).await?;
        let cover = placed
            .iter()
            .find(|(_, category)| category == "image")
            .map(|(id, _)| *id);
        // Photo of the finished piece: becomes the cover right away (shown once its
        // preview is ready; until then the automatic cover stays).
        if as_cover && let Some(id) = cover {
            sqlx::query("UPDATE design SET cover_file_id = ? WHERE id = ?")
                .bind(id)
                .bind(target)
                .execute(&mut *tx)
                .await?;
        }
        crate::design::touch(&mut tx, target).await?;
        tx.commit().await?;
        designs.push(target);
    }
    app.search.index_designs(&designs).await?;
    app.indexer.wake();
    Ok(designs)
}

/// Moves received files into the design folder `<managed>/<design_id>/` (unique names)
/// and registers them. Returns (file id, category) in the order of `files`.
pub(crate) async fn place_files(
    conn: &mut SqliteConnection,
    lib: &Library,
    design_id: i64,
    files: &[Received],
) -> Result<Vec<(i64, String)>> {
    let dir = lib.root().join(design_id.to_string());
    std::fs::create_dir_all(&dir)?;
    let mut out = Vec::new();
    for f in files {
        let file_name = unique_name(&dir, &f.name);
        move_file(&f.tmp, &dir.join(&file_name))?;
        let id = register(conn, lib, design_id, &file_name, Some(&f.hash)).await?;
        let category: String = sqlx::query_scalar("SELECT category FROM file WHERE id = ?")
            .bind(id)
            .fetch_one(&mut *conn)
            .await?;
        out.push((id, category));
    }
    Ok(out)
}

fn move_file(from: &Path, to: &Path) -> Result<()> {
    if std::fs::rename(from, to).is_err() {
        // Different filesystem: copy + remove.
        std::fs::copy(from, to)?;
        std::fs::remove_file(from)?;
    }
    Ok(())
}

/// Validated, normalized relative path of a ZIP entry, or an error for anything unsafe.
fn safe_entry_path(name: &str) -> Result<PathBuf> {
    if name.contains('\0') {
        bail!("invalid entry name");
    }
    let normalized = name.replace('\\', "/");
    let p = Path::new(&normalized);
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Normal(x) => out.push(x),
            Component::CurDir => {}
            // Absolute paths, drive prefixes and `..` are Zip-Slip attempts.
            _ => bail!("unsafe path in ZIP: {name}"),
        }
    }
    if out.as_os_str().is_empty() {
        bail!("empty path in ZIP");
    }
    Ok(out)
}

fn skipped_entry(path: &Path) -> bool {
    path.components().any(|c| {
        let s = c.as_os_str().to_string_lossy();
        s.starts_with('.') || s == "__MACOSX"
    })
}

/// Extracts a ZIP into `dest` with all safety checks. Returns the extracted relative paths.
pub fn extract_zip(zip_path: &Path, dest: &Path, cfg: &Config) -> Result<Vec<String>> {
    let f = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(f).context("not a valid ZIP file")?;
    if archive.len() > cfg.zip_max_entries {
        bail!(
            "ZIP has too many entries ({} > {})",
            archive.len(),
            cfg.zip_max_entries
        );
    }
    // Declared sizes first (cheap), actual bytes are counted during extraction.
    let mut declared = 0u64;
    for i in 0..archive.len() {
        let e = archive.by_index_raw(i)?;
        declared = declared.saturating_add(e.size());
        if e.compressed_size() > 0 && e.size() / e.compressed_size().max(1) > cfg.zip_max_ratio {
            bail!("ZIP entry {} has a suspicious compression ratio", e.name());
        }
    }
    if declared > cfg.zip_max_total_size {
        bail!("ZIP content too large ({declared} bytes)");
    }

    let mut written_total = 0u64;
    let mut out = Vec::new();
    for i in 0..archive.len() {
        let mut e = archive.by_index(i)?;
        let rel = safe_entry_path(e.name())?;
        if e.is_symlink() || e.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            bail!(
                "symbolic links are not allowed in ZIP imports: {}",
                e.name()
            );
        }
        if e.is_dir() || skipped_entry(&rel) {
            continue;
        }
        let target = dest.join(&rel);
        std::fs::create_dir_all(target.parent().unwrap())?;
        let mut file = std::fs::File::create_new(&target)
            .with_context(|| format!("duplicate entry {}", e.name()))?;
        let remaining = cfg.zip_max_total_size - written_total;
        let compressed = e.compressed_size().max(1);
        let mut limited = (&mut e).take(remaining + 1);
        let mut buf = [0u8; 64 * 1024];
        let mut written = 0u64;
        loop {
            let n = limited.read(&mut buf)?;
            if n == 0 {
                break;
            }
            written += n as u64;
            if written_total + written > cfg.zip_max_total_size {
                bail!("ZIP content too large");
            }
            if written / compressed > cfg.zip_max_ratio && written > 1024 * 1024 {
                bail!("ZIP entry exceeds the allowed compression ratio");
            }
            file.write_all(&buf[..n])?;
        }
        written_total += written;
        out.push(
            rel.components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/"),
        );
    }
    if out.is_empty() {
        bail!("ZIP contains no files");
    }
    Ok(out)
}

/// ZIP import: one design, directory structure kept. All-or-nothing via a staging folder.
async fn import_zip(app: &App, lib: &Library, z: &Received) -> Result<i64> {
    let staging = app
        .cfg
        .tmp_dir()
        .join(format!("zip-{}", rand::random::<u64>()));
    std::fs::create_dir_all(&staging)?;
    let (zip_path, dest, cfg) = (z.tmp.clone(), staging.clone(), app.cfg.clone());
    let result = tokio::task::spawn_blocking(move || extract_zip(&zip_path, &dest, &cfg)).await?;
    let paths = match result {
        Ok(p) => p,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(e);
        }
    };
    let mut tx = app.db.begin().await?;
    let name = crate::library::grouping::stem(&z.name).to_string();
    let design_id = crate::design::create_named(&mut tx, &name, &name).await?;
    let dir = lib.root().join(design_id.to_string());
    if dir.exists() {
        // Leftover folder of a deleted design with the same id: keep it, never overwrite.
        let backup = lib
            .root()
            .join(format!("{design_id}.orphan-{}", rand::random::<u32>()));
        std::fs::rename(&dir, backup)?;
    }
    move_file_or_dir(&staging, &dir)?;
    for p in &paths {
        register(&mut tx, lib, design_id, p, None).await?;
    }
    tx.commit().await?;
    Ok(design_id)
}

/// Staging lives in the local temp folder; the upload folder may be on another file
/// system (NAS), where a rename fails: then copy and remove.
fn move_file_or_dir(from: &Path, to: &Path) -> Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    copy_dir(from, to).context("moving imported files into the managed library")?;
    std::fs::remove_dir_all(from)?;
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Physically deletes a file of the managed library and removes it from the index.
/// Designs without files afterwards are deleted. Returns whether the design was deleted.
pub async fn delete_file(app: &App, file_id: i64) -> Result<bool> {
    let (design_id, rel, lib_id): (i64, String, i64) =
        sqlx::query_as("SELECT design_id, rel_path, library_id FROM file WHERE id = ?")
            .bind(file_id)
            .fetch_one(&app.db)
            .await?;
    let lib = library::get(&app.db, lib_id).await?;
    if !lib.is_managed() {
        bail!("only files of the managed library can be deleted");
    }
    remove_physical(&lib, &rel)?;
    scan::remove_files(app, &[file_id]).await?;
    let mut tx = app.db.begin().await?;
    let deleted = crate::design::delete_if_empty(&mut tx, &[design_id]).await?;
    crate::design::fix_covers(&mut tx, &[design_id]).await?;
    tx.commit().await?;
    app.search.index_designs(&[design_id]).await?;
    Ok(!deleted.is_empty())
}

pub(crate) fn remove_physical(lib: &Library, rel: &str) -> Result<()> {
    let path = lib.resolve(rel).context("invalid path")?;
    if path.exists() {
        let real = library::ensure_inside(&lib.root(), &path)?;
        std::fs::remove_file(&real)?;
        // Remove now-empty folders up to the design folder.
        let mut dir = real.parent().map(Path::to_path_buf);
        let root = crate::library::canonicalize(lib.root())?;
        while let Some(d) = dir {
            if d == root || std::fs::remove_dir(&d).is_err() {
                break;
            }
            dir = d.parent().map(Path::to_path_buf);
        }
    }
    Ok(())
}

/// Deletes a design. Allowed if all its files are managed (deleted physically) or missing
/// (only index entries). The app never deletes files in external libraries.
pub async fn delete_design(app: &App, design_id: i64) -> Result<()> {
    let files: Vec<(i64, String, i64, String)> = sqlx::query_as(
        "SELECT f.id, f.rel_path, f.library_id, f.status FROM file f WHERE f.design_id = ?",
    )
    .bind(design_id)
    .fetch_all(&app.db)
    .await?;
    let mut libs = std::collections::HashMap::new();
    for (_, _, lib_id, status) in &files {
        let lib = match libs.get(lib_id) {
            Some(l) => l,
            None => {
                libs.insert(*lib_id, library::get(&app.db, *lib_id).await?);
                &libs[lib_id]
            }
        };
        if !lib.is_managed() && status == "present" {
            bail!("the design has files in an external library; they are never deleted by Kramuri");
        }
    }
    for (_, rel, lib_id, _) in &files {
        let lib = &libs[lib_id];
        if lib.is_managed() {
            remove_physical(lib, rel)?;
        }
    }
    let ids: Vec<i64> = files.iter().map(|f| f.0).collect();
    scan::remove_files(app, &ids).await?;
    sqlx::query("DELETE FROM design WHERE id = ?")
        .bind(design_id)
        .execute(&app.db)
        .await?;
    app.search.index_designs(&[design_id]).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_names() {
        assert_eq!(
            sanitize_file_name("../../etc/passwd").as_deref(),
            Some("passwd")
        );
        assert_eq!(
            sanitize_file_name("C:\\Users\\x\\fuchs.svg").as_deref(),
            Some("fuchs.svg")
        );
        assert_eq!(sanitize_file_name("..").as_deref(), None);
        assert_eq!(sanitize_file_name(".hidden").as_deref(), Some("hidden"));
        assert_eq!(
            sanitize_file_name("a\u{0}b<>.svg").as_deref(),
            Some("ab.svg")
        );
        assert_eq!(
            sanitize_file_name("Schlüssel.svg").as_deref(),
            Some("Schlüssel.svg")
        );
    }

    #[test]
    fn suffixes() {
        assert_eq!(with_suffix("fuchs.svg", 2), "fuchs (2).svg");
        assert_eq!(with_suffix("dir/README", 3), "dir/README (3)");
    }

    #[test]
    fn rejects_unsafe_zip_paths() {
        assert!(safe_entry_path("../evil.sh").is_err());
        assert!(safe_entry_path("a/../../evil").is_err());
        assert!(safe_entry_path("/etc/passwd").is_err());
        assert!(safe_entry_path("..\\..\\evil").is_err());
        assert_eq!(
            safe_entry_path("./a/b.svg").unwrap(),
            PathBuf::from("a/b.svg")
        );
    }
}
