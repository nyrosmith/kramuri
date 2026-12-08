//! Preview generation: running handlers (with timeout, optionally in a child process),
//! converting their output to the cached WebP, client-rendered previews and cover choice.

pub mod cover;
pub mod job;
pub mod queue;
pub mod trim;

use std::io::Cursor;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};

/// WebP quality for previews (lossy).
const WEBP_QUALITY: f32 = 82.0;
/// Refuse to decode images beyond this (decompression bombs).
const MAX_DECODE_DIMENSION: u32 = 16_384;
const MAX_DECODE_ALLOC: u64 = 512 * 1024 * 1024;

/// Relative cache path of a file's preview.
pub fn cache_rel_path(file_id: i64) -> String {
    format!("{:02x}/{file_id}.webp", file_id.rem_euclid(256))
}

pub fn cache_path(preview_dir: &Path, file_id: i64) -> PathBuf {
    preview_dir.join(cache_rel_path(file_id))
}

fn decode(bytes: &[u8], max_dimension: u32, format: Option<ImageFormat>) -> Result<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes));
    match format {
        Some(f) => reader.set_format(f),
        None => reader = reader.with_guessed_format()?,
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(max_dimension);
    limits.max_image_height = Some(max_dimension);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().context("unsupported image format")?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).context("decoding image")?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    Ok(img)
}

/// Light and dark background of transparent previews (icon palette).
const PAPER_LIGHT: [u8; 3] = [0xff, 0xff, 0xff];
const PAPER_DARK: [u8; 3] = [0x1f, 0x24, 0x30];

