//! Central file type registry. Maps extension (and, if needed, magic bytes) to a file
//! type and its category — independent of handlers. A type without handler still gets
//! the right category. IDs are stable and must never change; new types and categories
//! (e.g. from plugins) are added via `register_*`.

use std::path::Path;
use std::sync::LazyLock;

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Category {
    pub id: String,
    pub name_de: String,
    pub name_en: String,
    /// Extra aliases accepted in the search syntax (lowercase).
    pub aliases: Vec<String>,
    /// Position in the automatic cover ranking (lower wins); `None` = never used as cover.
    pub cover_rank: Option<u8>,
    /// Importance for choosing the generic icon of a design (lower wins).
    pub importance: u8,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileType {
    pub id: String,
    pub label: String,
    pub category: String,
    pub extensions: Vec<String>,
    pub mime: String,
    #[serde(skip)]
    pub magic: Vec<Magic>,
}

#[derive(Debug, Clone)]
pub struct Magic {
    pub offset: usize,
    pub bytes: &'static [u8],
}

pub const UNKNOWN_TYPE: &str = "unknown";
pub const OTHER_CATEGORY: &str = "other";

/// Number of leading bytes needed for magic-byte detection.
pub const MAGIC_LEN: usize = 16;

pub struct Registry {
    categories: Vec<Category>,
    types: Vec<FileType>,
}

static REGISTRY: LazyLock<Registry> = LazyLock::new(Registry::builtin);

pub fn registry() -> &'static Registry {
    &REGISTRY
}

impl Registry {
    pub fn builtin() -> Self {
        let mut r = Registry {
            categories: Vec::new(),
            types: Vec::new(),
        };
        let cat =
            |id: &str, de: &str, en: &str, aliases: &[&str], cover: Option<u8>, imp: u8| Category {
                id: id.into(),
                name_de: de.into(),
                name_en: en.into(),
                aliases: aliases.iter().map(|s| s.to_string()).collect(),
                cover_rank: cover,
                importance: imp,
            };
        r.register_category(cat("cad", "CAD", "CAD", &[], Some(4), 0));
        r.register_category(cat(
            "mesh",
            "3D-Modell",
            "3D model",
            &["3d", "3d-modell", "3d-model", "modell", "model"],
            Some(2),
            2,
        ));
        r.register_category(cat(
            "vector",
            "Vektor/Laser",
            "Vector/Laser",
            &["vektor", "laser"],
            Some(1),
            1,
        ));
        r.register_category(cat(
            "machine_code",
            "Maschinencode",
            "Machine code",
            &["maschinencode", "gcode", "g-code"],
            Some(3),
            3,
        ));
        r.register_category(cat(
            "image",
            "Bild",
            "Image",
            &["bild", "bilder", "images"],
            Some(0),
            4,
        ));
        r.register_category(cat(
            "document",
            "Dokument",
            "Document",
            &["dokument", "doc"],
            None,
            5,
        ));
        r.register_category(cat(
            OTHER_CATEGORY,
            "Sonstiges",
            "Other",
            &["sonstiges"],
            None,
            6,
        ));

        const ZIP: &[u8] = b"PK\x03\x04";
        let t = |id: &str, label: &str, cat: &str, exts: &[&str], mime: &str, magic: Vec<Magic>| {
            FileType {
                id: id.into(),
                label: label.into(),
                category: cat.into(),
                extensions: exts.iter().map(|s| s.to_string()).collect(),
                mime: mime.into(),
                magic,
            }
        };
        let m = |offset, bytes| Magic { offset, bytes };
        r.register_type(t(
            "fcstd",
            "FreeCAD",
            "cad",
            &["fcstd"],
            "application/x-freecad",
            vec![],
        ));
        r.register_type(t(
            "step",
            "STEP",
            "cad",
            &["step", "stp"],
            "model/step",
            vec![m(0, b"ISO-10303-21")],
        ));
        r.register_type(t("stl", "STL", "mesh", &["stl"], "model/stl", vec![]));
        r.register_type(t("3mf", "3MF", "mesh", &["3mf"], "model/3mf", vec![]));
        r.register_type(t("obj", "OBJ", "mesh", &["obj"], "model/obj", vec![]));
        r.register_type(t("svg", "SVG", "vector", &["svg"], "image/svg+xml", vec![]));
        r.register_type(t(
            "lbrn2",
            "LightBurn",
            "vector",
            &["lbrn2"],
            "application/x-lightburn",
            vec![],
        ));
        r.register_type(t(
            "lbrn",
            "LightBurn (alt)",
            "vector",
            &["lbrn"],
            "application/x-lightburn",
            vec![],
        ));
        r.register_type(t("dxf", "DXF", "vector", &["dxf"], "image/vnd.dxf", vec![]));
        // Cutting plotter software (paper crafts). Only Sure Cuts A Lot gets a preview:
        // Silhouette and Graphtec formats are closed; the JPEG inside `.studio` files seen
        // so far was a copyright notice, not a picture of the design.
        r.register_type(t(
            "scut",
            "Sure Cuts A Lot",
            "vector",
            &["scut"],
            "application/x-sure-cuts-a-lot",
            vec![],
        ));
        r.register_type(t(
            "studio",
            "Silhouette Studio",
            "vector",
            &["studio", "studio3"],
            "application/x-silhouette-studio",
            vec![m(0, b"silhouette")],
        ));
        r.register_type(t(
            "gsd",
            "Graphtec",
            "vector",
            &["gsd"],
            "application/x-graphtec",
            vec![m(0, b"GRAPHTEC")],
        ));
        r.register_type(t(
            "eps",
            "EPS",
            "vector",
            &["eps"],
            "application/postscript",
            vec![],
        ));
        // Construction files that were detected by content before (CorelDRAW as ZIP,
        // Illustrator as PDF) or not at all (DWG).
        r.register_type(t(
            "cdr",
            "CorelDRAW",
            "vector",
            &["cdr"],
            "application/vnd.corel-draw",
            vec![],
        ));
        r.register_type(t(
            "ai",
            "Illustrator",
            "vector",
            &["ai"],
            "application/postscript",
            vec![],
        ));
        r.register_type(t("dwg", "DWG", "cad", &["dwg"], "image/vnd.dwg", vec![]));
        r.register_type(t(
            "gcode",
            "G-Code",
            "machine_code",
            &["gcode", "gco", "nc"],
            "text/x-gcode",
            vec![],
        ));
        r.register_type(t(
            "png",
            "PNG",
            "image",
            &["png"],
            "image/png",
            vec![m(0, b"\x89PNG\r\n\x1a\n")],
        ));
        r.register_type(t(
            "jpeg",
            "JPEG",
            "image",
            &["jpg", "jpeg"],
            "image/jpeg",
            vec![m(0, b"\xff\xd8\xff")],
        ));
        r.register_type(t(
            "webp",
            "WebP",
            "image",
            &["webp"],
            "image/webp",
            vec![m(8, b"WEBP")],
        ));
        r.register_type(t(
            "pdf",
            "PDF",
            "document",
            &["pdf"],
            "application/pdf",
            vec![m(0, b"%PDF-")],
        ));
        r.register_type(t("txt", "Text", "document", &["txt"], "text/plain", vec![]));
        r.register_type(t(
            "md",
            "Markdown",
            "document",
            &["md", "markdown"],
            "text/markdown",
            vec![],
        ));
        r.register_type(t(
            "zip",
            "ZIP",
            OTHER_CATEGORY,
            &["zip"],
            "application/zip",
            vec![m(0, ZIP)],
        ));
        r.register_type(t(
            UNKNOWN_TYPE,
            "Datei",
            OTHER_CATEGORY,
            &[],
            "application/octet-stream",
            vec![],
        ));
        r
    }

