//! DXF (ASCII). Geometry is converted to an SVG and rendered with resvg, so laser/CNC
//! drawings get a real preview. Supported entities: LINE, CIRCLE, ARC, LWPOLYLINE,
//! POLYLINE/VERTEX (with bulges), ELLIPSE, SPLINE (drawn through control or fit points —
//! an approximation), POINT is ignored, INSERT of blocks (position, scale, rotation;
//! nested up to a limit). TEXT/MTEXT become search text but are not drawn.
//! Binary DXF is not supported.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::PI;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use super::{FileHandler, HandlerOutput, PreviewData};

pub struct DxfHandler;

type Pt = (f64, f64);

/// A drawable primitive in drawing coordinates.
#[derive(Debug, Clone)]
enum Prim {
    /// Polyline (optionally closed).
    Poly(Vec<Pt>, bool),
    Circle(Pt, f64),
}

#[derive(Debug, Clone, Copy)]
struct Xf {
    // x' = a*x + b*y + e ; y' = c*x + d*y + f
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
}

impl Xf {
    const ID: Xf = Xf {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };
    fn apply(&self, (x, y): Pt) -> Pt {
        (
            self.a * x + self.b * y + self.e,
            self.c * x + self.d * y + self.f,
        )
    }
    fn then(&self, outer: &Xf) -> Xf {
        Xf {
            a: outer.a * self.a + outer.b * self.c,
            b: outer.a * self.b + outer.b * self.d,
            c: outer.c * self.a + outer.d * self.c,
            d: outer.c * self.b + outer.d * self.d,
            e: outer.a * self.e + outer.b * self.f + outer.e,
            f: outer.c * self.e + outer.d * self.f + outer.f,
        }
    }
    fn scale(&self) -> f64 {
        ((self.a * self.d - self.b * self.c).abs()).sqrt()
    }
}

#[derive(Debug, Default)]
pub struct DxfInfo {
    pub version: Option<String>,
    pub units: Option<&'static str>,
    pub layers: BTreeSet<String>,
    pub entities: BTreeMap<String, u64>,
    pub texts: Vec<String>,
    /// Bounding box of the drawn geometry (min, max).
    pub bounds: Option<(Pt, Pt)>,
    prims: Vec<Prim>,
}

/// One entity: type plus its group code/value pairs.
struct Entity {
    kind: String,
    codes: Vec<(i32, String)>,
}

impl Entity {
    fn get(&self, code: i32) -> Option<&str> {
        self.codes
            .iter()
            .find(|(c, _)| *c == code)
            .map(|(_, v)| v.as_str())
    }
    fn num(&self, code: i32) -> Option<f64> {
        self.get(code).and_then(|v| v.trim().parse().ok())
    }
    fn all(&self, code: i32) -> impl Iterator<Item = &str> {
        self.codes
            .iter()
            .filter(move |(c, _)| *c == code)
            .map(|(_, v)| v.as_str())
    }
}

fn pairs(text: &str) -> Result<Vec<(i32, String)>> {
    let mut lines = text.lines();
    let mut out = Vec::new();
    while let Some(code) = lines.next() {
        let code = code.trim();
        if code.is_empty() {
            continue;
        }
        let Ok(code) = code.parse::<i32>() else {
            bail!("not an ASCII DXF (group code expected, got {code:?})");
        };
        let value = lines
            .next()
            .unwrap_or("")
            .trim_end_matches('\r')
            .to_string();
        out.push((code, value));
    }
    Ok(out)
}

const BINARY_SENTINEL: &[u8] = b"AutoCAD Binary DXF\r\n\x1a\0";

#[derive(Clone, Copy)]
enum ValueKind {
    Str,
    F64,
    I16,
    I32,
    I64,
    Bool,
    Bin,
}

