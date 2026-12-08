//! CorelDRAW (`.cdr`). Since X4 a ZIP package; verified against real files (2015): it
//! contains `metadata/thumbnails/thumbnail.bmp` (256 px, the drawing) and often
//! `page1.bmp`. Older RIFF files (no ZIP) have no preview here.

use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{Value, json};

use super::{FileHandler, HandlerOutput, PreviewData};

pub struct CorelHandler;

const THUMBNAILS: &[&str] = &[
    "metadata/thumbnails/thumbnail.bmp",
    "metadata/thumbnails/thumbnail.png",
    "metadata/thumbnails/page1.bmp",
];

/// (ZIP package?, embedded thumbnail)
fn load(file: &Path) -> Result<(bool, Option<Vec<u8>>)> {
    let f = std::fs::File::open(file)?;
    let Ok(mut zip) = zip::ZipArchive::new(f) else {
        return Ok((false, None));
    };
    for name in THUMBNAILS {
        if let Ok(mut entry) = zip.by_name(name) {
            // Thumbnails are small; anything huge is not what we are looking for.
            anyhow::ensure!(entry.size() < 32 * 1024 * 1024, "thumbnail too large");
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).context("reading thumbnail")?;
            return Ok((true, Some(buf)));
        }
    }
    Ok((true, None))
}

fn metadata(package: bool, thumb: bool) -> Value {
    json!({ "format": if package { "zip" } else { "riff" }, "has_thumbnail": thumb })
}

impl FileHandler for CorelHandler {
    fn file_types(&self) -> &[&'static str] {
        &["cdr"]
    }

    fn extract_metadata(&self, file: &Path) -> Result<Value> {
        let (package, thumb) = load(file)?;
        Ok(metadata(package, thumb.is_some()))
    }

    fn extract_search_text(&self, _file: &Path) -> Result<String> {
        Ok(String::new())
    }

    fn generate_preview(&self, file: &Path) -> Result<Option<Vec<u8>>> {
        Ok(load(file)?.1)
    }

    fn process(&self, file: &Path) -> HandlerOutput {
        match load(file) {
            Ok((package, thumb)) => HandlerOutput {
                metadata: metadata(package, thumb.is_some()),
                search_text: String::new(),
                preview: match thumb {
                    Some(t) => PreviewData::Image(t),
                    None => PreviewData::None("no_thumbnail".into()),
                },
            },
            Err(e) => HandlerOutput::error(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn thumbnail_from_package() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.cdr");
        let mut bmp = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(4, 4, image::Rgb([255, 0, 0]))
            .write_to(&mut bmp, image::ImageFormat::Bmp)
            .unwrap();
        let mut w = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        w.start_file(
            "metadata/thumbnails/thumbnail.bmp",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        w.write_all(bmp.get_ref()).unwrap();
        w.finish().unwrap();
        let PreviewData::Image(img) = CorelHandler.process(&path).preview else {
            panic!("no preview");
        };
        assert!(image::load_from_memory(&img).is_ok());

        std::fs::write(&path, b"RIFF....CDR9").unwrap();
        assert!(matches!(
            CorelHandler.process(&path).preview,
            PreviewData::None(_)
        ));
    }
}
