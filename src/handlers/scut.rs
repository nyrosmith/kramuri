//! Sure Cuts A Lot (`.scut`, cutting plotter software, Cricut-compatible). XML, verified
//! against real files (version 1.16):
//!
//! ```text
//! <xml version="1.0"><sure_cuts_alot …><cricut_data mat_size_x="24" mat_size_y="12">
//!   <group_data …><shape_svg x y w h (inches on the mat) …>
//!     <outlines emw emh><path t="u"><pt x y t="c|co|l"/>…
//! ```
//!
//! Shape positions are relative to their group. Points live in an "em" box (`emw` × `emh`, y pointing down) that is scaled into the
//! shape's box on the mat. `t="c"` is a point on a curve, `t="l"` a point reached by a
//! line, `t="co"` a control point of the following curve segment.
//!
//! Group rotation (`group_data angle`, always equal to `skew`) is not documented; compared
//! with the SVG sources shipped next to real files: at 0° and 90° the points are already
//! stored as shown, at 180° the drawing is mirrored vertically. Other angles are drawn
//! unrotated. Shape-level slant/angle/flip were 0/false in all known files.
//! Rendered to SVG, then through the SVG preview.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result};
use quick_xml::events::{BytesStart, Event};
use serde_json::{Value, json};

use super::{FileHandler, HandlerOutput, PreviewData};

pub struct ScutHandler;

#[derive(Debug, Default)]
struct Shape {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    emw: f64,
    emh: f64,
    /// Group rotated by 180°: stored upside down (see module docs).
    flip_y: bool,
    paths: Vec<Vec<(f64, f64, bool)>>,
}

#[derive(Debug, Default)]
pub struct ScutInfo {
    pub version: Option<String>,
    pub mat: Option<(f64, f64)>,
    shapes: Vec<Shape>,
}

fn attr(e: &BytesStart, key: &[u8]) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.local_name().as_ref() == key)
        .and_then(|a| a.unescape_value().ok().map(|v| v.to_string()))
}

fn num(e: &BytesStart, key: &[u8]) -> Option<f64> {
    attr(e, key).and_then(|v| v.trim().parse().ok())
}

