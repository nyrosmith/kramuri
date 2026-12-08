//! FreeCAD `.FCStd` (provisional until verified against real files): a ZIP with
//! `Document.xml` and optionally `thumbnails/Thumbnail.png`.

use std::path::Path;

use anyhow::{Context, Result};
use quick_xml::events::Event;
use serde_json::{Map, Value, json};

use super::util::{find_zip_name, zip_entry};
use super::{FileHandler, HandlerOutput, PreviewData};

pub struct FreeCadHandler;

const DOC_PROPS: &[&str] = &[
    "Label",
    "Comment",
    "License",
    "LicenseURL",
    "CreatedBy",
    "CreationDate",
    "LastModifiedBy",
    "LastModifiedDate",
    "Company",
];
const MAX_XML: u64 = 256 * 1024 * 1024;
const MAX_THUMB: u64 = 16 * 1024 * 1024;
const MAX_LABELS: usize = 200;

#[derive(Debug, Default)]
pub struct FcInfo {
    pub properties: Map<String, Value>,
    pub program_version: Option<String>,
    /// Labels of the document's objects (useful search text: "Deckel", "Gehäuse", …).
    pub object_labels: Vec<String>,
    /// Number of objects in the document.
    pub object_count: usize,
    pub thumbnail: Option<Vec<u8>>,
}

/// Parses Document.xml. Document properties are the `<Property>` elements directly inside
/// the top-level `<Properties>` of `<Document>`; object labels come from `<ObjectData>`.
pub fn parse_document(xml: &[u8]) -> Result<FcInfo> {
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut info = FcInfo::default();
    let mut buf = Vec::new();
    let mut stack: Vec<Vec<u8>> = Vec::new();
    let mut prop: Option<String> = None;
    // Internal object name → FreeCAD type (from <Objects>), and the object being read in
    // <ObjectData>.
    let mut types: std::collections::HashMap<String, String> = Default::default();
    let mut current_object: Option<String> = None;
    let mut labels: Vec<(String, String)> = Vec::new();
    loop {
        let ev = reader
            .read_event_into(&mut buf)
            .context("invalid Document.xml")?;
        let (start, empty) = match &ev {
            Event::Start(e) => (Some(e.clone()), false),
            Event::Empty(e) => (Some(e.clone()), true),
            _ => (None, false),
        };
        if let Some(e) = start {
            let name = e.local_name().as_ref().to_vec();
            let attr = |key: &[u8]| {
                e.attributes()
                    .flatten()
                    .find(|a| a.key.local_name().as_ref() == key)
                    .and_then(|a| a.unescape_value().ok().map(|v| v.to_string()))
            };
            let path: Vec<&[u8]> = stack.iter().map(Vec::as_slice).collect();
            match name.as_slice() {
                b"Document" if stack.is_empty() => {
                    info.program_version = attr(b"ProgramVersion");
                }
                b"Property" => prop = attr(b"name"),
                b"Object" if path == [b"Document".as_slice(), b"Objects"] => {
                    if let (Some(n), Some(t)) = (attr(b"name"), attr(b"type")) {
                        types.insert(n, t);
                    }
                }
                b"Object" if path == [b"Document".as_slice(), b"ObjectData"] => {
                    current_object = attr(b"name");
                }
                b"String" => {
                    if let (Some(p), Some(v)) = (prop.as_deref(), attr(b"value")) {
                        let doc_level =
                            path == [b"Document".as_slice(), b"Properties", b"Property"];
                        let in_objects = path.first() == Some(&b"Document".as_slice())
                            && path.get(1) == Some(&b"ObjectData".as_slice());
                        if doc_level && DOC_PROPS.contains(&p) && !v.is_empty() {
                            info.properties.insert(p.to_string(), Value::String(v));
                        } else if in_objects
                            && p == "Label"
                            && let Some(obj) = &current_object
                        {
                            labels.push((obj.clone(), v));
                        }
                    }
                }
                _ => {}
            }
            if !empty {
                stack.push(name);
            }
        }
        match ev {
            Event::End(_) => {
                if stack.pop().as_deref() == Some(b"Property".as_slice()) {
                    prop = None;
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    info.object_count = types.len().max(labels.len());
    info.object_labels = meaningful_labels(labels, &types);
    anyhow::ensure!(
        info.program_version.is_some() || !info.properties.is_empty(),
        "Document.xml has no FreeCAD document"
    );
    Ok(info)
}

/// Object labels the user chose. FreeCAD's default label equals the internal name
/// (`Sketch001`, `Pad`); origin helpers have fixed labels (`X-axis`, `XY-plane`). Only
/// renamed objects carry useful search text ("Deckel", "Scharnier").
fn meaningful_labels(
    labels: Vec<(String, String)>,
    types: &std::collections::HashMap<String, String>,
) -> Vec<String> {
    const HELPER_TYPES: &[&str] = &["App::Origin", "App::Line", "App::Plane", "App::Point"];
    let mut out: Vec<String> = Vec::new();
    for (name, label) in labels {
        let helper = types
            .get(&name)
            .is_some_and(|t| HELPER_TYPES.contains(&t.as_str()));
        if helper || label == name || label.trim().is_empty() || out.contains(&label) {
            continue;
        }
        out.push(label);
        if out.len() >= MAX_LABELS {
            break;
        }
    }
    out
}

pub fn load(path: &Path) -> Result<FcInfo> {
    let f = std::fs::File::open(path)?;
    let mut zip = zip::ZipArchive::new(f).context("not a ZIP/FCStd archive")?;
    let doc = find_zip_name(&zip, "Document.xml").context("Document.xml missing")?;
    let xml = zip_entry(&mut zip, &doc, MAX_XML)?.unwrap_or_default();
    let mut info = parse_document(&xml)?;
    if let Some(name) = find_zip_name(&zip, "thumbnails/Thumbnail.png") {
        info.thumbnail = zip_entry(&mut zip, &name, MAX_THUMB)?;
    }
    Ok(info)
}

fn metadata(i: &FcInfo) -> Value {
    json!({
        "properties": i.properties,
        "program_version": i.program_version,
        "objects": i.object_count,
        "has_thumbnail": i.thumbnail.is_some(),
    })
}

fn search_text(i: &FcInfo) -> String {
    let mut parts: Vec<String> = ["Label", "Comment", "License", "CreatedBy", "Company"]
        .iter()
        .filter_map(|k| {
            i.properties
                .get(*k)
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .collect();
    parts.extend(i.object_labels.iter().cloned());
    parts.join(" ")
}

impl FileHandler for FreeCadHandler {
    fn file_types(&self) -> &[&'static str] {
        &["fcstd"]
    }

    fn extract_metadata(&self, file: &Path) -> Result<Value> {
        Ok(metadata(&load(file)?))
    }

    fn extract_search_text(&self, file: &Path) -> Result<String> {
        Ok(search_text(&load(file)?))
    }

    fn generate_preview(&self, file: &Path) -> Result<Option<Vec<u8>>> {
        Ok(load(file)?.thumbnail)
    }

    fn process(&self, file: &Path) -> HandlerOutput {
        match load(file) {
            Ok(mut i) => {
                let thumb = i.thumbnail.take();
                let mut meta = metadata(&i);
                meta["has_thumbnail"] = json!(thumb.is_some());
                HandlerOutput {
                    metadata: meta,
                    search_text: search_text(&i),
                    preview: match thumb {
                        Some(t) => PreviewData::Image(t),
                        None => PreviewData::None("no_thumbnail".into()),
                    },
                }
            }
            Err(e) => HandlerOutput::error(e),
        }
    }
}