    pub fn register_category(&mut self, c: Category) {
        assert!(
            self.category(&c.id).is_none(),
            "duplicate category {}",
            c.id
        );
        self.categories.push(c);
    }

    pub fn register_type(&mut self, t: FileType) {
        assert!(
            self.file_type(&t.id).is_none(),
            "duplicate file type {}",
            t.id
        );
        assert!(
            self.category(&t.category).is_some(),
            "unknown category {}",
            t.category
        );
        self.types.push(t);
    }

    pub fn categories(&self) -> &[Category] {
        &self.categories
    }

    pub fn types(&self) -> &[FileType] {
        &self.types
    }

    pub fn category(&self, id: &str) -> Option<&Category> {
        self.categories.iter().find(|c| c.id == id)
    }

    pub fn file_type(&self, id: &str) -> Option<&FileType> {
        self.types.iter().find(|t| t.id == id)
    }

    pub fn unknown(&self) -> &FileType {
        self.file_type(UNKNOWN_TYPE)
            .expect("unknown type registered")
    }

    pub fn by_extension(&self, ext: &str) -> Option<&FileType> {
        let ext = ext.to_ascii_lowercase();
        self.types.iter().find(|t| t.extensions.contains(&ext))
    }

    /// Detects the type of a file. The extension wins; magic bytes are only consulted
    /// when the extension is missing or unknown. `head` are the first bytes of the file.
    pub fn detect(&self, path: &Path, head: Option<&[u8]>) -> &FileType {
        if let Some(t) = path
            .extension()
            .and_then(|e| e.to_str())
            .and_then(|e| self.by_extension(e))
        {
            return t;
        }
        if let Some(head) = head
            && let Some(t) = self.by_magic(head)
        {
            return t;
        }
        self.unknown()
    }

    pub fn by_magic(&self, head: &[u8]) -> Option<&FileType> {
        self.types.iter().find(|t| {
            !t.magic.is_empty()
                && t.magic.iter().all(|m| {
                    head.len() >= m.offset + m.bytes.len()
                        && &head[m.offset..m.offset + m.bytes.len()] == m.bytes
                })
        })
    }

    /// Whether `detect` would need the file's first bytes for this path.
    pub fn needs_magic(&self, path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .and_then(|e| self.by_extension(e))
            .is_none()
    }

