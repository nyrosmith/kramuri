//! STEP (ISO 10303-21): header entities FILE_NAME and FILE_DESCRIPTION. No preview.

use std::path::Path;

use anyhow::{Result, bail};
use serde_json::json;

use super::FileHandler;
use super::util::read_head;

pub struct StepHandler;

#[derive(Debug, Default, PartialEq)]
pub struct StepHeader {
    pub description: Vec<String>,
    pub name: Option<String>,
    pub timestamp: Option<String>,
    pub authors: Vec<String>,
    pub organizations: Vec<String>,
    pub preprocessor: Option<String>,
    pub originating_system: Option<String>,
    pub schema: Vec<String>,
}

/// A parsed parameter of a header entity.
#[derive(Debug, Clone)]
enum Param {
    Str(String),
    List(Vec<Param>),
    Other,
}

impl Param {
    fn string(&self) -> Option<String> {
        match self {
            Param::Str(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
            _ => None,
        }
    }
    fn strings(&self) -> Vec<String> {
        match self {
            Param::List(l) => l.iter().filter_map(Param::string).collect(),
            p => p.string().into_iter().collect(),
        }
    }
}

pub fn parse_header(text: &str) -> Result<StepHeader> {
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    if !trimmed.starts_with("ISO-10303-21") {
        bail!("missing ISO-10303-21 signature");
    }
    let start = text
        .find("HEADER;")
        .ok_or_else(|| anyhow::anyhow!("no HEADER section"))?;
    let end = text[start..]
        .find("ENDSEC;")
        .map(|i| start + i)
        .ok_or_else(|| anyhow::anyhow!("unterminated HEADER section"))?;
    let header = &text[start + 7..end];
    let mut out = StepHeader::default();
    for (name, params) in entities(header) {
        match name.as_str() {
            "FILE_DESCRIPTION" => {
                out.description = params.first().map(Param::strings).unwrap_or_default();
            }
            "FILE_NAME" => {
                let get = |i: usize| params.get(i);
                out.name = get(0).and_then(Param::string);
                out.timestamp = get(1).and_then(Param::string);
                out.authors = get(2).map(Param::strings).unwrap_or_default();
                out.organizations = get(3).map(Param::strings).unwrap_or_default();
                out.preprocessor = get(4).and_then(Param::string);
                out.originating_system = get(5).and_then(Param::string);
            }
            "FILE_SCHEMA" => {
                out.schema = params.first().map(Param::strings).unwrap_or_default();
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Splits the header section into `NAME(params);` entities.
fn entities(s: &str) -> Vec<(String, Vec<Param>)> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        // Skip whitespace and comments.
        if chars[i].is_whitespace() || chars[i] == ';' {
            i += 1;
            continue;
        }
        if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            continue;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
            i += 1;
        }
        let name: String = chars[start..i].iter().collect();
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if name.is_empty() || chars.get(i) != Some(&'(') {
            i += 1;
            continue;
        }
        let (params, next) = parse_list(&chars, i);
        out.push((name.to_uppercase(), params));
        i = next;
    }
    out
}

/// Parses a parenthesized list starting at `chars[i] == '('`. Returns the params and the
/// index after the closing parenthesis.
fn parse_list(chars: &[char], mut i: usize) -> (Vec<Param>, usize) {
    let mut out = Vec::new();
    i += 1;
    while i < chars.len() {
        match chars[i] {
            ')' => return (out, i + 1),
            ',' => i += 1,
            c if c.is_whitespace() => i += 1,
            '(' => {
                let (l, next) = parse_list(chars, i);
                out.push(Param::List(l));
                i = next;
            }
            '\'' => {
                let (s, next) = parse_string(chars, i);
                out.push(Param::Str(s));
                i = next;
            }
            _ => {
                while i < chars.len() && !matches!(chars[i], ',' | ')') {
                    i += 1;
                }
                out.push(Param::Other);
            }
        }
    }
    (out, i)
}

/// Parses a quoted string (`''` escapes a quote) and decodes the ISO 10303-21 control
/// directives `\X\hh`, `\X2\hhhh…\X0\` and `\X4\hhhhhhhh…\X0\`.
fn parse_string(chars: &[char], mut i: usize) -> (String, usize) {
    let mut raw = String::new();
    i += 1;
    while i < chars.len() {
        if chars[i] == '\'' {
            if chars.get(i + 1) == Some(&'\'') {
                raw.push('\'');
                i += 2;
                continue;
            }
            i += 1;
            break;
        }
        raw.push(chars[i]);
        i += 1;
    }
    (decode_directives(&raw), i)
}

fn decode_directives(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(pos) = rest.find('\\') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        if let Some(t) = tail.strip_prefix("\\X2\\") {
            let end = t.find("\\X0\\").unwrap_or(t.len());
            let hex = &t[..end];
            let units: Vec<u16> = (0..hex.len() / 4)
                .filter_map(|k| u16::from_str_radix(&hex[k * 4..k * 4 + 4], 16).ok())
                .collect();
            out.push_str(&String::from_utf16_lossy(&units));
            rest = t.get(end + 4..).unwrap_or("");
        } else if let Some(t) = tail.strip_prefix("\\X4\\") {
            let end = t.find("\\X0\\").unwrap_or(t.len());
            let hex = &t[..end];
            for k in 0..hex.len() / 8 {
                if let Some(c) = u32::from_str_radix(&hex[k * 8..k * 8 + 8], 16)
                    .ok()
                    .and_then(char::from_u32)
                {
                    out.push(c);
                }
            }
            rest = t.get(end + 4..).unwrap_or("");
        } else if let Some(t) = tail.strip_prefix("\\X\\") {
            if let Some(b) = t.get(..2).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                // ISO 8859-1
                out.push(b as char);
                rest = &t[2..];
            } else {
                out.push('\\');
                rest = &tail[1..];
            }
        } else if let Some(t) = tail.strip_prefix("\\\\") {
            out.push('\\');
            rest = t;
        } else {
            out.push('\\');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

fn to_json(h: &StepHeader) -> serde_json::Value {
    json!({
        "description": h.description,
        "name": h.name,
        "timestamp": h.timestamp,
        "authors": h.authors,
        "organizations": h.organizations,
        "preprocessor": h.preprocessor,
        "originating_system": h.originating_system,
        "schema": h.schema,
    })
}

fn load(file: &Path) -> Result<StepHeader> {
    // The header is at the very beginning; 256 KiB is plenty.
    let head = read_head(file, 256 * 1024)?;
    parse_header(&String::from_utf8_lossy(&head))
}

impl FileHandler for StepHandler {
    fn file_types(&self) -> &[&'static str] {
        &["step"]
    }

    fn extract_metadata(&self, file: &Path) -> Result<serde_json::Value> {
        Ok(to_json(&load(file)?))
    }

    fn extract_search_text(&self, file: &Path) -> Result<String> {
        let h = load(file)?;
        let mut parts = h.description.clone();
        parts.extend(h.name.clone());
        parts.extend(h.authors.clone());
        parts.extend(h.organizations.clone());
        parts.extend(h.originating_system.clone());
        Ok(parts.join(" "))
    }

    fn generate_preview(&self, _file: &Path) -> Result<Option<Vec<u8>>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_control_directives() {
        assert_eq!(decode_directives("Schl\\X\\FCssel"), "Schlüssel");
        assert_eq!(decode_directives("\\X2\\00DC00E4\\X0\\x"), "Üäx");
        assert_eq!(decode_directives("a\\\\b"), "a\\b");
    }
}