fn srgb_to_linear(c: u8) -> f64 {
    let c = f64::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(p: [u8; 3]) -> f64 {
    0.2126 * srgb_to_linear(p[0]) + 0.7152 * srgb_to_linear(p[1]) + 0.0722 * srgb_to_linear(p[2])
}

/// Transparent previews get a background that suits their content: dark line art (the
/// usual laser/cutting file) goes on white, light content on the dark icon blue. Without
/// it, dark lines vanished on the dark theme. Opaque images (photos) stay as they are.
pub fn backdrop(img: &mut image::RgbaImage) {
    if img.pixels().all(|p| p[3] == 255) {
        return;
    }
    // Alpha-weighted mean luminance of what is visible.
    let (mut sum, mut weight) = (0.0, 0.0);
    for p in img.pixels().filter(|p| p[3] > 16) {
        let a = f64::from(p[3]);
        sum += a * luminance([p[0], p[1], p[2]]);
        weight += a;
    }
    if weight == 0.0 {
        return;
    }
    let y = sum / weight;
    let contrast = |bg: [u8; 3]| {
        let b = luminance(bg);
        (y.max(b) + 0.05) / (y.min(b) + 0.05)
    };
    let bg = if contrast(PAPER_LIGHT) >= contrast(PAPER_DARK) {
        PAPER_LIGHT
    } else {
        PAPER_DARK
    };
    for p in img.pixels_mut() {
        let a = u32::from(p[3]);
        for c in 0..3 {
            p[c] = ((u32::from(p[c]) * a + u32::from(bg[c]) * (255 - a) + 127) / 255) as u8;
        }
        p[3] = 255;
    }
}

/// Sparse line art on transparency that is scaled down a lot loses its thin lines to
/// averaging. It is reduced to about the target size by keeping the most opaque pixel of
/// each block instead, so a line stays a full pixel.
fn keep_thin_lines(img: image::RgbaImage, size: u32) -> image::RgbaImage {
    let (w, h) = img.dimensions();
    let factor = w.max(h) / size.max(1);
    if factor < 2 || img.pixels().all(|p| p[3] == 255) {
        return img;
    }
    let covered = img.pixels().filter(|p| p[3] > 16).count() as u64;
    if covered * 100 > u64::from(w) * u64::from(h) * 8 {
        return img;
    }
    let block = factor;
    let (bw, bh) = (w.div_ceil(block), h.div_ceil(block));
    image::RgbaImage::from_fn(bw, bh, |bx, by| {
        let mut best = image::Rgba([0, 0, 0, 0]);
        for y in by * block..((by + 1) * block).min(h) {
            for x in bx * block..((bx + 1) * block).min(w) {
                let p = img.get_pixel(x, y);
                if p[3] > best[3] {
                    best = *p;
                }
            }
        }
        best
    })
}

fn encode_webp(img: &DynamicImage, size: u32, with_backdrop: bool) -> Result<Vec<u8>> {
    let img = if with_backdrop {
        DynamicImage::ImageRgba8(keep_thin_lines(img.to_rgba8(), size))
    } else {
        img.clone()
    };
    let img = if img.width() > size || img.height() > size {
        img.thumbnail(size, size)
    } else {
        img
    };
    let mut rgba = img.to_rgba8();
    if with_backdrop {
        backdrop(&mut rgba);
    }
    let encoded = webp::Encoder::from_rgba(&rgba, rgba.width(), rgba.height()).encode(WEBP_QUALITY);
    Ok(encoded.to_vec())
}

/// Converts any supported image (handler output) to a WebP preview of at most `size` px.
/// With `trim`, technical thumbnails are cropped to their content (never for photos).
pub fn to_webp(bytes: &[u8], size: u32, trim: bool) -> Result<Vec<u8>> {
    let img = decode(bytes, MAX_DECODE_DIMENSION, None)?;
    if trim {
        encode_webp(
            &DynamicImage::ImageRgba8(trim::trim(img.to_rgba8())),
            size,
            true,
        )
    } else {
        encode_webp(&img, size, true)
    }
}

/// Validates a browser-rendered preview (must be PNG, within dimension and size limits)
/// and re-encodes it. The upload is never stored as sent.
pub fn validate_client_preview(
    bytes: &[u8],
    max_bytes: u64,
    max_dimension: u32,
    size: u32,
) -> Result<Vec<u8>> {
    anyhow::ensure!(bytes.len() as u64 <= max_bytes, "preview too large");
    anyhow::ensure!(
        image::guess_format(bytes).ok() == Some(ImageFormat::Png),
        "preview must be a PNG image"
    );
    let img = decode(bytes, max_dimension, Some(ImageFormat::Png))?;
    // Browser renders frame the bounding sphere; trimming makes the part fill the preview.
    // They stay transparent: the model sits on the grid mat of the UI.
    encode_webp(
        &DynamicImage::ImageRgba8(trim::trim(img.to_rgba8())),
        size,
        false,
    )
}

/// Writes a preview atomically (temp file + rename) and returns its relative path.
pub fn store(preview_dir: &Path, file_id: i64, webp: &[u8]) -> Result<String> {
    let rel = cache_rel_path(file_id);
    let path = preview_dir.join(&rel);
    std::fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("webp.tmp");
    std::fs::write(&tmp, webp)?;
    std::fs::rename(&tmp, &path)?;
    Ok(rel)
}

/// Comparable form of a folder path (it need not exist).
fn dir_key(p: &Path) -> String {
    crate::library::canonicalize(p)
        .or_else(|_| std::path::absolute(p))
        .unwrap_or_else(|_| p.to_path_buf())
        .display()
        .to_string()
}

/// After the preview folder was moved (`preview_dir`): previews whose file is not in the
/// new folder are generated again (the browser re-renders its own ones). Copying the old
/// folder over keeps all of them. Runs only when the folder differs from the last start.
pub async fn follow_preview_dir(app: &crate::state::App) -> anyhow::Result<()> {
    let current = dir_key(&app.preview_dir());
    let last: Option<String> =
        sqlx::query_scalar("SELECT value FROM instance_setting WHERE key = 'preview_dir'")
            .fetch_optional(&app.db)
            .await?;
    // Before this setting existed, previews always lived in the data directory.
    let last = last.unwrap_or_else(|| dir_key(&app.cfg.data_dir.join("previews")));
    if last != current {
        tracing::info!("preview folder changed from {last} to {current}, checking previews");
        let rows: Vec<(i64, String, Option<String>)> =
            sqlx::query_as("SELECT file_id, path, origin FROM preview WHERE path IS NOT NULL")
                .fetch_all(&app.db)
                .await?;
        let dir = app.preview_dir();
        let lost = tokio::task::spawn_blocking(move || {
            rows.into_iter()
                .filter(|(_, p, _)| !dir.join(p).is_file())
                .collect::<Vec<_>>()
        })
        .await?;
        let mut tx = app.db.begin().await?;
        for (id, _, origin) in &lost {
            let sql = if origin.as_deref() == Some("client") {
                "UPDATE preview SET status = 'unsupported', reason = 'client', path = NULL, origin = NULL
                 WHERE file_id = ?"
            } else {
                "UPDATE preview SET status = 'pending', reason = NULL, path = NULL WHERE file_id = ?"
            };
            sqlx::query(sql).bind(id).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        tracing::info!("{} previews will be generated again", lost.len());
    }
    sqlx::query("INSERT OR REPLACE INTO instance_setting (key, value) VALUES ('preview_dir', ?)")
        .bind(&current)
        .execute(&app.db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod backdrop_tests {
    use super::*;

    fn line_art(color: [u8; 3]) -> image::RgbaImage {
        image::RgbaImage::from_fn(100, 100, |x, _| {
            if x == 50 {
                image::Rgba([color[0], color[1], color[2], 255])
            } else {
                image::Rgba([0, 0, 0, 0])
            }
        })
    }

    #[test]
    fn dark_lines_go_on_white_light_lines_on_dark() {
        let mut dark = line_art([20, 40, 160]);
        backdrop(&mut dark);
        assert_eq!(dark.get_pixel(0, 0).0, [255, 255, 255, 255]);
        let mut light = line_art([250, 250, 250]);
        backdrop(&mut light);
        assert_eq!(light.get_pixel(0, 0).0, [0x1f, 0x24, 0x30, 255]);
    }

    #[test]
    fn opaque_images_are_untouched() {
        let mut photo = image::RgbaImage::from_pixel(10, 10, image::Rgba([5, 5, 5, 255]));
        backdrop(&mut photo);
        assert_eq!(photo.get_pixel(0, 0).0, [5, 5, 5, 255]);
    }

    #[test]
    fn thin_lines_survive_strong_downscaling() {
        let big = image::RgbaImage::from_fn(4096, 4096, |x, _| {
            if x == 2000 {
                image::Rgba([0, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 0, 0])
            }
        });
        let webp = encode_webp(&DynamicImage::ImageRgba8(big), 256, true).unwrap();
        let img = image::load_from_memory(&webp).unwrap().to_rgba8();
        let darkest = img.pixels().map(|p| p[0]).min().unwrap();
        assert!(darkest < 128, "line lost: {darkest}");
    }
}
