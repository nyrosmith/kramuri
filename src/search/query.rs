//! The search query model and its text syntax.
//!
//! [`Query`] is a plain serializable structure, independent of URL parameters and SQL.
//! The search field syntax maps onto it and back:
//!
//! ```text
//! kat:laser tag:holz -tag:test fav:ja fuchs
//! ```
//!
//! - `kat:`/`cat:` category (id, localized name or alias), `typ:`/`type:` file type (id or
//!   extension), `lib:` library, `col:` collection — several values are OR-ed.
//! - `tag:a tag:b` → a AND b; `tag:a,b` → a OR b; `-tag:c` → NOT c.
//! - `fav:ja|nein` (`yes|no`), `status:fehlend|missing`, `status:duplikat|duplicate`.
//! - `-` negates any filter or word; values with spaces are quoted: `col:"Weihnachten 2024"`.
//! - Everything else is free text.

use serde::{Deserialize, Serialize};

use crate::registry::registry;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Relevance,
    Name,
    Added,
    Modified,
    /// Manual order of a collection (only with exactly one collection filter).
    Manual,
}

impl Sort {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "relevance" => Some(Sort::Relevance),
            "name" => Some(Sort::Name),
            "added" => Some(Sort::Added),
            "modified" => Some(Sort::Modified),
            "manual" => Some(Sort::Manual),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Query {
    /// Free text words (all must match).
    pub text: Vec<String>,
    /// Words that must not match.
    pub not_text: Vec<String>,
    /// Category ids (OR).
    pub categories: Vec<String>,
    pub not_categories: Vec<String>,
    /// Tag groups: outer list AND, inner list OR.
    pub tags: Vec<Vec<String>>,
    pub not_tags: Vec<String>,
    /// File type ids (OR).
    pub types: Vec<String>,
    pub not_types: Vec<String>,
    /// Library names (OR).
    pub libraries: Vec<String>,
    pub not_libraries: Vec<String>,
    /// Collection names (OR).
    pub collections: Vec<String>,
    pub not_collections: Vec<String>,
    /// Folder path prefixes relative to the library (OR), e.g. `Weihnachten/Sterne`.
    pub folders: Vec<String>,
    pub not_folders: Vec<String>,
    pub favorite: Option<bool>,
    /// Designs with at least one missing file.
    pub missing: Option<bool>,
    /// Designs sharing file content with other designs.
    pub duplicates: Option<bool>,
    pub sort: Sort,
}

impl Query {
    /// Combines a fixed context (e.g. the favorites view) with the user's query.
    pub fn merged_with(&self, base: &Query) -> Query {
        fn cat(a: &[String], b: &[String]) -> Vec<String> {
            let mut out = a.to_vec();
            out.extend(b.iter().filter(|x| !a.contains(x)).cloned());
            out
        }
        let mut tags = base.tags.clone();
        tags.extend(self.tags.iter().filter(|g| !base.tags.contains(g)).cloned());
        Query {
            text: cat(&base.text, &self.text),
            not_text: cat(&base.not_text, &self.not_text),
            categories: cat(&base.categories, &self.categories),
            not_categories: cat(&base.not_categories, &self.not_categories),
            tags,
            not_tags: cat(&base.not_tags, &self.not_tags),
            types: cat(&base.types, &self.types),
            not_types: cat(&base.not_types, &self.not_types),
            libraries: cat(&base.libraries, &self.libraries),
            not_libraries: cat(&base.not_libraries, &self.not_libraries),
            collections: cat(&base.collections, &self.collections),
            not_collections: cat(&base.not_collections, &self.not_collections),
            folders: cat(&base.folders, &self.folders),
            not_folders: cat(&base.not_folders, &self.not_folders),
            favorite: base.favorite.or(self.favorite),
            missing: base.missing.or(self.missing),
            duplicates: base.duplicates.or(self.duplicates),
            sort: self.sort,
        }
    }