/// Value type of a group code in binary DXF (AutoCAD DXF reference, "group code value
/// types").
fn value_kind(code: i32) -> Option<ValueKind> {
    use ValueKind::*;
    Some(match code {
        0..=9
        | 100..=109
        | 300..=309
        | 320..=369
        | 390..=399
        | 410..=419
        | 430..=439
        | 470..=481
        | 999
        | 1000..=1003
        | 1005..=1009 => Str,
        10..=59 | 110..=149 | 210..=239 | 460..=469 | 1010..=1059 => F64,
        60..=79 | 170..=179 | 270..=289 | 370..=389 | 400..=409 | 1060..=1070 => I16,
        90..=99 | 420..=429 | 440..=459 | 1071 => I32,
        160..=169 => I64,
        290..=299 => Bool,
        310..=319 | 1004 => Bin,
        _ => return None,
    })
}

/// Group code/value pairs of a binary DXF (after the sentinel), as the ASCII reader
/// would produce them. Group codes are 2 bytes (R13+) or 1 byte with 255 as escape
/// (R12); told apart by the first pair, which is always `0 SECTION`.
fn binary_pairs(data: &[u8]) -> Result<Vec<(i32, String)>> {
    let two_byte = data.get(1) == Some(&0);
    let mut out = Vec::new();
    let mut p = 0usize;
    let take = |p: &mut usize, n: usize| -> Result<&[u8]> {
        let s = data
            .get(*p..*p + n)
            .context("binary DXF ends unexpectedly")?;
        *p += n;
        Ok(s)
    };
    while p < data.len() {
        let code = if two_byte {
            i32::from(i16::from_le_bytes(take(&mut p, 2)?.try_into()?))
        } else {
            match take(&mut p, 1)?[0] {
                255 => i32::from(i16::from_le_bytes(take(&mut p, 2)?.try_into()?)),
                c => i32::from(c),
            }
        };
        let kind = value_kind(code).with_context(|| format!("unknown group code {code}"))?;
        let value = match kind {
            ValueKind::Str => {
                let end = data[p..]
                    .iter()
                    .position(|&b| b == 0)
                    .context("unterminated string")?;
                let s = String::from_utf8_lossy(&data[p..p + end]).into_owned();
                p += end + 1;
                s
            }
            ValueKind::F64 => f64::from_le_bytes(take(&mut p, 8)?.try_into()?).to_string(),
            ValueKind::I16 => i16::from_le_bytes(take(&mut p, 2)?.try_into()?).to_string(),
            ValueKind::I32 => i32::from_le_bytes(take(&mut p, 4)?.try_into()?).to_string(),
            ValueKind::I64 => i64::from_le_bytes(take(&mut p, 8)?.try_into()?).to_string(),
            ValueKind::Bool => take(&mut p, 1)?[0].to_string(),
            ValueKind::Bin => {
                let n = usize::from(take(&mut p, 1)?[0]);
                take(&mut p, n)?
                    .iter()
                    .map(|b| format!("{b:02X}"))
                    .collect()
            }
        };
        let eof = code == 0 && value == "EOF";
        out.push((code, value));
        if eof {
            break;
        }
    }
    Ok(out)
}

fn units(code: i64) -> Option<&'static str> {
    Some(match code {
        1 => "in",
        2 => "ft",
        4 => "mm",
        5 => "cm",
        6 => "m",
        _ => return None,
    })
}

/// Splits a section's pairs into entities (each starting at group code 0).
fn entities(section: &[(i32, String)]) -> Vec<Entity> {
    let mut out: Vec<Entity> = Vec::new();
    for (c, v) in section {
        if *c == 0 {
            out.push(Entity {
                kind: v.trim().to_string(),
                codes: Vec::new(),
            });
        } else if let Some(e) = out.last_mut() {
            e.codes.push((*c, v.clone()));
        }
    }
    out
}

fn arc_points(center: Pt, r: f64, start: f64, mut end: f64) -> Vec<Pt> {
    if end <= start {
        end += 2.0 * PI;
    }
    let steps = (((end - start) / (PI / 36.0)).ceil() as usize).clamp(2, 144);
    (0..=steps)
        .map(|i| {
            let a = start + (end - start) * i as f64 / steps as f64;
            (center.0 + r * a.cos(), center.1 + r * a.sin())
        })
        .collect()
}

