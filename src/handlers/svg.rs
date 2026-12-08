//! SVG: rendered with resvg (no external resources), dimensions and text content.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use quick_xml::events::Event;
use resvg::usvg;
use serde_json::json;

use super::{FileHandler, HandlerOutput, PreviewData};

pub struct SvgHandler;

/// Rendered size before the central downscale to the preview size.
const RENDER_SIZE: u32 = 1024;
const MAX_TEXTS: usize = 200;

struct SvgInfo {
    width: Option<String>,
    height: Option<String>,
    view_box: Option<String>,
    title: Option<String>,
    texts: Vec<String>,
    has_text: bool,
}

fn scan(data: &[u8]) -> Result<SvgInfo> {
    let mut reader = quick_xml::Reader::from_reader(data);
    reader.config_mut().trim_text(true);
    let mut info = SvgInfo {
        width: None,
        height: None,
        view_box: None,
        title: None,
        texts: Vec::new(),
        has_text: false,
    };
    let mut buf = Vec::new();
    let mut seen_root = false;
    // Depth inside <text>/<title>/<desc> elements.
    let mut in_text = 0usize;
    let mut in_title = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) => {
                let name = e.local_name();
                let name = name.as_ref();
                if !seen_root {
                    anyhow::ensure!(name == b"svg", "root element is not <svg>");
                    seen_root = true;
                    for a in e.attributes().flatten() {
                        let v = a.unescape_value().unwrap_or_default().to_string();
                        match a.key.local_name().as_ref() {
                            b"width" => info.width = Some(v),
                            b"height" => info.height = Some(v),
                            b"viewBox" => info.view_box = Some(v),
                            _ => {}
                        }
                    }
                }
                if matches!(name, b"text" | b"tspan" | b"textPath") {
                    info.has_text = true;
                    in_text += 1;
                }
                if name == b"title" && info.title.is_none() {
                    in_title = true;
                }
            }
            Ok(Event::End(e)) => {
                let name = e.local_name();
                if matches!(name.as_ref(), b"text" | b"tspan" | b"textPath") {
                    in_text = in_text.saturating_sub(1);
                }
                if name.as_ref() == b"title" {
                    in_title = false;
                }
            }
            Ok(Event::Text(t)) => {
                let text = t.unescape().unwrap_or_default().trim().to_string();
                if text.is_empty() {
                    continue;
                }
                if in_title {
                    info.title = Some(text);
                } else if in_text > 0 && info.texts.len() < MAX_TEXTS {
                    info.texts.push(text);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(e).context("invalid SVG/XML"),
            _ => {}
        }
        buf.clear();
    }
    anyhow::ensure!(seen_root, "no <svg> element");
    Ok(info)
}

fn options(has_text: bool) -> usvg::Options<'static> {
    let mut opts = usvg::Options {
        resources_dir: None,
        ..Default::default()
    };
    // Never load anything from outside the file: only embedded data: URLs are allowed.
    opts.image_href_resolver = usvg::ImageHrefResolver {
        resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
        resolve_string: Box::new(|_, _| None),
    };
    if has_text {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        opts.fontdb = Arc::new(db);
    }
    opts
}

/// Renders the visible content. A drawing that uses only part of a large canvas is
/// rendered a second time zoomed to that part, so the preview is sharp and fills the space.
/// Transparent background, original colors (used for generated drawings like DXF).
pub fn render(data: &[u8], has_text: bool) -> Result<Vec<u8>> {
    render_with(data, has_text, false)
}

/// Preview of a user SVG: like `render`, but hairlines (laser cut lines, often far below a
/// pixel) are made visible. The background (light or dark, by content) is added when the
/// preview is encoded (`preview::backdrop`).
pub fn render_document(data: &[u8], has_text: bool) -> Result<Vec<u8>> {
    render_with(data, has_text, true)
}

fn render_with(data: &[u8], has_text: bool, paper: bool) -> Result<Vec<u8>> {
    let tree = usvg::Tree::from_data(data, &options(has_text)).context("parsing SVG")?;
    let size = tree.size();
    let (cw, ch) = (size.width(), size.height());
    let full = render_region(&tree, 0.0, 0.0, cw, ch)?;
    let (pw, ph) = (full.width(), full.height());
    let mut img = to_image(&full)?;
    // Decided on the full view: zoomed to the content, the lines may get a bit thicker but
    // still vanish once the preview is scaled down.
    let hairlines = paper && only_hairlines(&img);
    if hairlines {
        widen_lines(&mut img);
    }
    let finish = |img: image::RgbaImage| -> Result<Vec<u8>> {
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .context("encoding PNG")?;
        Ok(png)
    };
    if let Some((x0, y0, x1, y1)) = crate::preview::trim::content_box(&img)
        && ((x1 - x0) < pw * 8 / 10 || (y1 - y0) < ph * 8 / 10)
    {
        // Content box in SVG units, with a margin, limited to the canvas (things outside
        // the canvas are not visible in the original either).
        let s = cw / pw as f32;
        let (bw, bh) = ((x1 - x0) as f32 * s, (y1 - y0) as f32 * s);
        let m = bw.max(bh) * 0.06;
        let rx = (x0 as f32 * s - m).max(0.0);
        let ry = (y0 as f32 * s - m).max(0.0);
        let rw = (x1 as f32 * s + m).min(cw) - rx;
        let rh = (y1 as f32 * s + m).min(ch) - ry;
        if rw > 0.0 && rh > 0.0 {
            let mut region = to_image(&render_region(&tree, rx, ry, rw, rh)?)?;
            if hairlines {
                widen_lines(&mut region);
            }
            return finish(region);
        }
    }
    finish(img)
}