    pub fn has_filters(&self) -> bool {
        let empty = Query {
            text: self.text.clone(),
            sort: self.sort,
            ..Default::default()
        };
        *self != empty
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    De,
    En,
}

/// Splits the input into tokens, honoring double quotes (`col:"a b"`, `"a b"`).
fn lex(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut had_quotes = false;
    for c in input.chars() {
        match c {
            '"' => {
                in_quotes = !in_quotes;
                had_quotes = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() || had_quotes {
                    out.push(std::mem::take(&mut cur));
                }
                had_quotes = false;
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() || had_quotes {
        out.push(cur);
    }
    out
}

fn split_values(v: &str) -> Vec<String> {
    v.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.to_lowercase().as_str() {
        "ja" | "yes" | "true" | "1" | "j" | "y" => Some(true),
        "nein" | "no" | "false" | "0" | "n" => Some(false),
        _ => None,
    }
}

fn push_unique(list: &mut Vec<String>, v: String) {
    if !list.contains(&v) {
        list.push(v);
    }
}

/// Parses the search field syntax. Unknown keys and unknown values stay free text, so a
/// search for "http://…" or "a:b" still works.
pub fn parse(input: &str) -> Query {
    let reg = registry();
    let mut q = Query::default();
    for token in lex(input) {
        let (neg, body) = match token.strip_prefix('-') {
            Some(rest) if !rest.is_empty() => (true, rest.to_string()),
            _ => (false, token.clone()),
        };
        let Some((key, value)) = body.split_once(':') else {
            if neg {
                push_unique(&mut q.not_text, body);
            } else {
                push_unique(&mut q.text, body);
            }
            continue;
        };
        let values = split_values(value);
        let handled = match key.to_lowercase().as_str() {
            "kat" | "cat" | "kategorie" | "category" => {
                let ids: Option<Vec<String>> = values
                    .iter()
                    .map(|v| reg.resolve_category(v).map(|c| c.id.clone()))
                    .collect();
                match ids {
                    Some(ids) if !ids.is_empty() => {
                        let target = if neg {
                            &mut q.not_categories
                        } else {
                            &mut q.categories
                        };
                        ids.into_iter().for_each(|id| push_unique(target, id));
                        true
                    }
                    _ => false,
                }
            }
            "typ" | "type" => {
                let ids: Option<Vec<String>> = values
                    .iter()
                    .map(|v| reg.resolve_type(v).map(|t| t.id.clone()))
                    .collect();
                match ids {
                    Some(ids) if !ids.is_empty() => {
                        let target = if neg { &mut q.not_types } else { &mut q.types };
                        ids.into_iter().for_each(|id| push_unique(target, id));
                        true
                    }
                    _ => false,
                }
            }
            "tag" if !values.is_empty() => {
                let values: Vec<String> =
                    values.iter().map(|v| crate::tags::normalize(v)).collect();
                if neg {
                    values
                        .into_iter()
                        .for_each(|v| push_unique(&mut q.not_tags, v));
                } else if !q.tags.contains(&values) {
                    q.tags.push(values);
                }
                true
            }
            "lib" | "library" | "bibliothek" if !values.is_empty() => {
                let target = if neg {
                    &mut q.not_libraries
                } else {
                    &mut q.libraries
                };
                values.into_iter().for_each(|v| push_unique(target, v));
                true
            }
            "col" | "collection" | "sammlung" if !values.is_empty() => {
                let target = if neg {
                    &mut q.not_collections
                } else {
                    &mut q.collections
                };
                values.into_iter().for_each(|v| push_unique(target, v));
                true
            }
            "ordner" | "folder" if !values.is_empty() => {
                let target = if neg {
                    &mut q.not_folders
                } else {
                    &mut q.folders
                };
                values
                    .into_iter()
                    .map(|v| v.trim_matches('/').to_string())
                    .filter(|v| !v.is_empty())
                    .for_each(|v| push_unique(target, v));
                true
            }
            "fav" | "favorit" | "favorite" => match parse_bool(value) {
                Some(b) => {
                    q.favorite = Some(b != neg);
                    true
                }
                None => false,
            },
            "status" => match value.to_lowercase().as_str() {
                "fehlend" | "missing" | "fehlt" => {
                    q.missing = Some(!neg);
                    true
                }
                "duplikat" | "duplikate" | "duplicate" | "duplicates" => {
                    q.duplicates = Some(!neg);
                    true
                }
                _ => false,
            },
            _ => false,
        };
        if !handled {
            if neg {
                push_unique(&mut q.not_text, body);
            } else {
                push_unique(&mut q.text, body);
            }
        }
    }
    q
}

fn quote(v: &str) -> String {
    if v.is_empty()
        || v.chars()
            .any(|c| c.is_whitespace() || matches!(c, ',' | '"' | ':'))
    {
        format!("\"{}\"", v.replace('"', ""))
    } else {
        v.to_string()
    }
}

fn quote_list(vs: &[String]) -> String {
    vs.iter().map(|v| quote(v)).collect::<Vec<_>>().join(",")
}

/// Formats a query back into the search field syntax (keys in the given language).
/// `parse(format(q)) == q` for every query `parse` can produce (sort is not part of the
/// syntax).
pub fn format(q: &Query, lang: Lang) -> String {
    let (cat, typ, fav, yes, no, missing, dup, folder) = match lang {
        Lang::De => (
            "kat", "typ", "fav", "ja", "nein", "fehlend", "duplikat", "ordner",
        ),
        Lang::En => (
            "cat",
            "type",
            "fav",
            "yes",
            "no",
            "missing",
            "duplicate",
            "folder",
        ),
    };
    let mut parts: Vec<String> = Vec::new();
    for c in &q.categories {
        parts.push(format!("{cat}:{c}"));
    }
    for c in &q.not_categories {
        parts.push(format!("-{cat}:{c}"));
    }
    for group in &q.tags {
        parts.push(format!("tag:{}", quote_list(group)));
    }
    for t in &q.not_tags {
        parts.push(format!("-tag:{}", quote(t)));
    }
    for t in &q.types {
        parts.push(format!("{typ}:{t}"));
    }
    for t in &q.not_types {
        parts.push(format!("-{typ}:{t}"));
    }
    for l in &q.libraries {
        parts.push(format!("lib:{}", quote(l)));
    }
    for l in &q.not_libraries {
        parts.push(format!("-lib:{}", quote(l)));
    }
    for c in &q.collections {
        parts.push(format!("col:{}", quote(c)));
    }
    for c in &q.not_collections {
        parts.push(format!("-col:{}", quote(c)));
    }
    for f in &q.folders {
        parts.push(format!("{folder}:{}", quote(f)));
    }
    for f in &q.not_folders {
        parts.push(format!("-{folder}:{}", quote(f)));
    }
    if let Some(f) = q.favorite {
        parts.push(format!("{fav}:{}", if f { yes } else { no }));
    }
    if let Some(m) = q.missing {
        parts.push(format!("{}status:{missing}", if m { "" } else { "-" }));
    }
    if let Some(d) = q.duplicates {
        parts.push(format!("{}status:{dup}", if d { "" } else { "-" }));
    }
    for t in &q.text {
        parts.push(quote_text(t));
    }
    for t in &q.not_text {
        parts.push(format!("-{}", quote_text(t)));
    }
    parts.join(" ")
}

fn quote_text(t: &str) -> String {
    if t.chars().any(|c| c.is_whitespace() || c == '"') || t.contains(':') || t.starts_with('-') {
        format!("\"{}\"", t.replace('"', ""))
    } else {
        t.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn parses_example_from_plan() {
        let q = parse("kat:laser tag:holz -tag:test fav:ja fuchs");
        assert_eq!(q.categories, s(&["vector"]));
        assert_eq!(q.tags, vec![s(&["holz"])]);
        assert_eq!(q.not_tags, s(&["test"]));
        assert_eq!(q.favorite, Some(true));
        assert_eq!(q.text, s(&["fuchs"]));
    }

    #[test]
    fn localized_category_values_and_keys() {
        for input in [
            "kat:vektor",
            "cat:vector",
            "kat:laser",
            "category:Vektor/Laser",
            "KAT:Laser",
        ] {
            assert_eq!(parse(input).categories, s(&["vector"]), "{input}");
        }
        assert_eq!(parse("kat:3d-modell").categories, s(&["mesh"]));
        assert_eq!(parse("cat:machine_code").categories, s(&["machine_code"]));
        assert_eq!(parse("kat:cad,bild").categories, s(&["cad", "image"]));
        assert_eq!(parse("-kat:bild").not_categories, s(&["image"]));
    }

    #[test]
    fn tags_and_or_not() {
        let q = parse("tag:holz tag:acryl,glas -tag:test");
        assert_eq!(q.tags, vec![s(&["holz"]), s(&["acryl", "glas"])]);
        assert_eq!(q.not_tags, s(&["test"]));
        // Normalization
        assert_eq!(parse("tag:Holz").tags, vec![s(&["holz"])]);
        assert_eq!(
            parse("tag:material:sperrholz").tags,
            vec![s(&["material:sperrholz"])]
        );
    }

    #[test]
    fn other_filters() {
        let q = parse(
            r#"typ:stp type:lbrn2 lib:"NAS Laser" col:Weihnachten -col:Alt fav:nein status:fehlend -status:duplikat"#,
        );
        assert_eq!(q.types, s(&["step", "lbrn2"]));
        assert_eq!(q.libraries, s(&["NAS Laser"]));
        assert_eq!(q.collections, s(&["Weihnachten"]));
        assert_eq!(q.not_collections, s(&["Alt"]));
        assert_eq!(q.favorite, Some(false));
        assert_eq!(q.missing, Some(true));
        assert_eq!(q.duplicates, Some(false));
    }

    #[test]
    fn unknown_keys_and_values_are_text() {
        let q = parse("kat:unbekannt foo:bar -schrott \"roter fuchs\"");
        assert_eq!(q.text, s(&["kat:unbekannt", "foo:bar", "roter fuchs"]));
        assert_eq!(q.not_text, s(&["schrott"]));
        assert!(q.categories.is_empty());
    }

    #[test]
    fn round_trip_both_directions() {
        let inputs = [
            "kat:laser tag:holz -tag:test fav:ja fuchs",
            r#"ordner:Weihnachten/Sterne -folder:"alte sachen" cat:cad,mesh tag:"rote farbe",blau -tag:x typ:stl -type:gcode lib:"NAS Laser" -lib:Alt col:"Weihnachten 2024" -col:y fav:no status:missing -status:duplicate "roter fuchs" -müll"#,
            "",
            "-kat:bild status:duplikat",
        ];
        for input in inputs {
            let q = parse(input);
            for lang in [Lang::De, Lang::En] {
                let formatted = format(&q, lang);
                assert_eq!(parse(&formatted), q, "{input} → {formatted}");
            }
        }
        // Model → syntax → model for a hand-built query.
        let q = Query {
            text: s(&["fuchs"]),
            categories: s(&["vector", "image"]),
            tags: vec![s(&["holz"]), s(&["a", "b c"])],
            not_tags: s(&["test"]),
            favorite: Some(true),
            missing: Some(false),
            ..Default::default()
        };
        assert_eq!(
            format(&q, Lang::De),
            r#"kat:vector kat:image tag:holz tag:a,"b c" -tag:test fav:ja -status:fehlend fuchs"#
        );
        assert_eq!(parse(&format(&q, Lang::En)), q);
    }
}
