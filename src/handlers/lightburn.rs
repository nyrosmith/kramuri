//! LightBurn `.lbrn2` (verified against a real file, LightBurn 2.0.04) and `.lbrn` (best
//! effort, same XML assumed). The project is XML:
//!
//! ```text
//! <LightBurnProject AppVersion=".." DeviceName=".." FormatVersion="1" MaterialHeight="0" ...>
//!     <Thumbnail Source="<base64 PNG>"/>
//!     <CutSetting type="Cut"><index Value="0"/><name Value=".."/><minPower Value=".."/>
//!         <maxPower Value=".."/><speed Value=".."/>...</CutSetting>
//!     <Shape Type="Path|Rect|Ellipse|Group|..." CutIndex="1">...</Shape>
//!     <Notes ShowOnLoad="1" Notes="free text"/>
//! </LightBurnProject>
//! ```
//!
//! Only what the real file showed is read: thumbnail, device/app, layers (cut settings),
//! shape counts and notes. Geometry is not rendered.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use base64::Engine;
use quick_xml::events::{BytesStart, Event};
use serde_json::{Value, json};

use super::{FileHandler, HandlerOutput, PreviewData};

pub struct LightBurnHandler;

#[derive(Debug, Default)]
pub struct CutSetting {
    pub index: Option<i64>,
    pub name: Option<String>,
    pub kind: Option<String>,
    pub min_power: Option<f64>,
    pub max_power: Option<f64>,
    pub speed: Option<f64>,
}

#[derive(Debug, Default)]
pub struct LbInfo {
    pub app_version: Option<String>,
    pub device: Option<String>,
    pub format_version: Option<String>,
    pub cut_settings: Vec<CutSetting>,
    pub shapes: BTreeMap<String, u64>,
    pub notes: Option<String>,
    pub thumbnail: Option<Vec<u8>>,
}

fn attr(e: &BytesStart, key: &[u8]) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.local_name().as_ref() == key)
        .and_then(|a| a.unescape_value().ok().map(|v| v.to_string()))
}

pub fn parse(xml: &[u8]) -> Result<LbInfo> {
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut info = LbInfo::default();
    let mut buf = Vec::new();
    let mut seen_root = false;
    let mut current: Option<CutSetting> = None;
    let mut depth = 0usize;
    loop {
        let ev = reader
            .read_event_into(&mut buf)
            .context("invalid LightBurn XML")?;
        let empty = matches!(ev, Event::Empty(_));
        match &ev {
            Event::Start(e) | Event::Empty(e) => {
                let name = e.local_name().as_ref().to_vec();
                if !seen_root {
                    anyhow::ensure!(name == b"LightBurnProject", "not a LightBurn project");
                    seen_root = true;
                    info.app_version = attr(e, b"AppVersion");
                    info.device = attr(e, b"DeviceName").filter(|d| !d.is_empty());
                    info.format_version = attr(e, b"FormatVersion");
                } else {
                    match name.as_slice() {
                        // Top-level elements only (depth 1 below the root).
                        b"Thumbnail" if depth == 1 => {
                            if let Some(src) = attr(e, b"Source") {
                                info.thumbnail = base64::engine::general_purpose::STANDARD
                                    .decode(src.trim().as_bytes())
                                    .ok();
                            }
                        }
                        b"Notes" if depth == 1 => {
                            info.notes = attr(e, b"Notes")
                                .map(|n| n.trim().to_string())
                                .filter(|n| !n.is_empty());
                        }
                        b"CutSetting" if depth == 1 => {
                            current = Some(CutSetting {
                                kind: attr(e, b"type"),
                                ..Default::default()
                            });
                            if empty {
                                info.cut_settings.extend(current.take());
                            }
                        }
                        b"Shape" => {
                            let kind = attr(e, b"Type").unwrap_or_else(|| "Unknown".into());
                            *info.shapes.entry(kind).or_default() += 1;
                        }
                        field if depth == 2 && current.is_some() => {
                            let cs = current.as_mut().unwrap();
                            let v = attr(e, b"Value");
                            let num = v.as_deref().and_then(|x| x.parse::<f64>().ok());
                            match field {
                                b"index" => cs.index = num.map(|n| n as i64),
                                b"name" => cs.name = v.filter(|x| !x.is_empty()),
                                b"minPower" => cs.min_power = num,
                                b"maxPower" => cs.max_power = num,
                                b"speed" => cs.speed = num,
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
                if !empty {
                    depth += 1;
                }
            }
            Event::End(e) => {
                depth = depth.saturating_sub(1);
                if e.local_name().as_ref() == b"CutSetting" && depth == 1 {
                    info.cut_settings.extend(current.take());
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    anyhow::ensure!(seen_root, "not a LightBurn project");
    info.cut_settings
        .sort_by_key(|c| c.index.unwrap_or(i64::MAX));
    Ok(info)
}

fn metadata(i: &LbInfo) -> Value {
    json!({
        "app_version": i.app_version,
        "device": i.device,
        "format_version": i.format_version,
        "layers": i.cut_settings.iter().map(|c| json!({
            "index": c.index,
            "name": c.name,
            "type": c.kind,
            "min_power": c.min_power,
            "max_power": c.max_power,
            "speed": c.speed,
        })).collect::<Vec<_>>(),
        "shapes": i.shapes,
        "notes": i.notes,
        "has_thumbnail": i.thumbnail.is_some(),
    })
}

fn search_text(i: &LbInfo) -> String {
    let mut parts: Vec<&str> = i
        .cut_settings
        .iter()
        .filter_map(|c| c.name.as_deref())
        .collect();
    parts.extend(i.device.as_deref());
    parts.extend(i.notes.as_deref());
    parts.join(" ")
}

fn load(file: &Path) -> Result<LbInfo> {
    parse(&std::fs::read(file)?)
}

impl FileHandler for LightBurnHandler {
    fn file_types(&self) -> &[&'static str] {
        &["lbrn2", "lbrn"]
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