/// Points of a polyline with bulges (bulge = tan(angle/4) of the arc to the next vertex).
fn bulge_poly(verts: &[(Pt, f64)], closed: bool) -> Vec<Pt> {
    let mut out = Vec::new();
    let n = verts.len();
    for i in 0..n {
        let (p, bulge) = verts[i];
        out.push(p);
        if i + 1 == n && !closed {
            break;
        }
        let q = verts[(i + 1) % n].0;
        if bulge.abs() > 1e-9 {
            let angle = 4.0 * bulge.atan();
            let chord = ((q.0 - p.0).powi(2) + (q.1 - p.1).powi(2)).sqrt();
            if chord > 0.0 {
                let r = chord / (2.0 * (angle / 2.0).sin());
                let mid = ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
                let h = r * (angle / 2.0).cos();
                // Center lies perpendicular to the chord.
                let (dx, dy) = ((q.0 - p.0) / chord, (q.1 - p.1) / chord);
                let c = (mid.0 - dy * h, mid.1 + dx * h);
                let a0 = (p.1 - c.1).atan2(p.0 - c.0);
                let steps = ((angle.abs() / (PI / 36.0)).ceil() as usize).clamp(2, 72);
                for k in 1..steps {
                    let a = a0 + angle * k as f64 / steps as f64;
                    out.push((c.0 + r.abs() * a.cos(), c.1 + r.abs() * a.sin()));
                }
            }
        }
    }
    out
}

struct Ctx<'a> {
    blocks: &'a HashMap<String, Vec<Entity>>,
    info: &'a mut DxfInfo,
}

const MAX_PRIMS: usize = 200_000;

