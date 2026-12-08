//! 3MF: embedded thumbnail (path taken from the package relationships), model metadata.
//! Without a thumbnail the browser renders the preview.

use std::io::{Read, Seek};
use std::path::Path;

use anyhow::{Context, Result};
use quick_xml::events::Event;
use serde_json::{Map, Value, json};

use super::util::{find_zip_name, zip_entry};
use super::{FileHandler, HandlerOutput, PreviewData};

pub struct ThreeMfHandler;

const THUMBNAIL_REL: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail";
const MODEL_REL: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel";
/// Bambu Studio / OrcaSlicer: render of the plate (the part itself). The package
/// thumbnail can be the designer's photo from MakerWorld instead.
const BAMBU_COVER_REL: &str = "http://schemas.bambulab.com/package/2021/cover-thumbnail-middle";
const MAX_THUMBNAIL: u64 = 16 * 1024 * 1024;
const MAX_MODEL_XML: u64 = 512 * 1024 * 1024;

#[derive(Debug, Default)]
pub struct Rels {
    pub thumbnail: Option<String>,
    pub plate_render: Option<String>,
    pub model: Option<String>,
}

/// Parses `_rels/.rels` (Open Packaging Conventions).
pub fn parse_rels(xml: &[u8]) -> Result<Rels> {
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut rels = Rels::default();
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf)? {
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"Relationship" => {
                let mut target = None;
                let mut kind = None;
                for a in e.attributes().flatten() {
                    let v = a.unescape_value()?.to_string();
                    match a.key.local_name().as_ref() {
                        b"Target" => target = Some(v),
                        b"Type" => kind = Some(v),
                        _ => {}
                    }
                }
                if let (Some(t), Some(k)) = (target, kind) {
                    if k == THUMBNAIL_REL && rels.thumbnail.is_none() {
                        rels.thumbnail = Some(t);
                    } else if k == BAMBU_COVER_REL && rels.plate_render.is_none() {
                        rels.plate_render = Some(t);
                    } else if k == MODEL_REL && rels.model.is_none() {
                        rels.model = Some(t);
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(rels)
}

/// Reads the `<metadata name="…">value</metadata>` entries of the model. They precede
/// `<resources>`, so the (potentially huge) mesh data is never parsed.
fn parse_model<R: Read>(r: R) -> Result<Map<String, Value>> {
    let mut reader = quick_xml::Reader::from_reader(std::io::BufReader::new(r));
    let mut meta = Map::new();
    let mut current: Option<String> = None;
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf)? {
            Event::Start(e) if e.local_name().as_ref() == b"metadata" => {
                current = e
                    .attributes()
                    .flatten()
                    .find(|a| a.key.local_name().as_ref() == b"name")
                    .and_then(|a| a.unescape_value().ok().map(|v| v.to_string()));
            }
            Event::Text(t) => {
                if let Some(name) = current.take() {
                    let v = clean_value(&t.unescape().unwrap_or_default());
                    if !v.is_empty() && meta.len() < 64 {
                        meta.insert(name, Value::String(v));
                    }
                }
            }
            Event::End(e) if e.local_name().as_ref() == b"metadata" => current = None,
            Event::Start(e) if e.local_name().as_ref() == b"resources" => break,
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(meta)
}

struct Parsed {
    meta: Map<String, Value>,
    thumbnail: Option<Vec<u8>>,
}

fn parse(path: &Path) -> Result<Parsed> {
    let f = std::fs::File::open(path)?;
    let mut zip = zip::ZipArchive::new(f).context("not a ZIP/3MF package")?;
    let rels = match find_zip_name(&zip, "_rels/.rels") {
        Some(n) => parse_rels(&zip_entry(&mut zip, &n, 1024 * 1024)?.unwrap_or_default())?,
        None => Rels::default(),
    };
    let thumbnail = read_thumbnail(&mut zip, &rels)?;
    let model_name = rels
        .model
        .as_deref()
        .and_then(|m| find_zip_name(&zip, m))
        .or_else(|| find_zip_name(&zip, "3D/3dmodel.model"));
    let meta = match model_name {
        Some(n) => {
            let entry = zip.by_name(&n)?;
            parse_model(entry.take(MAX_MODEL_XML))?
        }
        None => Map::new(),
    };
    Ok(Parsed { meta, thumbnail })
}

fn read_thumbnail<R: Read + Seek>(
    zip: &mut zip::ZipArchive<R>,
    rels: &Rels,
) -> Result<Option<Vec<u8>>> {
    // A render of the part beats the package thumbnail (which may be a small photo); the
    // relationships are authoritative, common slicer locations are a fallback.
    let mut candidates: Vec<String> = rels.plate_render.iter().cloned().collect();
    candidates.extend(rels.thumbnail.iter().cloned());
    candidates.extend(
        [
            "Metadata/thumbnail.png",
            "Metadata/plate_1.png",
            "Thumbnails/thumbnail.png",
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    for c in candidates {
        if let Some(name) = find_zip_name(zip, &c)
            && let Some(bytes) = zip_entry(zip, &name, MAX_THUMBNAIL)?
        {
            return Ok(Some(bytes));
        }
    }
    Ok(None)
}

/// Metadata values as written by slicers: Bambu Studio stores HTML (entity-encoded once
/// more) in descriptions and `[]` as empty copyright. Decodes entities, removes tags and
/// placeholders.
pub fn clean_value(raw: &str) -> String {
    let mut s = raw.to_string();
    for _ in 0..3 {
        if !s.contains('&') {
            break;
        }
        let decoded = s
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&#34;", "\"")
            .replace("&#39;", "'")
            .replace("&apos;", "'")
            .replace("&nbsp;", " ")
            .replace("&amp;", "&");
        if decoded == s {
            break;
        }
        s = decoded;
    }
    let mut text = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => {
                in_tag = true;
                text.push(' ');
            }
            '>' if in_tag => in_tag = false,
            c if !in_tag => text.push(c),
            _ => {}
        }
    }
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.trim_matches('"') {
        "" | "[]" | "{}" | "null" => String::new(),
        _ => text,
    }
}

fn metadata(p: &Parsed) -> Value {
    json!({ "metadata": p.meta, "has_thumbnail": p.thumbnail.is_some() })
}

fn search_text(p: &Parsed) -> String {
    [
        "Title",
        "Designer",
        "Description",
        "Copyright",
        "License",
        "LicenseTerms",
    ]
    .iter()
    .filter_map(|k| p.meta.get(*k).and_then(|v| v.as_str()))
    .collect::<Vec<_>>()
    .join(" ")
}

impl FileHandler for ThreeMfHandler {
    fn file_types(&self) -> &[&'static str] {
        &["3mf"]
    }

    fn extract_metadata(&self, file: &Path) -> Result<Value> {
        Ok(metadata(&parse(file)?))
    }

    fn extract_search_text(&self, file: &Path) -> Result<String> {
        Ok(search_text(&parse(file)?))
    }

    fn generate_preview(&self, file: &Path) -> Result<Option<Vec<u8>>> {
        Ok(parse(file)?.thumbnail)
    }

    fn client_renderable(&self) -> bool {
        true
    }

    fn process(&self, file: &Path) -> HandlerOutput {
        match parse(file) {
            Ok(p) => HandlerOutput {
                metadata: metadata(&p),
                search_text: search_text(&p),
                preview: match p.thumbnail {
                    Some(t) => PreviewData::Image(t),
                    None => PreviewData::None("client".into()),
                },
            },
            Err(e) => HandlerOutput::error(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::clean_value;

    #[test]
    fn cleans_slicer_metadata() {
        assert_eq!(
            clean_value(
                "&lt;p&gt;&lt;span style=&amp;#34;color: red&amp;#34;&gt;Ersatzteil&lt;/span&gt;&lt;br&gt;für Jalousien&lt;/p&gt;"
            ),
            "Ersatzteil für Jalousien"
        );
        assert_eq!(clean_value("[]"), "");
        assert_eq!(clean_value("\"[]\""), "");
        assert_eq!(clean_value("BY-NC-SA"), "BY-NC-SA");
        assert_eq!(clean_value("A &amp; B"), "A & B");
    }
}
