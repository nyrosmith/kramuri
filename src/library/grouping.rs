//! Grouping of files into designs.
//!
//! Every automatically assigned file carries a `group_key`. Files of one library with the
//! same key belong to the same design. The key depends on the strategy of the file's folder:
//! - stem (default): same folder + same file name stem (case-insensitive) → one design
//! - folder: all files directly in the folder → one design
//! - tree: the topmost folder that directly contains files forms one design together with
//!   all its subfolders (empty intermediate folders like `Pack/Pack/` do not count)
//! - auto: project folders (see `auto`) form one design with all their subfolders, files
//!   outside of projects are grouped by stem; the folder it is set on is never a project
//! - whole: the folder it is set on is one design with all its subfolders (manual
//!   correction for a single folder)
//! - managed library: `<design-id>/...` → that design

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Strategy {
    Stem,
    Folder,
    Tree,
    Auto,
    Whole,
}

impl Strategy {
    /// Stored form: the `grouping` column (its CHECK constraint only knows `stem`/`folder`)
    /// plus the `subfolders` column (migration 0006): 1 turns `folder` into `tree`, 2 into
    /// `auto`. Older versions read any non-zero value as `tree`.
    pub fn to_db(self) -> (&'static str, i64) {
        match self {
            Strategy::Stem => ("stem", 0),
            Strategy::Folder => ("folder", 0),
            Strategy::Tree => ("folder", 1),
            Strategy::Auto => ("folder", 2),
            Strategy::Whole => ("folder", 3),
        }
    }

    pub fn from_db(grouping: &str, subfolders: i64) -> Option<Self> {
        match (grouping, subfolders) {
            ("stem", _) => Some(Strategy::Stem),
            ("folder", 0) => Some(Strategy::Folder),
            ("folder", 2) => Some(Strategy::Auto),
            ("folder", 3) => Some(Strategy::Whole),
            ("folder", _) => Some(Strategy::Tree),
            _ => None,
        }
    }

    /// Strategies whose keys depend on the whole folder tree, not just the file's path.
    pub fn needs_tree(self) -> bool {
        matches!(self, Strategy::Tree | Strategy::Auto)
    }
}

/// Library default plus per-folder overrides. An override applies to the folder and all of
/// its subfolders unless a deeper override exists.
#[derive(Debug, Clone)]
pub struct FolderStrategies {
    pub default: Strategy,
    pub overrides: HashMap<String, Strategy>,
    /// FreeCAD documents of the library as normalized `dir/stem` (for export grouping).
    pub cad_docs: HashSet<String>,
    /// File names per folder (for the tree and auto strategies).
    pub dir_files: HashMap<String, Vec<String>>,
    /// Project folders, computed from `dir_files` on first use.
    auto: OnceLock<super::auto::Analysis>,
}

/// Extensions FreeCAD exports next to the document as `<document>-<body>.<ext>`.
const CAD_EXPORT_EXTENSIONS: &[&str] = &["stl", "step", "stp", "3mf", "obj"];

/// `StockBuddy-Body` → `StockBuddy`, `Box-Body001` → `Box` (FreeCAD export naming).
pub fn cad_export_base(stem: &str) -> Option<&str> {
    let lower = stem.to_lowercase();
    let idx = lower.rfind("-body")?;
    let rest = &lower[idx + 5..];
    (idx > 0 && rest.chars().all(|c| c.is_ascii_digit())).then(|| &stem[..idx])
}

fn extension(file_name: &str) -> String {
    file_name
        .rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default()
}

impl FolderStrategies {
    pub fn new(default: Strategy) -> Self {
        Self {
            default,
            overrides: HashMap::new(),
            cad_docs: HashSet::new(),
            dir_files: HashMap::new(),
            auto: OnceLock::new(),
        }
    }

    pub fn with_overrides(mut self, overrides: HashMap<String, Strategy>) -> Self {
        self.overrides = overrides;
        self
    }

    /// Grouping depends on the whole folder tree: all files must be noted.
    pub fn uses_tree(&self) -> bool {
        self.default.needs_tree() || self.overrides.values().any(|s| s.needs_tree())
    }

    /// Registers a file path; FreeCAD documents are remembered for export grouping.
    pub fn note_file(&mut self, rel_path: &str) {
        let (dir, file) = split_rel(rel_path);
        match self.dir_files.get_mut(dir) {
            Some(files) => files.push(file.to_string()),
            None => {
                self.dir_files
                    .insert(dir.to_string(), vec![file.to_string()]);
            }
        }
        self.auto = OnceLock::new();
        if extension(file) == "fcstd" {
            self.cad_docs
                .insert(format!("{}/{}", normalize(dir), normalize(stem(file))));
        }
    }

