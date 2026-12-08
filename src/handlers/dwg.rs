//! AutoCAD DWG. The drawing itself is a closed format; but AutoCAD stores a thumbnail of
//! the last saved view (verified against 1,403 real files, AC1018–AC1027: all but five
//! have one). The header holds its address at 0x0D; there a sentinel, then entries
//! `code (1) start (4) size (4)`: 2 = BMP without file header (DIB), 6 = PNG (2013+),
//! 3 = WMF (ignored).

use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{Value, json};

use super::{FileHandler, HandlerOutput, PreviewData};

pub struct DwgHandler;

const SENTINEL: [u8; 16] = [
    0x1F, 0x25, 0x6D, 0x07, 0xD4, 0x36, 0x28, 0x28, 0x9D, 0x57, 0xCA, 0x3F, 0x9D, 0x44, 0x10, 0x2B,
];

fn release(version: &str) -> Option<&'static str> {
    Some(match version {
        "AC1012" => "R13",
        "AC1014" => "R14",
        "AC1015" => "2000",
        "AC1018" => "2004",
        "AC1021" => "2007",
        "AC1024" => "2010",
        "AC1027" => "2013",
        "AC1032" => "2018",
        _ => return None,
    })
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

/// A DIB as a complete BMP file (adds the 14-byte file header the image decoder needs).
fn dib_to_bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let header = u32_at(dib, 0)? as usize;
    let bpp = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let compression = u32_at(dib, 16)?;
    let mut colors = u32_at(dib, 32)? as usize;
    if bpp <= 8 && colors == 0 {
        colors = 1 << bpp;
    }
    let masks = if header == 40 && compression == 3 {
        12
    } else {
        0
    };
    let offset = 14 + header + masks + colors * 4;
    let mut bmp = Vec::with_capacity(14 + dib.len());
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&((14 + dib.len()) as u32).to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&(offset as u32).to_le_bytes());
    bmp.extend_from_slice(dib);
    Some(bmp)
}

/// AutoCAD draws the thumbnail on its model space background (usually dark grey), with
/// dark line colors that are nearly invisible on it. The dominant color is made
/// transparent, so the preview gets a background that suits the lines (`preview::backdrop`).
fn clear_background(encoded: &[u8]) -> Option<Vec<u8>> {
    let mut img = image::load_from_memory(encoded).ok()?.to_rgba8();
    let mut counts: std::collections::HashMap<[u8; 3], usize> = Default::default();
    for p in img.pixels() {
        *counts.entry([p[0], p[1], p[2]]).or_default() += 1;
    }
    let (bg, n) = counts.into_iter().max_by_key(|(_, n)| *n)?;
    // Only a real background (most of the picture), never a photo-like thumbnail.
    if n * 10 < img.pixels().len() * 4 {
        return Some(encoded.to_vec());
    }
    let near = |p: &image::Rgba<u8>| (0..3).all(|c| p[c].abs_diff(bg[c]) <= 12);
    for p in img.pixels_mut() {
        if near(p) {
            p[3] = 0;
        }
    }
    // 256 px with 1 px lines: doubled pixel by pixel here, so the browser's smooth
    // upscaling of the small picture does not blur the lines away.
    let img = image::imageops::resize(
        &img,
        img.width() * 2,
        img.height() * 2,
        image::imageops::FilterType::Nearest,
    );
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// (version, thumbnail as PNG or BMP)
fn load(file: &Path) -> Result<(String, Option<Vec<u8>>)> {
    let d = std::fs::read(file)?;
    anyhow::ensure!(d.starts_with(b"AC10"), "not a DWG file");
    let version = String::from_utf8_lossy(&d[..6]).into_owned();
    let thumb = (|| {
        let at = u32_at(&d, 0x0D)? as usize;
        if d.get(at..at + 16)? != SENTINEL {
            return None;
        }
        let count = usize::from(*d.get(at + 20)?);
        let mut entries = Vec::new();
        for i in 0..count {
            let e = at + 21 + i * 9;
            entries.push((
                *d.get(e)?,
                u32_at(&d, e + 1)? as usize,
                u32_at(&d, e + 5)? as usize,
            ));
        }
        let get = |code: u8| {
            entries
                .iter()
                .find(|(c, _, size)| *c == code && *size > 0)
                .and_then(|&(_, start, size)| d.get(start..start + size))
        };
        match (get(6), get(2)) {
            (Some(png), _) => Some(png.to_vec()),
            (None, Some(dib)) => dib_to_bmp(dib),
            _ => None,
        }
    })()
    .and_then(|img| clear_background(&img));
    Ok((version, thumb))
}

fn metadata(version: &str, thumb: bool) -> Value {
    json!({
        "version": version,
        "autocad": release(version),
        "has_thumbnail": thumb,
    })
}

impl FileHandler for DwgHandler {
    fn file_types(&self) -> &[&'static str] {
        &["dwg"]
    }

    fn extract_metadata(&self, file: &Path) -> Result<Value> {
        let (v, t) = load(file)?;
        Ok(metadata(&v, t.is_some()))
    }

    fn extract_search_text(&self, _file: &Path) -> Result<String> {
        Ok(String::new())
    }

    fn generate_preview(&self, file: &Path) -> Result<Option<Vec<u8>>> {
        Ok(load(file)?.1)
    }

    fn process(&self, file: &Path) -> HandlerOutput {
        match load(file).context("reading DWG") {
            Ok((v, thumb)) => HandlerOutput {
                metadata: metadata(&v, thumb.is_some()),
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
    fn thumbnail_from_image_section() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(3, 2, image::Rgb([0, 0, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let png = png.into_inner();
        let mut d = b"AC1027".to_vec();
        d.resize(0x40, 0);
        let at = d.len();
        d[0x0D..0x11].copy_from_slice(&(at as u32).to_le_bytes());
        d.extend_from_slice(&SENTINEL);
        d.extend_from_slice(&[0; 4]); // overall size
        d.push(1); // one entry
        let start = d.len() + 9;
        d.push(6);
        d.extend_from_slice(&(start as u32).to_le_bytes());
        d.extend_from_slice(&(png.len() as u32).to_le_bytes());
        d.extend_from_slice(&png);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.dwg");
        std::fs::write(&path, &d).unwrap();
        let out = DwgHandler.process(&path);
        assert_eq!(out.metadata["autocad"], "2013");
        let PreviewData::Image(img) = out.preview else {
            panic!("no preview");
        };
        assert_eq!(image::load_from_memory(&img).unwrap().width(), 6);
    }

    #[test]
    fn autocad_background_becomes_transparent() {
        let mut img = image::RgbImage::from_pixel(10, 10, image::Rgb([33, 40, 48]));
        img.put_pixel(5, 5, image::Rgb([51, 0, 0]));
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let out = image::load_from_memory(&clear_background(png.get_ref()).unwrap())
            .unwrap()
            .to_rgba8();
        assert_eq!(out.dimensions(), (20, 20));
        assert_eq!(out.get_pixel(0, 0)[3], 0);
        assert_eq!(out.get_pixel(10, 10).0, [51, 0, 0, 255]);
    }

    #[test]
    fn dib_gets_a_file_header() {
        let mut bmp = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(2, 2, image::Rgb([9, 9, 9]))
            .write_to(&mut bmp, image::ImageFormat::Bmp)
            .unwrap();
        let dib = &bmp.get_ref()[14..];
        let rebuilt = dib_to_bmp(dib).unwrap();
        assert!(image::load_from_memory(&rebuilt).is_ok());
    }
}