pub fn parse(xml: &[u8]) -> Result<ScutInfo> {
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut info = ScutInfo::default();
    let mut buf = Vec::new();
    let mut seen_root = false;
    let mut shape: Option<Shape> = None;
    let mut group_flip = false;
    let mut group_pos = (0.0, 0.0);
    loop {
        let ev = match reader.read_event_into(&mut buf) {
            Ok(ev) => ev,
            // Whatever was read so far is still drawn.
            Err(e) if seen_root => {
                tracing::debug!("scut: stopping at invalid XML: {e}");
                break;
            }
            Err(e) => return Err(e).context("invalid Sure Cuts A Lot XML"),
        };
        match &ev {
            Event::Start(e) | Event::Empty(e) => {
                let name = e.local_name();
                match name.as_ref() {
                    b"sure_cuts_alot" => {
                        seen_root = true;
                        info.version = match (attr(e, b"version_major"), attr(e, b"version_minor"))
                        {
                            (Some(a), Some(b)) => Some(format!("{a}.{b}")),
                            _ => None,
                        };
                    }
                    b"group_data" => {
                        group_flip = num(e, b"angle").is_some_and(|a| (a - 180.0).abs() < 0.5);
                        group_pos = (num(e, b"x").unwrap_or(0.0), num(e, b"y").unwrap_or(0.0));
                    }
                    b"cricut_data" => {
                        info.mat = num(e, b"mat_size_x").zip(num(e, b"mat_size_y"));
                    }
                    n if n.starts_with(b"shape_") => {
                        shape = Some(Shape {
                            x: group_pos.0 + num(e, b"x").unwrap_or(0.0),
                            y: group_pos.1 + num(e, b"y").unwrap_or(0.0),
                            w: num(e, b"w").unwrap_or(0.0),
                            h: num(e, b"h").unwrap_or(0.0),
                            flip_y: group_flip,
                            ..Default::default()
                        });
                    }
                    b"outlines" => {
                        if let Some(s) = shape.as_mut() {
                            s.emw = num(e, b"emw").unwrap_or(0.0);
                            s.emh = num(e, b"emh").unwrap_or(0.0);
                        }
                    }
                    b"path" => {
                        if let Some(s) = shape.as_mut() {
                            s.paths.push(Vec::new());
                        }
                    }
                    b"pt" => {
                        if let (Some(s), Some(x), Some(y)) =
                            (shape.as_mut(), num(e, b"x"), num(e, b"y"))
                            && let Some(p) = s.paths.last_mut()
                        {
                            let control = attr(e, b"t").as_deref() == Some("co");
                            p.push((x, y, control));
                        }
                    }
                    _ => {}
                }
            }
            Event::End(e) if e.local_name().as_ref().starts_with(b"shape_") => {
                info.shapes.extend(shape.take());
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    anyhow::ensure!(seen_root, "not a Sure Cuts A Lot file");
    info.shapes.extend(shape.take());
    Ok(info)
}

/// Outlines as SVG in inches (mat coordinates), fitted to the drawing.
pub fn to_svg(info: &ScutInfo) -> Option<String> {
    let mut d = String::new();
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for s in &info.shapes {
        if s.emw <= 0.0 || s.emh <= 0.0 {
            continue;
        }
        let tr = |px: f64, py: f64| {
            let py = if s.flip_y { s.emh - py } else { py };
            (s.x + px / s.emw * s.w, s.y + py / s.emh * s.h)
        };
        for path in &s.paths {
            let mut controls: Vec<(f64, f64)> = Vec::new();
            for (i, &(px, py, control)) in path.iter().enumerate() {
                let (x, y) = tr(px, py);
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
                if control {
                    controls.push((x, y));
                    continue;
                }
                let _ = match (i, controls.as_slice()) {
                    (0, _) => write!(d, "M{x:.4} {y:.4}"),
                    (_, [c1, c2, ..]) => {
                        write!(
                            d,
                            "C{:.4} {:.4} {:.4} {:.4} {x:.4} {y:.4}",
                            c1.0, c1.1, c2.0, c2.1
                        )
                    }
                    (_, [c]) => write!(d, "Q{:.4} {:.4} {x:.4} {y:.4}", c.0, c.1),
                    _ => write!(d, "L{x:.4} {y:.4}"),
                };
                controls.clear();
            }
            if !path.is_empty() {
                d.push('Z');
            }
        }
    }
    if d.is_empty() || x1 <= x0 || y1 <= y0 {
        return None;
    }
    let size = (x1 - x0).max(y1 - y0);
    let pad = size * 0.03;
    // Thick enough to stay visible when the preview is scaled down to a grid card.
    let stroke = size / 300.0;
    Some(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{} {} {} {}"><path d="{d}" fill="none" stroke="#1f2430" stroke-width="{stroke}" stroke-linejoin="round"/></svg>"##,
        x0 - pad,
        y0 - pad,
        x1 - x0 + 2.0 * pad,
        y1 - y0 + 2.0 * pad
    ))
}

fn metadata(i: &ScutInfo) -> Value {
    let paths: usize = i.shapes.iter().map(|s| s.paths.len()).sum();
    let bounds = i.shapes.iter().filter(|s| s.w > 0.0 && s.h > 0.0).fold(
        None::<(f64, f64, f64, f64)>,
        |acc, s| {
            let b = (s.x, s.y, s.x + s.w, s.y + s.h);
            Some(match acc {
                None => b,
                Some(a) => (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)),
            })
        },
    );
    json!({
        "version": i.version,
        "mat": i.mat.map(|(w, h)| format!("{w} × {h} in")),
        // Inches → mm, like the other handlers report sizes.
        "width_mm": bounds.map(|b| ((b.2 - b.0) * 25.4 * 10.0).round() / 10.0),
        "height_mm": bounds.map(|b| ((b.3 - b.1) * 25.4 * 10.0).round() / 10.0),
        "shapes": i.shapes.len(),
        "paths": paths,
    })
}

fn load(file: &Path) -> Result<ScutInfo> {
    parse(&std::fs::read(file)?)
}

fn render(i: &ScutInfo) -> Result<Option<Vec<u8>>> {
    match to_svg(i) {
        Some(svg) => super::svg::render_document(svg.as_bytes(), false).map(Some),
        None => Ok(None),
    }
}

impl FileHandler for ScutHandler {
    fn file_types(&self) -> &[&'static str] {
        &["scut"]
    }

    fn extract_metadata(&self, file: &Path) -> Result<Value> {
        Ok(metadata(&load(file)?))
    }

    fn extract_search_text(&self, _file: &Path) -> Result<String> {
        Ok(String::new())
    }

    fn generate_preview(&self, file: &Path) -> Result<Option<Vec<u8>>> {
        render(&load(file)?)
    }

    fn process(&self, file: &Path) -> HandlerOutput {
        let info = match load(file) {
            Ok(i) => i,
            Err(e) => return HandlerOutput::error(e),
        };
        HandlerOutput {
            metadata: metadata(&info),
            search_text: String::new(),
            preview: match render(&info) {
                Ok(Some(png)) => PreviewData::Image(png),
                Ok(None) => PreviewData::None("no_preview".into()),
                Err(e) => PreviewData::Error(format!("{e:#}")),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<xml version="1.0">
<sure_cuts_alot version_major="1" version_minor="16">
<cricut_data mat_size_x="24" mat_size_y="12" >
<group_data total_obj="1" x="1" y="1" w="2" h="1" >
<shape_svg x="0" y="0" w="2" h="1" angle="0" flip="false" >
<outlines emw="200" emh="100" >
<path t="u" >
<pt x="0" y="0" t="c" />
<pt x="200" y="0" t="l" />
<pt x="200" y="50" t="co" />
<pt x="150" y="100" t="co" />
<pt x="100" y="100" t="c" />
</path>
</outlines>
</shape_svg>
</group_data>
</cricut_data>
</sure_cuts_alot>
</xml>"#;

    #[test]
    fn parses_shapes_and_draws_curves() {
        let info = parse(SAMPLE.as_bytes()).unwrap();
        assert_eq!(info.version.as_deref(), Some("1.16"));
        assert_eq!(info.mat, Some((24.0, 12.0)));
        let svg = to_svg(&info).unwrap();
        // Group offset (1, 1), em box scaled to 2 × 1 in, lines and cubics.
        assert!(
            svg.contains("M1.0000 1.0000L3.0000 1.0000C3.0000 1.5000 2.5000 2.0000 2.0000 2.0000Z"),
            "{svg}"
        );
        let m = metadata(&info);
        assert_eq!(m["width_mm"], 50.8);
        assert_eq!(m["paths"], 1);
    }

    #[test]
    fn group_rotated_by_180_is_mirrored_vertically() {
        let xml = SAMPLE.replace(
            "total_obj=\"1\"",
            "total_obj=\"1\" angle=\"180\" skew=\"180\"",
        );
        let svg = to_svg(&parse(xml.as_bytes()).unwrap()).unwrap();
        assert!(svg.contains("M1.0000 2.0000L3.0000 2.0000"), "{svg}");
    }

    #[test]
    fn renders_a_preview() {
        let png = render(&parse(SAMPLE.as_bytes()).unwrap()).unwrap().unwrap();
        assert!(image::load_from_memory(&png).is_ok());
    }

    #[test]
    fn rejects_other_xml() {
        assert!(parse(b"<svg/>").is_err());
    }
}