    pub fn for_dir(&self, dir: &str) -> Strategy {
        self.scope(dir).1
    }

    /// Effective strategy of a folder and the folder it is set on ("" = library default).
    pub fn scope<'a>(&self, dir: &'a str) -> (&'a str, Strategy) {
        let mut d = dir;
        loop {
            if let Some(s) = self.overrides.get(d) {
                return (d, *s);
            }
            if d.is_empty() {
                return ("", self.default);
            }
            d = parent(d);
        }
    }

    /// Tree strategy: the topmost folder between `dir` and `scope` that directly contains
    /// files. `dir` itself always counts (it contains the file being grouped).
    fn tree_root<'a>(&self, dir: &'a str, scope: &str) -> &'a str {
        let mut top = dir;
        let mut d = dir;
        while d != scope {
            d = parent(d);
            if self.dir_files.contains_key(d) {
                top = d;
            }
        }
        top
    }

    pub fn auto_analysis(&self) -> &super::auto::Analysis {
        self.auto
            .get_or_init(|| super::auto::analyse(&self.dir_files))
    }

    /// Auto strategy: the topmost project folder below `scope` on the way to `dir`, if any.
    fn project_root<'a>(&self, dir: &'a str, scope: &str) -> Option<&'a str> {
        let projects = &self.auto_analysis().projects;
        let mut found = None;
        let mut d = dir;
        while d != scope && !d.is_empty() {
            if projects.contains(d) {
                found = Some(d);
            }
            d = parent(d);
        }
        found
    }

    /// Path of a file inside a format split without the format folder, each part reduced to
    /// its item name (`AI/FATHER_S DAY (2)/FATHER_S DAY (3).ai` and
    /// `CDR/Fathers Day (2)/Fathers day (3).cdr` → `fathersday2/fathersday3`;
    /// in numbered series only the number: `…/#3`).
    fn split_path(&self, split: &str, dir: &str, file: &str) -> String {
        let inside = if split.is_empty() {
            dir
        } else {
            dir.strip_prefix(split)
                .unwrap_or(dir)
                .trim_start_matches('/')
        };
        inside
            .split('/')
            .skip(1)
            .map(super::auto::item_name)
            .chain(std::iter::once(super::auto::split_file_key(
                file,
                self.auto_analysis().numbered.contains(dir),
            )))
            .collect::<Vec<_>>()
            .join("/")
    }

    /// Auto strategy: the nearest format split containing `dir` (the scope included).
    fn split_root<'a>(&self, dir: &'a str, scope: &str) -> Option<&'a str> {
        let splits = &self.auto_analysis().splits;
        let mut d = dir;
        loop {
            // Files directly in the split are not in a format folder.
            if d != dir && splits.contains(d) {
                return Some(d);
            }
            if d == scope || d.is_empty() {
                return None;
            }
            d = parent(d);
        }
    }
}

pub fn parent(dir: &str) -> &str {
    dir.rfind('/').map(|i| &dir[..i]).unwrap_or("")
}

/// Splits a `/`-separated relative path into (directory, file name). Root dir is "".
pub fn split_rel(rel: &str) -> (&str, &str) {
    match rel.rfind('/') {
        Some(i) => (&rel[..i], &rel[i + 1..]),
        None => ("", rel),
    }
}

/// Folder of a file as the user sees it: the directory inside the library. In the managed
/// library the leading `<design-id>/` is storage layout, not a user folder.
pub fn user_folder<'a>(library_kind: &str, rel_path: &'a str) -> &'a str {
    let (dir, _) = split_rel(rel_path);
    if library_kind == "managed" {
        dir.split_once('/').map(|(_, rest)| rest).unwrap_or("")
    } else {
        dir
    }
}

/// File name without its last extension (`fuchs.tar.gz` → `fuchs.tar`).
pub fn stem(file_name: &str) -> &str {
    match file_name.rfind('.') {
        Some(0) | None => file_name,
        Some(i) => &file_name[..i],
    }
}

/// Case-insensitive, Unicode-normalized comparison form.
pub fn normalize(s: &str) -> String {
    s.nfc().collect::<String>().to_lowercase()
}

pub struct GroupKey {
    pub key: String,
    /// Default design name for a new design created from this group.
    pub name: String,
}

