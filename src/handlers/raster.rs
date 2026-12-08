//! PNG/JPEG/WebP: dimensions; the preview is the image itself (scaled centrally).

use std::path::Path;

use anyhow::{Context, Result};
use serde_json::json;

use super::FileHandler;

pub struct RasterHandler;

impl FileHandler for RasterHandler {
    fn file_types(&self) -> &[&'static str] {
        &["png", "jpeg", "webp"]
    }

    fn extract_metadata(&self, file: &Path) -> Result<serde_json::Value> {
        let reader = image::ImageReader::open(file)?.with_guessed_format()?;
        let format = reader.format().map(|f| format!("{f:?}").to_lowercase());
        let (w, h) = reader.into_dimensions().context("reading image header")?;
        Ok(json!({ "width_px": w, "height_px": h, "format": format }))
    }

    fn extract_search_text(&self, _file: &Path) -> Result<String> {
        Ok(String::new())
    }

    fn generate_preview(&self, file: &Path) -> Result<Option<Vec<u8>>> {
        Ok(Some(std::fs::read(file)?))
    }
}