fn collect(ctx: &mut Ctx, ents: &[Entity], xf: Xf, depth: usize) {
    let mut i = 0;
    while i < ents.len() {
        let e = &ents[i];
        i += 1;
        if ctx.info.prims.len() >= MAX_PRIMS {
            return;
        }
        if depth == 0 {
            *ctx.info.entities.entry(e.kind.clone()).or_default() += 1;
            if let Some(l) = e.get(8) {
                ctx.info.layers.insert(l.trim().to_string());
            }
        }
        let p = |xc: i32, yc: i32| (e.num(xc).unwrap_or(0.0), e.num(yc).unwrap_or(0.0));
        let push = |ctx: &mut Ctx, pts: Vec<Pt>, closed: bool| {
            if pts.len() >= 2 {
                ctx.info.prims.push(Prim::Poly(
                    pts.into_iter().map(|q| xf.apply(q)).collect(),
                    closed,
                ));
            }
        };
        match e.kind.as_str() {
            "LINE" => push(ctx, vec![p(10, 20), p(11, 21)], false),
            "CIRCLE" => {
                let r = e.num(40).unwrap_or(0.0);
                if xf.b.abs() < 1e-12 && xf.c.abs() < 1e-12 && (xf.a - xf.d).abs() < 1e-12 {
                    ctx.info
                        .prims
                        .push(Prim::Circle(xf.apply(p(10, 20)), r * xf.scale()));
                } else {
                    push(ctx, arc_points(p(10, 20), r, 0.0, 2.0 * PI), true);
                }
            }
            "ARC" => {
                let (s, en) = (
                    e.num(50).unwrap_or(0.0).to_radians(),
                    e.num(51).unwrap_or(360.0).to_radians(),
                );
                push(
                    ctx,
                    arc_points(p(10, 20), e.num(40).unwrap_or(0.0), s, en),
                    false,
                );
            }
            "LWPOLYLINE" => {
                let mut verts: Vec<(Pt, f64)> = Vec::new();
                let mut x = None;
                for (c, v) in &e.codes {
                    let n: f64 = v.trim().parse().unwrap_or(0.0);
                    match c {
                        10 => x = Some(n),
                        20 => {
                            if let Some(x) = x.take() {
                                verts.push(((x, n), 0.0));
                            }
                        }
                        42 => {
                            if let Some(last) = verts.last_mut() {
                                last.1 = n;
                            }
                        }
                        _ => {}
                    }
                }
                let closed = e.num(70).is_some_and(|f| (f as i64) & 1 == 1);
                push(ctx, bulge_poly(&verts, closed), closed);
            }
            "POLYLINE" => {
                let closed = e.num(70).is_some_and(|f| (f as i64) & 1 == 1);
                let mut verts = Vec::new();
                while i < ents.len() && ents[i].kind == "VERTEX" {
                    let v = &ents[i];
                    verts.push((
                        (v.num(10).unwrap_or(0.0), v.num(20).unwrap_or(0.0)),
                        v.num(42).unwrap_or(0.0),
                    ));
                    i += 1;
                }
                if i < ents.len() && ents[i].kind == "SEQEND" {
                    i += 1;
                }
                push(ctx, bulge_poly(&verts, closed), closed);
            }
            "ELLIPSE" => {
                let c = p(10, 20);
                let major = p(11, 21);
                let ratio = e.num(40).unwrap_or(1.0);
                let (t0, mut t1) = (e.num(41).unwrap_or(0.0), e.num(42).unwrap_or(2.0 * PI));
                if t1 <= t0 {
                    t1 += 2.0 * PI;
                }
                let minor = (-major.1 * ratio, major.0 * ratio);
                let steps = 72;
                let pts = (0..=steps)
                    .map(|k| {
                        let t = t0 + (t1 - t0) * k as f64 / steps as f64;
                        (
                            c.0 + major.0 * t.cos() + minor.0 * t.sin(),
                            c.1 + major.1 * t.cos() + minor.1 * t.sin(),
                        )
                    })
                    .collect();
                push(ctx, pts, false);
            }
            "SPLINE" => {
                let xs: Vec<f64> = e.all(11).filter_map(|v| v.trim().parse().ok()).collect();
                let (xs, ys): (Vec<f64>, Vec<f64>) = if xs.len() >= 2 {
                    (
                        xs,
                        e.all(21).filter_map(|v| v.trim().parse().ok()).collect(),
                    )
                } else {
                    (
                        e.all(10).filter_map(|v| v.trim().parse().ok()).collect(),
                        e.all(20).filter_map(|v| v.trim().parse().ok()).collect(),
                    )
                };
                let closed = e.num(70).is_some_and(|f| (f as i64) & 1 == 1);
                push(ctx, xs.into_iter().zip(ys).collect(), closed);
            }
            "TEXT" | "MTEXT" => {
                if depth == 0 && ctx.info.texts.len() < 200 {
                    let mut t: String = e.all(3).collect::<Vec<_>>().join("");
                    t.push_str(e.get(1).unwrap_or(""));
                    let t = clean_mtext(&t);
                    if !t.is_empty() {
                        ctx.info.texts.push(t);
                    }
                }
            }
            "INSERT" if depth < 8 => {
                let Some(block) = e.get(2).and_then(|n| ctx.blocks.get(n.trim())) else {
                    continue;
                };
                let (sx, sy) = (e.num(41).unwrap_or(1.0), e.num(42).unwrap_or(1.0));
                let rot = e.num(50).unwrap_or(0.0).to_radians();
                let (cos, sin) = (rot.cos(), rot.sin());
                let at = p(10, 20);
                let local = Xf {
                    a: cos * sx,
                    b: -sin * sy,
                    c: sin * sx,
                    d: cos * sy,
                    e: at.0,
                    f: at.1,
                };
                let inner = local.then(&xf);
                collect(ctx, block, inner, depth + 1);
            }
            _ => {}
        }
    }
}