pub fn group_key(strategies: &FolderStrategies, rel_path: &str, library_name: &str) -> GroupKey {
    let (dir, file) = split_rel(rel_path);
    match strategies.for_dir(dir) {
        Strategy::Stem => stem_key(strategies, dir, file),
        Strategy::Auto => {
            let (scope, _) = strategies.scope(dir);
            match strategies.project_root(dir, scope) {
                Some(root) => GroupKey {
                    key: format!("t:{}", normalize(root)),
                    name: folder_name(root, library_name),
                },
                None => match strategies.split_root(dir, scope) {
                    Some(split) => GroupKey {
                        key: format!(
                            "p:{}/{}",
                            normalize(split),
                            strategies.split_path(split, dir, file)
                        ),
                        name: stem(file).to_string(),
                    },
                    None => stem_key(strategies, dir, file),
                },
            }
        }
        Strategy::Whole => {
            let (scope, _) = strategies.scope(dir);
            GroupKey {
                key: format!("t:{}", normalize(scope)),
                name: folder_name(scope, library_name),
            }
        }
        Strategy::Folder => GroupKey {
            key: format!("f:{}", normalize(dir)),
            name: folder_name(dir, library_name),
        },
        Strategy::Tree => {
            let (scope, _) = strategies.scope(dir);
            let root = strategies.tree_root(dir, scope);
            GroupKey {
                key: format!("t:{}", normalize(root)),
                name: folder_name(root, library_name),
            }
        }
    }
}

fn stem_key(strategies: &FolderStrategies, dir: &str, file: &str) -> GroupKey {
    let mut s = stem(file);
    // FreeCAD exports (`Doc-Body.stl`) belong to the document `Doc.FCStd`.
    if CAD_EXPORT_EXTENSIONS.contains(&extension(file).as_str())
        && let Some(base) = cad_export_base(s)
        && strategies
            .cad_docs
            .contains(&format!("{}/{}", normalize(dir), normalize(base)))
    {
        s = base;
    }
    GroupKey {
        key: format!("s:{}/{}", normalize(dir), normalize(s)),
        name: s.to_string(),
    }
}

fn folder_name(dir: &str, library_name: &str) -> String {
    if dir.is_empty() {
        library_name.to_string()
    } else {
        split_rel(dir).1.to_string()
    }
}

/// How a stored group key came about, for explaining a design to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OriginKind {
    /// A folder with its subfolders (project folder, tree or whole).
    Tree,
    /// One motif across the format folders of a pack.
    Split,
    /// Same file name stem in one folder.
    Stem,
    /// All files directly in one folder.
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyOrigin {
    pub kind: OriginKind,
    /// The folder as spelled on disk ("" = library root).
    pub folder: String,
    /// Shared file name stem (`Stem` only).
    pub name: Option<String>,
}

/// Explains a stored group key using the path of one of its files (the key itself is
/// normalized, the path keeps the original spelling).
pub fn key_origin(key: &str, rel_path: &str) -> Option<KeyOrigin> {
    let (prefix, body) = key.split_once(':')?;
    let (dir, file) = split_rel(rel_path);
    let mut ancestors = vec![dir];
    let mut d = dir;
    while !d.is_empty() {
        d = parent(d);
        ancestors.push(d);
    }
    let exact = |kind| {
        ancestors
            .iter()
            .find(|a| normalize(a) == body)
            .map(|a| KeyOrigin {
                kind,
                folder: a.to_string(),
                name: None,
            })
    };
    match prefix {
        "t" => exact(OriginKind::Tree),
        "f" => exact(OriginKind::Folder),
        "s" => {
            let rest = body.strip_prefix(&format!("{}/", normalize(dir)))?;
            let s = stem(file);
            let name = [Some(s), cad_export_base(s)]
                .into_iter()
                .flatten()
                .find(|n| normalize(n) == rest)
                .unwrap_or(rest);
            Some(KeyOrigin {
                kind: OriginKind::Stem,
                folder: dir.to_string(),
                name: Some(name.to_string()),
            })
        }
        // The split folder is a proper ancestor of the file's folder (the format folder
        // lies in between); format folders reduce to their item name in the key.
        "p" => ancestors
            .iter()
            .skip(1)
            .find(|a| body.starts_with(&format!("{}/", normalize(a))))
            .map(|a| KeyOrigin {
                kind: OriginKind::Split,
                folder: a.to_string(),
                name: None,
            }),
        _ => None,
    }
}

