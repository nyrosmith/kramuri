//! File type handlers: metadata, search text and preview extraction.
//!
//! The [`FileHandler`] trait is the extension point. Its boundary only uses paths, JSON
//! values, strings and bytes, so a future WASM plugin can sit behind it. Handlers never
//! decide the file type or category (that is the registry's job) and a handler failure
//! never affects indexing: the file stays indexed, only the preview gets `failed`.

pub mod corel;
pub mod dwg;
pub mod dxf;
pub mod freecad;
pub mod gcode;
pub mod lightburn;
pub mod postscript;
pub mod raster;
pub mod scut;
pub mod step;
pub mod stl;
pub mod svg;
pub mod threemf;
mod util;

use std::path::Path;

use anyhow::Result;

pub trait FileHandler: Send + Sync {
    /// Registry file type ids this handler serves.
    fn file_types(&self) -> &[&'static str];

    fn extract_metadata(&self, file: &Path) -> Result<serde_json::Value>;

    fn extract_search_text(&self, file: &Path) -> Result<String>;

    /// Encoded image (PNG, JPEG, …) or `None` if the file has no preview.
    /// Conversion to the cached WebP happens centrally.
    fn generate_preview(&self, file: &Path) -> Result<Option<Vec<u8>>>;

    /// Whether the browser should render a preview when the server has none (3D meshes).
    fn client_renderable(&self) -> bool {
        false
    }

    /// All three at once. Handlers that parse the file once may override this.
    fn process(&self, file: &Path) -> HandlerOutput {
        let metadata = self.extract_metadata(file).unwrap_or_else(|e| {
            tracing::warn!("metadata extraction failed for {}: {e:#}", file.display());
            serde_json::json!({ "error": format!("{e:#}") })
        });
        let search_text = self.extract_search_text(file).unwrap_or_default();
        let preview = match self.generate_preview(file) {
            Ok(Some(bytes)) => PreviewData::Image(bytes),
            Ok(None) if self.client_renderable() => PreviewData::None("client".into()),
            Ok(None) => PreviewData::None("no_preview".into()),
            Err(e) => PreviewData::Error(format!("{e:#}")),
        };
        HandlerOutput {
            metadata,
            search_text,
            preview,
        }
    }
}

#[derive(Debug)]
pub enum PreviewData {
    /// Encoded image from the handler.
    Image(Vec<u8>),
    /// No preview; the reason is a stable code (`client`, `no_preview`, `no_thumbnail`).
    None(String),
    Error(String),
}

#[derive(Debug)]
pub struct HandlerOutput {
    pub metadata: serde_json::Value,
    pub search_text: String,
    pub preview: PreviewData,
}

impl HandlerOutput {
    /// The file could not be parsed at all.
    pub fn error(e: anyhow::Error) -> Self {
        let msg = format!("{e:#}");
        Self {
            metadata: serde_json::json!({ "error": msg }),
            search_text: String::new(),
            preview: PreviewData::Error(msg),
        }
    }
}

static HANDLERS: &[&dyn FileHandler] = &[
    &svg::SvgHandler,
    &raster::RasterHandler,
    &stl::StlHandler,
    &threemf::ThreeMfHandler,
    &step::StepHandler,
    &gcode::GcodeHandler,
    &freecad::FreeCadHandler,
    &lightburn::LightBurnHandler,
    &dxf::DxfHandler,
    &scut::ScutHandler,
    &corel::CorelHandler,
    &dwg::DwgHandler,
    &postscript::PostScriptHandler,
];

pub fn handler_for(file_type: &str) -> Option<&'static dyn FileHandler> {
    HANDLERS
        .iter()
        .copied()
        .find(|h| h.file_types().contains(&file_type))
}

/// File types whose previews the browser renders when the server provides none.
pub fn client_renderable(file_type: &str) -> bool {
    handler_for(file_type).is_some_and(|h| h.client_renderable())
}
