use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use anyhow::{Context, Result};

/// Reads at most `limit` bytes from the start of a file.
pub fn read_head(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let f = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut buf = Vec::new();
    f.take(limit as u64).read_to_end(&mut buf)?;
    Ok(buf)
}

/// Reads at most `limit` bytes from the end of a file.
pub fn read_tail(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let start = len.saturating_sub(limit as u64);
    f.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)?;
    Ok(buf)
}

/// Reads one entry of a ZIP archive, refusing entries larger than `max`.
pub fn zip_entry<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
    max: u64,
) -> Result<Option<Vec<u8>>> {
    let entry = match zip.by_name(name) {
        Ok(e) => e,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    anyhow::ensure!(entry.size() <= max, "zip entry {name} too large");
    let mut buf = Vec::with_capacity(entry.size() as usize);
    entry.take(max + 1).read_to_end(&mut buf)?;
    anyhow::ensure!(buf.len() as u64 <= max, "zip entry {name} too large");
    Ok(Some(buf))
}

/// Case-insensitive lookup of a ZIP entry name.
pub fn find_zip_name<R: Read + Seek>(zip: &zip::ZipArchive<R>, wanted: &str) -> Option<String> {
    let wanted = wanted.trim_start_matches('/');
    zip.file_names()
        .find(|n| n.eq_ignore_ascii_case(wanted))
        .map(str::to_string)
}