/// Straight (not premultiplied) RGBA copy of a pixmap.
fn to_image(pixmap: &resvg::tiny_skia::Pixmap) -> Result<image::RgbaImage> {
    let data = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    image::RgbaImage::from_raw(pixmap.width(), pixmap.height(), data).context("pixmap")
}

/// Radius (render pixels) hairlines are widened to; ~1–2 px after scaling to a grid card.
const HAIRLINE_RADIUS: i64 = 2;

/// A drawing without a single half-opaque pixel consists of sub-pixel lines only.
fn only_hairlines(img: &image::RgbaImage) -> bool {
    let max_alpha = img.pixels().map(|p| p[3]).max().unwrap_or(0);
    max_alpha > 0 && max_alpha < 128
}

/// Raises lines to full opacity and widens them, keeping their color.
fn widen_lines(img: &mut image::RgbaImage) {
    let src = img.clone();
    let (w, h) = (i64::from(img.width()), i64::from(img.height()));
    for (x, y, p) in img.enumerate_pixels_mut() {
        let (x, y) = (i64::from(x), i64::from(y));
        let mut best = image::Rgba([0, 0, 0, 0]);
        for dy in -HAIRLINE_RADIUS..=HAIRLINE_RADIUS {
            for dx in -HAIRLINE_RADIUS..=HAIRLINE_RADIUS {
                let (nx, ny) = (x + dx, y + dy);
                if (0..w).contains(&nx) && (0..h).contains(&ny) {
                    let q = src.get_pixel(nx as u32, ny as u32);
                    if q[3] > best[3] {
                        best = *q;
                    }
                }
            }
        }
        if best[3] > 0 {
            best[3] = 255;
        }
        *p = best;
    }
}

fn render_region(
    tree: &usvg::Tree,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> Result<resvg::tiny_skia::Pixmap> {
    let scale = RENDER_SIZE as f32 / w.max(h);
    let pw = ((w * scale).ceil() as u32).max(1);
    let ph = ((h * scale).ceil() as u32).max(1);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(pw, ph).context("invalid SVG size")?;
    let transform = resvg::tiny_skia::Transform::from_translate(-x, -y).post_scale(scale, scale);
    resvg::render(tree, transform, &mut pixmap.as_mut());
    Ok(pixmap)
}

impl FileHandler for SvgHandler {
    fn file_types(&self) -> &[&'static str] {
        &["svg"]
    }

    fn extract_metadata(&self, file: &Path) -> Result<serde_json::Value> {
        let info = scan(&std::fs::read(file)?)?;
        Ok(metadata(&info))
    }

    fn extract_search_text(&self, file: &Path) -> Result<String> {
        let info = scan(&std::fs::read(file)?)?;
        Ok(search_text(&info))
    }

    fn generate_preview(&self, file: &Path) -> Result<Option<Vec<u8>>> {
        let data = std::fs::read(file)?;
        let info = scan(&data)?;
        render_document(&data, info.has_text).map(Some)
    }

    fn process(&self, file: &Path) -> HandlerOutput {
        let data = match std::fs::read(file) {
            Ok(d) => d,
            Err(e) => return HandlerOutput::error(e.into()),
        };
        let info = match scan(&data) {
            Ok(i) => i,
            Err(e) => return HandlerOutput::error(e),
        };
        HandlerOutput {
            metadata: metadata(&info),
            search_text: search_text(&info),
            preview: match render_document(&data, info.has_text) {
                Ok(png) => PreviewData::Image(png),
                Err(e) => PreviewData::Error(format!("{e:#}")),
            },
        }
    }
}

fn metadata(info: &SvgInfo) -> serde_json::Value {
    json!({
        "width": info.width,
        "height": info.height,
        "view_box": info.view_box,
        "title": info.title,
        "texts": info.texts,
    })
}

fn search_text(info: &SvgInfo) -> String {
    let mut parts: Vec<&str> = info.texts.iter().map(String::as_str).collect();
    if let Some(t) = &info.title {
        parts.push(t);
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(png: &[u8]) -> image::RgbaImage {
        image::load_from_memory(png).unwrap().to_rgba8()
    }

    /// Laser cut line: black hairline on a huge canvas (CorelDRAW export).
    const HAIRLINE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 26000 26000">
        <rect x="1000" y="1000" width="24000" height="24000" fill="none" stroke="black" stroke-width="5"/></svg>"#;

    #[test]
    fn hairlines_become_visible() {
        let img = decode(&render_document(HAIRLINE, false).unwrap());
        assert_eq!(img.get_pixel(0, 0)[3], 0, "background stays transparent");
        let strongest = img.pixels().map(|p| p[3]).max().unwrap();
        assert_eq!(strongest, 255, "line raised to full opacity");
    }

    #[test]
    fn normal_drawings_keep_their_look() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
            <circle cx="50" cy="50" r="40" fill="red"/></svg>"#;
        let img = decode(&render_document(svg, false).unwrap());
        let (w, h) = img.dimensions();
        assert_eq!(*img.get_pixel(w / 2, h / 2), image::Rgba([255, 0, 0, 255]));
        assert_eq!(img.get_pixel(0, 0)[3], 0);
    }
}