/// Group key in the managed library: files live under `<design-id>/...`.
pub fn managed_group_key(rel_path: &str) -> (String, Option<i64>) {
    let first = rel_path.split('/').next().unwrap_or("");
    (format!("m:{first}"), first.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strategies(default: Strategy, overrides: &[(&str, Strategy)]) -> FolderStrategies {
        FolderStrategies::new(default)
            .with_overrides(overrides.iter().map(|(k, v)| (k.to_string(), *v)).collect())
    }

    #[test]
    fn tree_groups_topmost_folder_with_files() {
        let mut s = strategies(Strategy::Tree, &[("pack/b/manual", Strategy::Stem)]);
        for f in [
            "pack/a/car.dxf",
            "pack/a/render.jpg",
            "pack/a/instructions/001.jpg",
            "pack/a/instructions/deep/x.jpg",
            "pack/b/car.dxf",
            "pack/b/manual/001.jpg",
            "pack/c/only/sub/file.svg",
        ] {
            s.note_file(f);
        }
        let key = |p: &str| group_key(&s, p, "lib");
        // Subfolders join the car folder; the empty `pack/` does not swallow everything.
        assert_eq!(
            key("pack/a/car.dxf").key,
            key("pack/a/instructions/001.jpg").key
        );
        assert_eq!(
            key("pack/a/car.dxf").key,
            key("pack/a/instructions/deep/x.jpg").key
        );
        assert_eq!(key("pack/a/car.dxf").name, "a");
        assert_ne!(key("pack/a/car.dxf").key, key("pack/b/car.dxf").key);
        // A deeper override wins.
        assert_ne!(key("pack/b/car.dxf").key, key("pack/b/manual/001.jpg").key);
        // Without files above, the file's own folder is the design.
        assert_eq!(key("pack/c/only/sub/file.svg").name, "sub");
    }

    #[test]
    fn tree_override_is_bounded_by_its_folder() {
        let mut s = strategies(Strategy::Stem, &[("pack/a", Strategy::Tree)]);
        for f in ["pack/readme.txt", "pack/a/x/1.jpg", "pack/a/x/2.jpg"] {
            s.note_file(f);
        }
        // Files above the override folder do not pull its subfolders up.
        assert_eq!(group_key(&s, "pack/a/x/1.jpg", "lib").name, "x");
        assert_eq!(
            group_key(&s, "pack/a/x/1.jpg", "lib").key,
            group_key(&s, "pack/a/x/2.jpg", "lib").key
        );
    }

    #[test]
    fn auto_with_whole_and_collection_corrections() {
        let mut s = strategies(
            Strategy::Auto,
            &[("Disney", Strategy::Auto), ("Tie", Strategy::Whole)],
        );
        for f in [
            "Bicycle/bicycle.dxf",
            "Bicycle/photo.jpg",
            "Disney/Pluto/pluto.pdf",
            "Disney/Pluto/Corel Draw/pluto.cdr",
            "Disney/Goofy/goofy.pdf",
            "Tie/Part A/a.dxf",
            "Tie/Part B/b.dxf",
            "Tie/Something/c.dxf",
            "Tie/Else/d.dxf",
            "Tie/Other/e.dxf",
            "loose.svg",
        ] {
            s.note_file(f);
        }
        let key = |p: &str| group_key(&s, p, "lib");
        assert_eq!(key("Bicycle/bicycle.dxf").key, key("Bicycle/photo.jpg").key);
        assert_eq!(key("Bicycle/bicycle.dxf").name, "Bicycle");
        // Auto on Disney: Disney itself is a collection, its children are projects.
        assert_eq!(
            key("Disney/Pluto/pluto.pdf").key,
            key("Disney/Pluto/Corel Draw/pluto.cdr").key
        );
        assert_ne!(
            key("Disney/Pluto/pluto.pdf").key,
            key("Disney/Goofy/goofy.pdf").key
        );
        // Whole on Tie: one design although its subfolders look unrelated.
        assert_eq!(key("Tie/Part A/a.dxf").key, key("Tie/Other/e.dxf").key);
        assert_eq!(key("Tie/Other/e.dxf").name, "Tie");
        // Files in the library root are never one project.
        assert_eq!(key("loose.svg").name, "loose");
    }

    #[test]
    fn strategy_db_roundtrip() {
        for s in [
            Strategy::Stem,
            Strategy::Folder,
            Strategy::Tree,
            Strategy::Auto,
            Strategy::Whole,
        ] {
            let (g, sub) = s.to_db();
            assert_eq!(Strategy::from_db(g, sub), Some(s));
        }
    }

    #[test]
    fn stem_ignores_case_and_last_extension() {
        let s = strategies(Strategy::Stem, &[]);
        let a = group_key(&s, "tiere/Fuchs.SVG", "lib");
        let b = group_key(&s, "tiere/fuchs.lbrn2", "lib");
        let c = group_key(&s, "other/fuchs.svg", "lib");
        assert_eq!(a.key, b.key);
        assert_ne!(a.key, c.key);
        assert_eq!(a.name, "Fuchs");
        assert_eq!(stem("a.tar.gz"), "a.tar");
        assert_eq!(stem("README"), "README");
    }

    #[test]
    fn folder_override_applies_to_subfolders() {
        let s = strategies(
            Strategy::Stem,
            &[
                ("projekte", Strategy::Folder),
                ("projekte/x/y", Strategy::Stem),
            ],
        );
        assert_eq!(s.for_dir(""), Strategy::Stem);
        assert_eq!(s.for_dir("projekte"), Strategy::Folder);
        assert_eq!(s.for_dir("projekte/x"), Strategy::Folder);
        assert_eq!(s.for_dir("projekte/x/y/z"), Strategy::Stem);
        let a = group_key(&s, "projekte/x/a.svg", "lib");
        let b = group_key(&s, "projekte/x/b.stl", "lib");
        assert_eq!(a.key, b.key);
        assert_eq!(a.name, "x");
    }

    #[test]
    fn freecad_exports_join_their_document() {
        let mut s = strategies(Strategy::Stem, &[]);
        s.note_file("cad/StockBuddy.FCStd");
        let doc = group_key(&s, "cad/StockBuddy.FCStd", "lib");
        assert_eq!(group_key(&s, "cad/StockBuddy-Body.stl", "lib").key, doc.key);
        assert_eq!(
            group_key(&s, "cad/stockbuddy-Body001.step", "lib").key,
            doc.key
        );
        assert_eq!(group_key(&s, "cad/StockBuddy.stl", "lib").key, doc.key);
        // Other suffixes, other folders, other types or no document: separate.
        assert_ne!(
            group_key(&s, "cad/StockBuddy-Deckel.stl", "lib").key,
            doc.key
        );
        assert_ne!(
            group_key(&s, "other/StockBuddy-Body.stl", "lib").key,
            doc.key
        );
        assert_ne!(group_key(&s, "cad/StockBuddy-Body.svg", "lib").key, doc.key);
        assert_ne!(
            group_key(&s, "cad/Box-Body.stl", "lib").key,
            group_key(&s, "cad/Box.svg", "lib").key
        );
        assert_eq!(cad_export_base("-Body"), None);
    }

    #[test]
    fn unicode_is_normalized() {
        let s = strategies(Strategy::Stem, &[]);
        // "ü" precomposed vs. combining diaeresis
        let a = group_key(&s, "Schl\u{fc}ssel.svg", "lib");
        let b = group_key(&s, "schlu\u{308}ssel.png", "lib");
        assert_eq!(a.key, b.key);
    }

    #[test]
    fn key_origin_explains_stored_keys() {
        let mut s = strategies(
            Strategy::Auto,
            &[("Lose", Strategy::Stem), ("Ganz", Strategy::Whole)],
        );
        let mut files = vec![
            "Lose/Fuchs.svg".to_string(),
            "Lose/Fuchs.lbrn2".to_string(),
            "Lose/Box-Body.stl".to_string(),
            "Lose/Box.FCStd".to_string(),
            "Ganz/Sub/a.svg".to_string(),
        ];
        for i in 1..=16 {
            files.push(format!(
                "Fathers Day/FATHER_S DAY AI/FATHER_S DAY/FATHER_S DAY ({i}).ai"
            ));
            files.push(format!(
                "Fathers Day/FATHER_S DAY DXF/FATHER_S DAY ({i}).dxf"
            ));
        }
        files.iter().for_each(|f| s.note_file(f));
        let origin = |p: &str| key_origin(&group_key(&s, p, "lib").key, p).unwrap();

        let o = origin("Lose/Fuchs.svg");
        assert_eq!((o.kind, o.folder.as_str()), (OriginKind::Stem, "Lose"));
        assert_eq!(o.name.as_deref(), Some("Fuchs"));
        assert_eq!(origin("Lose/Box-Body.stl").name.as_deref(), Some("Box"));
        let o = origin("Ganz/Sub/a.svg");
        assert_eq!((o.kind, o.folder.as_str()), (OriginKind::Tree, "Ganz"));
        let o = origin("Fathers Day/FATHER_S DAY DXF/FATHER_S DAY (3).dxf");
        assert_eq!(
            (o.kind, o.folder.as_str()),
            (OriginKind::Split, "Fathers Day")
        );
        let o = key_origin("f:a/b", "A/B/x.svg").unwrap();
        assert_eq!((o.kind, o.folder.as_str()), (OriginKind::Folder, "A/B"));
        assert_eq!(key_origin("m:12", "12/x.svg"), None);
    }
}
