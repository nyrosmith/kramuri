//! Cropping technical thumbnails to their content, so the part fills the preview and sits
//! in the middle. CAD/slicer/laser thumbnails often show a small part on a large, plain or
//! gradient background (FreeCAD: vertical gradient). Photos are never trimmed.

use image::{Rgba, RgbaImage};

/// Max per-channel difference to count as background.
const TOLERANCE: i32 = 24;
/// Share of edge pixels that must match the background model.
const EDGE_MATCH: f64 = 0.85;
/// Margin around the content, relative to its larger side.
const MARGIN: f64 = 0.06;

fn avg(pixels: impl Iterator<Item = Rgba<u8>>) -> [f64; 4] {
    let mut sum = [0f64; 4];
    let mut n = 0f64;
    for p in pixels {
        for (s, c) in sum.iter_mut().zip(p.0) {
            *s += f64::from(c);
        }
        n += 1.0;
    }
    sum.map(|s| s / n.max(1.0))
}

/// Background as a vertical gradient between the average top and bottom row.
struct Background {
    top: [f64; 4],
    bottom: [f64; 4],
    height: f64,
    transparent: bool,
}

impl Background {
    fn at(&self, y: u32) -> [f64; 4] {
        let t = if self.height > 1.0 {
            f64::from(y) / (self.height - 1.0)
        } else {
            0.0
        };
        std::array::from_fn(|i| self.top[i] + (self.bottom[i] - self.top[i]) * t)
    }

    fn is_background(&self, p: &Rgba<u8>, y: u32) -> bool {
        if p.0[3] < 16 {
            return true;
        }
        if self.transparent {
            return false;
        }
        let bg = self.at(y);
        (0..3).all(|i| (f64::from(p.0[i]) - bg[i]).abs() <= f64::from(TOLERANCE))
    }
}

fn background(img: &RgbaImage) -> Option<Background> {
    let (w, h) = img.dimensions();
    if w < 8 || h < 8 {
        return None;
    }
    let corners = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)];
    let transparent = corners
        .iter()
        .filter(|(x, y)| img.get_pixel(*x, *y).0[3] < 16)
        .count()
        >= 3;
    let bg = Background {
        top: avg((0..w).map(|x| *img.get_pixel(x, 0))),
        bottom: avg((0..w).map(|x| *img.get_pixel(x, h - 1))),
        height: f64::from(h),
        transparent,
    };
    // The whole border must look like background, otherwise (photo, content touching the
    // edges) nothing is trimmed.
    let border = (0..w)
        .flat_map(|x| [(x, 0), (x, h - 1)])
        .chain((0..h).flat_map(|y| [(0, y), (w - 1, y)]));
    let (mut total, mut matching) = (0usize, 0usize);
    for (x, y) in border {
        total += 1;
        if bg.is_background(img.get_pixel(x, y), y) {
            matching += 1;
        }
    }
    (matching as f64 / total as f64 >= EDGE_MATCH).then_some(bg)
}

/// Bounding box `(x0, y0, x1, y1)` (exclusive end) of the content, ignoring single noisy
/// pixels (a row/column counts once it has a few content pixels).
pub fn content_box(img: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let bg = background(img)?;
    let (w, h) = img.dimensions();
    let mut cols = vec![0u32; w as usize];
    let mut rows = vec![0u32; h as usize];
    for (x, y, p) in img.enumerate_pixels() {
        if !bg.is_background(p, y) {
            cols[x as usize] += 1;
            rows[y as usize] += 1;
        }
    }
    let min_col = (h / 200).max(1);
    let min_row = (w / 200).max(1);
    let x0 = cols.iter().position(|&c| c >= min_col)? as u32;
    let x1 = cols.iter().rposition(|&c| c >= min_col)? as u32 + 1;
    let y0 = rows.iter().position(|&c| c >= min_row)? as u32;
    let y1 = rows.iter().rposition(|&c| c >= min_row)? as u32 + 1;
    Some((x0, y0, x1, y1))
}

/// Crops to the content plus a margin. Returns the image unchanged when there is no clear
/// background or the content already fills it.
pub fn trim(img: RgbaImage) -> RgbaImage {
    let Some((x0, y0, x1, y1)) = content_box(&img) else {
        return img;
    };
    let (w, h) = img.dimensions();
    let (cw, ch) = (x1 - x0, y1 - y0);
    if cw >= w * 92 / 100 && ch >= h * 92 / 100 {
        return img;
    }
    let margin = (f64::from(cw.max(ch)) * MARGIN).round() as u32;
    let (x0, y0) = (x0.saturating_sub(margin), y0.saturating_sub(margin));
    let (x1, y1) = ((x1 + margin).min(w), (y1 + margin).min(h));
    image::imageops::crop_imm(&img, x0, y0, x1 - x0, y1 - y0).to_image()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient_with_square(w: u32, h: u32, sq: (u32, u32, u32)) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            let (sx, sy, s) = sq;
            if x >= sx && x < sx + s && y >= sy && y < sy + s {
                Rgba([200, 60, 60, 255])
            } else {
                let v = 30 + (y * 40 / h) as u8;
                Rgba([v, v + 3, v + 8, 255])
            }
        })
    }

    #[test]
    fn crops_part_on_gradient() {
        let img = gradient_with_square(256, 256, (150, 30, 60));
        let out = trim(img);
        // 60 px content + 2 × 4 px margin (6 % of 60, rounded)
        assert_eq!(out.dimensions(), (68, 68));
    }

    #[test]
    fn crops_transparent_background() {
        let mut img = RgbaImage::from_pixel(400, 200, Rgba([0, 0, 0, 0]));
        for x in 10..40 {
            for y in 150..190 {
                img.put_pixel(x, y, Rgba([255, 0, 255, 255]));
            }
        }
        let out = trim(img);
        assert_eq!(out.dimensions(), (30 + 2 * 2, 40 + 2 * 2));
    }

    #[test]
    fn leaves_photos_alone() {
        // Content touching the borders (like a photo): unchanged.
        let img = RgbaImage::from_fn(100, 80, |x, y| {
            Rgba([(x * 2) as u8, (y * 3) as u8, 90, 255])
        });
        assert_eq!(trim(img).dimensions(), (100, 80));
    }
}