    /// Resolves a category from its ID, a localized display name or an alias
    /// (case-insensitive), e.g. `vector`, `Vektor/Laser`, `laser`.
    pub fn resolve_category(&self, value: &str) -> Option<&Category> {
        let v = value.trim().to_lowercase();
        self.categories.iter().find(|c| {
            c.id == v
                || c.name_de.to_lowercase() == v
                || c.name_en.to_lowercase() == v
                || c.aliases.contains(&v)
        })
    }

    /// Resolves a file type from its ID or one of its extensions.
    pub fn resolve_type(&self, value: &str) -> Option<&FileType> {
        let v = value.trim().trim_start_matches('.').to_lowercase();
        self.file_type(&v).or_else(|| self.by_extension(&v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detect(name: &str, head: Option<&[u8]>) -> (String, String) {
        let t = registry().detect(Path::new(name), head);
        (t.id.clone(), t.category.clone())
    }

    #[test]
    fn detects_by_extension_case_insensitive() {
        assert_eq!(detect("a/Fuchs.SVG", None), ("svg".into(), "vector".into()));
        assert_eq!(detect("x.lbrn2", None), ("lbrn2".into(), "vector".into()));
        assert_eq!(detect("x.lbrn", None), ("lbrn".into(), "vector".into()));
        assert_eq!(detect("x.FCStd", None), ("fcstd".into(), "cad".into()));
        assert_eq!(detect("x.stp", None), ("step".into(), "cad".into()));
        assert_eq!(detect("x.3mf", None), ("3mf".into(), "mesh".into()));
        assert_eq!(detect("x.obj", None), ("obj".into(), "mesh".into()));
        assert_eq!(
            detect("x.gco", None),
            ("gcode".into(), "machine_code".into())
        );
        assert_eq!(
            detect("x.nc", None),
            ("gcode".into(), "machine_code".into())
        );
        assert_eq!(detect("x.JPG", None), ("jpeg".into(), "image".into()));
        assert_eq!(detect("x.md", None), ("md".into(), "document".into()));
        assert_eq!(detect("x.dxf", None), ("dxf".into(), "vector".into()));
    }

    #[test]
    fn falls_back_to_magic_bytes_without_known_extension() {
        assert_eq!(
            detect("scan", Some(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")),
            ("png".into(), "image".into())
        );
        assert_eq!(
            detect("model.bin", Some(b"ISO-10303-21;\nHEADER")),
            ("step".into(), "cad".into())
        );
        assert_eq!(
            detect("doc", Some(b"%PDF-1.7\n")),
            ("pdf".into(), "document".into())
        );
        assert_eq!(
            detect("pic", Some(b"RIFF\x10\0\0\0WEBPVP8 ")),
            ("webp".into(), "image".into())
        );
    }

    #[test]
    fn extension_wins_over_magic() {
        // A .txt that happens to start with a PNG signature stays a text document.
        assert_eq!(
            detect("a.txt", Some(b"\x89PNG\r\n\x1a\n")),
            ("txt".into(), "document".into())
        );
    }

    #[test]
    fn unknown_files_are_other() {
        assert_eq!(
            detect("notes.xyz", Some(b"hello")),
            ("unknown".into(), "other".into())
        );
        assert_eq!(detect("README", None), ("unknown".into(), "other".into()));
    }

    #[test]
    fn resolves_localized_category_names() {
        let r = registry();
        for v in ["vector", "Vektor", "laser", "Vektor/Laser", "VECTOR/LASER"] {
            assert_eq!(
                r.resolve_category(v).map(|c| c.id.as_str()),
                Some("vector"),
                "{v}"
            );
        }
        assert_eq!(r.resolve_category("3D-Modell").unwrap().id, "mesh");
        assert_eq!(
            r.resolve_category("maschinencode").unwrap().id,
            "machine_code"
        );
        assert!(r.resolve_category("nope").is_none());
    }

    #[test]
    fn resolves_types_by_extension() {
        let r = registry();
        assert_eq!(r.resolve_type("stp").unwrap().id, "step");
        assert_eq!(r.resolve_type(".jpg").unwrap().id, "jpeg");
        assert_eq!(r.resolve_type("lbrn2").unwrap().id, "lbrn2");
    }

    #[test]
    fn registry_is_extensible() {
        let mut r = Registry::builtin();
        r.register_category(Category {
            id: "textile".into(),
            name_de: "Textil".into(),
            name_en: "Textile".into(),
            aliases: vec![],
            cover_rank: None,
            importance: 10,
        });
        r.register_type(FileType {
            id: "pes".into(),
            label: "Brother PES".into(),
            category: "textile".into(),
            extensions: vec!["pes".into()],
            mime: "application/octet-stream".into(),
            magic: vec![],
        });
        assert_eq!(r.detect(Path::new("a.pes"), None).category, "textile");
        // Existing IDs are untouched.
        assert_eq!(r.detect(Path::new("a.svg"), None).category, "vector");
    }

    #[test]
    fn every_type_has_a_known_category() {
        let r = registry();
        for t in r.types() {
            assert!(r.category(&t.category).is_some(), "{}", t.id);
        }
    }
}