/// Removes MTEXT formatting codes (`\P`, `{\fArial;…}`, …) for search text.
fn clean_mtext(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('P') | Some('n') => out.push(' '),
                Some('\\') => out.push('\\'),
                Some(_) => {
                    // Formatting code up to ';' (e.g. \fArial|b0;) or a single letter.
                    while let Some(&n) = chars.peek() {
                        chars.next();
                        if n == ';' {
                            break;
                        }
                    }
                }
                None => {}
            },
            '{' | '}' => {}
            c => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn parse(text: &str) -> Result<DxfInfo> {
    parse_pairs(pairs(text)?)
}

/// ASCII or binary DXF.
pub fn parse_bytes(bytes: &[u8]) -> Result<DxfInfo> {
    match bytes.strip_prefix(BINARY_SENTINEL) {
        Some(rest) => parse_pairs(binary_pairs(rest)?),
        None => parse(&String::from_utf8_lossy(bytes)),
    }
}

fn parse_pairs(all: Vec<(i32, String)>) -> Result<DxfInfo> {
    let mut info = DxfInfo::default();
    // Sections
    let mut sections: HashMap<String, Vec<(i32, String)>> = HashMap::new();
    let mut i = 0;
    while i < all.len() {
        if all[i] == (0, "SECTION".into()) && i + 1 < all.len() && all[i + 1].0 == 2 {
            let name = all[i + 1].1.trim().to_string();
            let start = i + 2;
            let mut end = start;
            while end < all.len() && !(all[end].0 == 0 && all[end].1.trim() == "ENDSEC") {
                end += 1;
            }
            sections.insert(name, all[start..end].to_vec());
            i = end;
        }
        i += 1;
    }
    anyhow::ensure!(sections.contains_key("ENTITIES"), "no ENTITIES section");
    if let Some(h) = sections.get("HEADER") {
        for w in h.windows(2) {
            if w[0].0 != 9 {
                continue;
            }
            match w[0].1.trim() {
                "$ACADVER" => info.version = Some(w[1].1.trim().to_string()),
                "$INSUNITS" => info.units = w[1].1.trim().parse().ok().and_then(units),
                _ => {}
            }
        }
    }
    let mut blocks: HashMap<String, Vec<Entity>> = HashMap::new();
    if let Some(b) = sections.get("BLOCKS") {
        let ents = entities(b);
        let mut current: Option<(String, Vec<Entity>)> = None;
        for e in ents {
            match e.kind.as_str() {
                "BLOCK" => current = Some((e.get(2).unwrap_or("").trim().to_string(), Vec::new())),
                "ENDBLK" => {
                    if let Some((n, v)) = current.take() {
                        blocks.insert(n, v);
                    }
                }
                _ => {
                    if let Some((_, v)) = current.as_mut() {
                        v.push(e);
                    }
                }
            }
        }
    }
    let ents = entities(&sections["ENTITIES"]);
    let mut ctx = Ctx {
        blocks: &blocks,
        info: &mut info,
    };
    collect(&mut ctx, &ents, Xf::ID, 0);

    let mut min = (f64::INFINITY, f64::INFINITY);
    let mut max = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut grow = |(x, y): Pt| {
        if x.is_finite() && y.is_finite() {
            min = (min.0.min(x), min.1.min(y));
            max = (max.0.max(x), max.1.max(y));
        }
    };
    for p in &info.prims {
        match p {
            Prim::Poly(pts, _) => pts.iter().for_each(|q| grow(*q)),
            Prim::Circle(c, r) => {
                grow((c.0 - r, c.1 - r));
                grow((c.0 + r, c.1 + r));
            }
        }
    }
    if min.0.is_finite() {
        info.bounds = Some((min, max));
    }
    Ok(info)
}

