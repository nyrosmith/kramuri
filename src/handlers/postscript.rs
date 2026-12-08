//! Illustrator (`.ai`) and EPS. Rendering PostScript would need Ghostscript; instead the
//! thumbnail Illustrator writes into the XMP metadata (`xmpGImg:image`, base64 JPEG) is
//! used. Verified against real files: 9 of 13 AI and 74 of 115 EPS files carry one.

use std::path::Path;

use anyhow::Result;
use base64::Engine;
use serde_json::{Value, json};

use super::{FileHandler, HandlerOutput, PreviewData};

pub struct PostScriptHandler;

/// Thumbnails sit in the XMP packet near the start; huge files are not read completely.
const MAX_SCAN: u64 = 64 * 1024 * 1024;

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|i| i + from)
}

/// The base64 JPEG of the first `xmpGImg:image` (element or attribute form).
pub fn xmp_thumbnail(d: &[u8]) -> Option<Vec<u8>> {
    let tag = find(d, b"xmpGImg:image", 0)?;
    let after = tag + b"xmpGImg:image".len();
    let (start, end) = match d.get(after)? {
        b'>' => (after + 1, find(d, b"<", after + 1)?),
        b'=' if d.get(after + 1)? == &b'"' => (after + 2, find(d, b"\"", after + 2)?),
        _ => return None,
    };
    let text = String::from_utf8_lossy(&d[start..end]).replace("&#xA;", "");
    let b64: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD.decode(b64).ok()
}

fn load(file: &Path) -> Result<(String, Option<Vec<u8>>)> {
    use std::io::Read;
    let mut d = Vec::new();
    std::fs::File::open(file)?
        .take(MAX_SCAN)
        .read_to_end(&mut d)?;
    let kind = if d.starts_with(b"%PDF-") {
        "pdf"
    } else if d.starts_with(&[0xC5, 0xD0, 0xD3, 0xC6]) {
        "dos-eps"
    } else if d.starts_with(b"%!PS") {
        "postscript"
    } else {
        "unknown"
    };
    Ok((kind.into(), xmp_thumbnail(&d)))
}

fn metadata(kind: &str, thumb: bool) -> Value {
    json!({ "container": kind, "has_thumbnail": thumb })
}

impl FileHandler for PostScriptHandler {
    fn file_types(&self) -> &[&'static str] {
        &["ai", "eps"]
    }

    fn extract_metadata(&self, file: &Path) -> Result<Value> {
        let (k, t) = load(file)?;
        Ok(metadata(&k, t.is_some()))
    }

    fn extract_search_text(&self, _file: &Path) -> Result<String> {
        Ok(String::new())
    }

    fn generate_preview(&self, file: &Path) -> Result<Option<Vec<u8>>> {
        Ok(load(file)?.1)
    }

    fn process(&self, file: &Path) -> HandlerOutput {
        match load(file) {
            Ok((k, thumb)) => HandlerOutput {
                metadata: metadata(&k, thumb.is_some()),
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

    #[test]
    fn thumbnail_from_xmp_element_and_attribute() {
        let jpeg = {
            let mut c = std::io::Cursor::new(Vec::new());
            image::RgbImage::from_pixel(4, 4, image::Rgb([200, 10, 10]))
                .write_to(&mut c, image::ImageFormat::Jpeg)
                .unwrap();
            c.into_inner()
        };
        let b64 = base64::engine::general_purpose::STANDARD.encode(&jpeg);
        let (a, b) = b64.split_at(10);
        let element =
            format!("%!PS-Adobe-3.1 EPSF-3.0\n<xmpGImg:image>{a}&#xA;{b}</xmpGImg:image>");
        assert_eq!(xmp_thumbnail(element.as_bytes()).unwrap(), jpeg);
        let attribute = format!("%PDF-1.5 <rdf:li xmpGImg:image=\"{b64}\"/>");
        assert_eq!(xmp_thumbnail(attribute.as_bytes()).unwrap(), jpeg);
        assert!(xmp_thumbnail(b"%!PS no preview here").is_none());
    }
}