/// SVG of the drawing (y flipped: DXF y points up), fitted to its bounds. The stroke is a
/// mid-tone that reads on the light and the dark preview background.
pub fn to_svg(info: &DxfInfo) -> Option<String> {
    let ((x0, y0), (x1, y1)) = info.bounds?;
    let (w, h) = ((x1 - x0).max(1e-6), (y1 - y0).max(1e-6));
    let pad = w.max(h) * 0.03;
    // Thick enough to stay visible when the preview is scaled down to a grid card.
    let stroke = w.max(h) / 200.0;
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{} {} {} {}"><g fill="none" stroke="#c8732e" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round">"##,
        x0 - pad,
        -y1 - pad,
        w + 2.0 * pad,
        h + 2.0 * pad
    );
    for p in &info.prims {
        match p {
            Prim::Poly(pts, closed) => {
                let mut d = String::new();
                for (k, (x, y)) in pts.iter().enumerate() {
                    let _ = write!(d, "{}{:.4} {:.4}", if k == 0 { "M" } else { " L" }, x, -y);
                }
                if *closed {
                    d.push_str(" Z");
                }
                let _ = write!(svg, r#"<path d="{d}"/>"#);
            }
            Prim::Circle((cx, cy), r) => {
                let _ = write!(svg, r#"<circle cx="{cx:.4}" cy="{:.4}" r="{r:.4}"/>"#, -cy);
            }
        }
    }
    svg.push_str("</g></svg>");
    Some(svg)
}

fn metadata(i: &DxfInfo) -> Value {
    let size = i.bounds.map(|((x0, y0), (x1, y1))| {
        json!({ "x": ((x1 - x0) * 100.0).round() / 100.0, "y": ((y1 - y0) * 100.0).round() / 100.0 })
    });
    json!({
        "version": i.version,
        "units": i.units,
        "size": size,
        "layers": i.layers,
        "entities": i.entities,
        "texts": i.texts,
    })
}

fn search_text(i: &DxfInfo) -> String {
    let mut parts: Vec<&str> = i.texts.iter().map(String::as_str).collect();
    parts.extend(i.layers.iter().map(String::as_str).filter(|l| *l != "0"));
    parts.join(" ")
}

fn load(file: &Path) -> Result<DxfInfo> {
    parse_bytes(&std::fs::read(file)?)
}

impl FileHandler for DxfHandler {
    fn file_types(&self) -> &[&'static str] {
        &["dxf"]
    }

    fn extract_metadata(&self, file: &Path) -> Result<Value> {
        Ok(metadata(&load(file)?))
    }

    fn extract_search_text(&self, file: &Path) -> Result<String> {
        Ok(search_text(&load(file)?))
    }

    fn generate_preview(&self, file: &Path) -> Result<Option<Vec<u8>>> {
        let info = load(file)?;
        match to_svg(&info) {
            Some(svg) => super::svg::render(svg.as_bytes(), false).map(Some),
            None => Ok(None),
        }
    }

    fn process(&self, file: &Path) -> HandlerOutput {
        let info = match load(file) {
            Ok(i) => i,
            Err(e) => return HandlerOutput::error(e),
        };
        let preview = match to_svg(&info) {
            Some(svg) => match super::svg::render(svg.as_bytes(), false) {
                Ok(png) => PreviewData::Image(png),
                Err(e) => PreviewData::Error(format!("{e:#}")),
            },
            None => PreviewData::None("no_preview".into()),
        };
        HandlerOutput {
            metadata: metadata(&info),
            search_text: search_text(&info),
            preview,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mtext_formatting_is_removed() {
        assert_eq!(
            clean_mtext(r"{\fArial|b1;Deckel}\PBox 4\P mm"),
            "Deckel Box 4 mm"
        );
    }

    #[test]
    fn bulge_half_circle() {
        // bulge 1 = 180° arc from (0,0) to (2,0): passes through (1,±1)
        let pts = bulge_poly(&[((0.0, 0.0), 1.0), ((2.0, 0.0), 0.0)], false);
        let top = pts.iter().map(|p| p.1.abs()).fold(0.0, f64::max);
        assert!((top - 1.0).abs() < 0.01, "{top}");
    }
}
