//! Project detection for the auto grouping strategy.
//!
//! Downloaded packs are structured inconsistently: one model is a flat folder, the next has
//! its files in `Fotos/`, `Autocad_Plantillas/`, `Instructions/` or a subfolder named like
//! the model itself, and some folders are collections of unrelated models. A folder is a
//! *project* (one design with everything below it) when
//! - its subfolders are explained: named after a role (photos, templates, formats, parts …)
//!   or similar to the folder itself; up to two unexplained ones are tolerated if the folder
//!   has files of its own or explained subfolders as well,
//! - no folder below it looks like a collection (more than two unexplained subfolders),
//! - it is not an empty wrapper (no files, exactly one subfolder: `Pack/Pack/`),
//! - a folder without subfolders does not look like a set of separate designs,
//! - it is not huge,
//! - it is not a *format split*: a pack whose subfolders are all format folders (`… AI`,
//!   `… CDR`, `DXF - 140`) holding the same motifs in each format. There, files of the
//!   same name across the format folders form one design each (`split_key`).

use std::collections::{HashMap, HashSet};

use super::grouping::{parent, split_rel, stem};

/// More files than this are never one design.
const MAX_PROJECT_FILES: usize = 2000;
/// Unexplained subfolders a project may have (`Tank/Tanque`, `Rally/carro`, `carro-2`).
const TOLERATED_UNEXPLAINED: usize = 2;

/// Token prefixes of folder names that describe a role inside a project.
const ROLE_PREFIXES: &[&str] = &[
    "foto",
    "photo",
    "pic",
    "imag",
    "bild",
    "img",
    "preview",
    "render",
    "snapshot",
    "manual",
    "instruc",
    "anleitung",
    "guide",
    "assembl",
    "ensambl",
    "montage",
    "plantill",
    "templat",
    "vorlage",
    "calco",
    "dibujo",
    "autocad",
    "corel",
    "illustrator",
    "inkscape",
    "sketchup",
    "datei",
    "archiv",
    "format",
    "part",
    "teile",
    "pieza",
    "piece",
    "metric",
    "imperial",
    "layout",
    "version",
    "plan",
    "drawing",
    "zeichnung",
    "vector",
    "vektor",
    "source",
    "cad",
    "export",
    "print",
    "druck",
];

/// Whole tokens that describe a role (formats, dimensions, tools).
const ROLE_TOKENS: &[&str] = &[
    "dxf",
    "svg",
    "svgs",
    "dxfs",
    "cdr",
    "dwg",
    "pdf",
    "ai",
    "eps",
    "ps",
    "png",
    "jpg",
    "jpeg",
    "lbrn",
    "lbrn2",
    "step",
    "stp",
    "iges",
    "igs",
    "sat",
    "stl",
    "3mf",
    "obj",
    "skp",
    "gsd",
    "studio",
    "2d",
    "3d",
    "cut",
    "file",
    "files",
    "rev",
    "mm",
    "in",
    "inch",
    "cnc",
    "laser",
    "lightburn",
    "scan",
    "scans",
    "model",
    "models",
    "modelo",
    "modelos",
];

/// Tokens ignored when comparing folder names.
const STOP_WORDS: &[&str] = &[
    "laser", "cut", "lasercut", "model", "3d", "2d", "puzzle", "the", "of", "de", "la", "le",
    "and", "for", "files", "file", "rev", "v1", "v2",
];

/// Tokens that name a file format (format folders: `SVG`, `FATHER_S DAY AI`, `DXF - 140`).
const FORMAT_TOKENS: &[&str] = &[
    "ai", "cdr", "dxf", "dwg", "eps", "svg", "pdf", "png", "jpg", "jpeg", "stl", "step", "stp",
    "lbrn", "lbrn2", "gsd", "studio", "skp", "3mf", "obj",
];
/// Fewer distinct items than this in format folders are parts or layers of one project
/// (a mandala with five layers in `DXF/`, `SVG/`, …; ten layers in two thicknesses).
/// Real format packs hold 20 and more motifs.
const MIN_SPLIT_ITEMS: usize = 15;

fn tokens(name: &str) -> impl Iterator<Item = String> + '_ {
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_lowercase)
}

/// `3mm`, `3.175mm` (as `175mm`), `12in`, `v2`, `rev3`.
fn is_dimension_or_version(t: &str) -> bool {
    let digits_then = |s: &str, suffixes: &[&str]| {
        suffixes.iter().any(|suf| {
            s.strip_suffix(suf)
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        })
    };
    digits_then(t, &["mm", "in"])
        || ["v", "rev"].iter().any(|p| {
            t.strip_prefix(p)
                .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        })
}

pub fn is_role_name(name: &str) -> bool {
    tokens(name).any(|t| {
        ROLE_TOKENS.contains(&t.as_str())
            || ROLE_PREFIXES.iter().any(|p| t.starts_with(p))
            || is_dimension_or_version(&t)
    })
}

fn is_format_name(name: &str) -> bool {
    tokens(name).any(|t| FORMAT_TOKENS.contains(&t.as_str()))
}

/// Item of a file inside a format split: its stem without format words, material
/// thickness, separators and case (`FATHER_S DAY (3).ai`, `Fathers day (3).cdr` →
/// `fathersday3`; `Flowers-Laser-cut-01-CDR.cdr` → `flowerslasercut01`;
/// `Box 3,175mm-01.cdr`, `Box 3mm-01.cdr` → `box01`).
pub fn split_item(file: &str) -> String {
    item_name(stem(file))
}

/// `split_item` for a folder or file stem.
pub fn item_name(name: &str) -> String {
    let t: Vec<String> = tokens(name).collect();
    let mut out = String::new();
    for (i, tok) in t.iter().enumerate() {
        let dimension =
            is_dimension_or_version(tok) && !tok.starts_with('v') && !tok.starts_with("rev");
        // `3` of `3,175mm` / `3.175mm`.
        let whole_part = tok.chars().all(|c| c.is_ascii_digit())
            && t.get(i + 1)
                .is_some_and(|n| n.ends_with("mm") || n.ends_with("in"))
            && t[i + 1].chars().next().is_some_and(|c| c.is_ascii_digit());
        if !FORMAT_TOKENS.contains(&tok.as_str()) && !dimension && !whole_part {
            out.push_str(tok);
        }
    }
    out
}

fn item_count_key(file: &str) -> String {
    split_file_key(file, true)
}

fn name_tokens(name: &str) -> HashSet<String> {
    tokens(name)
        .filter(|t| !STOP_WORDS.contains(&t.as_str()) && !t.chars().all(|c| c.is_ascii_digit()))
        .collect()
}

/// At least half of the shorter name's words appear in the other name.
pub fn similar_names(a: &str, b: &str) -> bool {
    let (ta, tb) = (name_tokens(a), name_tokens(b));
    let shorter = ta.len().min(tb.len());
    shorter > 0 && ta.intersection(&tb).count() * 2 >= shorter
}

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .filter(|(s, _)| !s.is_empty())
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default()
}

/// Motif of a file name: numbering removed (`Gate_fold_card_40` → `gate_fold_card`,
/// `LacedFrame47a` → `lacedframe`, `001` → ``), so page series and numbered variants
/// count as one motif.
pub fn motif(file: &str) -> String {
    let s = stem(file).to_lowercase();
    let mut t = s.as_str();
    // A variant letter directly after a number (`47a`).
    let mut chars = t.chars().rev();
    if let (Some(last), Some(before)) = (chars.next(), chars.next())
        && last.is_ascii_alphabetic()
        && before.is_ascii_digit()
    {
        t = &t[..t.len() - 1];
    }
    t.trim_end_matches(|c: char| c.is_ascii_digit() || " _-.()[]".contains(c))
        .to_string()
}

/// Files that look like a collection of unrelated motifs of one type rather than one
/// project: mostly one extension, mostly different motifs.
pub fn looks_like_collection<S: AsRef<str>>(files: &[S]) -> bool {
    if files.len() < 6 {
        return false;
    }
    let mut ext: HashMap<String, usize> = HashMap::new();
    for f in files {
        *ext.entry(extension(split_rel(f.as_ref()).1)).or_default() += 1;
    }
    let top = ext.values().copied().max().unwrap_or(0);
    let motifs: HashSet<String> = files
        .iter()
        .map(|f| motif(split_rel(f.as_ref()).1))
        .collect();
    top * 10 >= files.len() * 8 && motifs.len() * 10 >= files.len() * 8
}

/// Files that look like separate designs each in several formats (`Bag_1.svg`,
/// `Bag_1.dxf`, `Card_3.svg`, `Card_3.dxf`, `Tren.cdr`, `Tren.jpg` …).
fn looks_like_format_set(files: &[String]) -> bool {
    let mut by_stem: HashMap<String, HashSet<String>> = HashMap::new();
    for f in files {
        by_stem
            .entry(stem(f).to_lowercase())
            .or_default()
            .insert(extension(f));
    }
    let multi: Vec<&String> = by_stem
        .iter()
        .filter(|(_, e)| e.len() >= 2)
        .map(|(s, _)| s)
        .collect();
    let motifs: HashSet<String> = multi.iter().map(|s| motif(&format!("{s}.x"))).collect();
    // Numbered sheets of one motif are a project (`Sheet_1` … `Sheet_11`), unless there
    // are so many that they can only be separate designs.
    multi.len() >= 4 && (motifs.len() >= 3 || multi.len() >= 40)
}

fn name_of(dir: &str) -> &str {
    split_rel(dir).1
}

#[derive(Debug, Default, Clone)]
pub struct Analysis {
    /// Folders that form one design with everything below them.
    pub projects: HashSet<String>,
    /// Format splits: designs are formed across their format folders by `split_item`.
    pub splits: HashSet<String>,
    /// Folders inside format splits whose files are one numbered series (`Figure Drawing
    /// (1)` … `(88)`): there the number alone identifies the item, since format folders
    /// of one pack may name the series differently.
    pub numbered: HashSet<String>,
}

/// Item name split into the part before a trailing number and the number (no leading
/// zeros); `None` without a trailing number.
fn numbered_item(item: &str) -> Option<(&str, &str)> {
    let digits = item.len() - item.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 {
        return None;
    }
    let (prefix, n) = item.split_at(item.len() - digits);
    let n = n.trim_start_matches('0');
    Some((prefix, if n.is_empty() { "0" } else { n }))
}

/// Mostly one numbered series: at least 80 % of at least three files share the prefix.
fn is_numbered_series(files: &[String]) -> bool {
    if files.len() < 3 {
        return false;
    }
    let mut prefixes: HashMap<String, usize> = HashMap::new();
    for f in files {
        if let Some((p, _)) = numbered_item(&split_item(f)) {
            *prefixes.entry(p.to_string()).or_default() += 1;
        }
    }
    prefixes
        .values()
        .max()
        .is_some_and(|&n| n * 10 >= files.len() * 8)
}

/// Key of a file inside a format split, given whether its folder is a numbered series.
pub fn split_file_key(file: &str, numbered: bool) -> String {
    let item = split_item(file);
    match numbered_item(&item) {
        Some((_, n)) if numbered => format!("#{n}"),
        _ => item,
    }
}

/// Project folders and format splits, given the file names per folder ("" = library root).
pub fn analyse(dir_files: &HashMap<String, Vec<String>>) -> Analysis {
    // Every folder on the way to a folder with files, with its subfolders.
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    for dir in dir_files.keys() {
        let mut d = dir.as_str();
        children.entry(d).or_default();
        while !d.is_empty() {
            let p = parent(d);
            let siblings = children.entry(p).or_default();
            if siblings.contains(&d) {
                break;
            }
            siblings.push(d);
            d = p;
        }
    }
    // Deepest folders first, so children are done before their parent.
    let mut order: Vec<&str> = children.keys().copied().collect();
    order.sort_by_key(|d| {
        std::cmp::Reverse(if d.is_empty() {
            0
        } else {
            d.matches('/').count() + 1
        })
    });

    let no_files: Vec<String> = Vec::new();
    let mut total: HashMap<&str, usize> = HashMap::new();
    let mut collection_below: HashMap<&str, bool> = HashMap::new();
    // Distinct items below each folder (for format splits). Counted by their trailing
    // number where they have one, so layers named `1.dwg` and `Flower-01.eps` count once.
    let mut items: HashMap<&str, HashSet<String>> = HashMap::new();
    let mut out = Analysis::default();
    for d in order {
        let subs = &children[d];
        let files = dir_files.get(d).unwrap_or(&no_files);
        let count = files.len() + subs.iter().map(|s| total[s]).sum::<usize>();
        total.insert(d, count);
        let unexplained = subs
            .iter()
            .filter(|s| !is_role_name(name_of(s)) && !similar_names(name_of(s), name_of(d)))
            .count();
        let mut mine: HashSet<String> = files.iter().map(|f| item_count_key(f)).collect();
        for s in subs {
            if let Some(i) = items.remove(s) {
                mine.extend(i);
            }
        }
        let split = subs.len() >= 2
            && subs.iter().all(|s| is_format_name(name_of(s)))
            && mine.len() >= MIN_SPLIT_ITEMS;
        if split {
            // Its format folders are not projects of their own.
            let prefix = format!("{d}/");
            out.projects
                .retain(|p| !(d.is_empty() || p.starts_with(&prefix)));
            out.splits.insert(d.to_string());
        }
        items.insert(d, mine);
        // A format split is no project itself, but may be the parts folder of one
        // (`Bobcat/Partes-2D/{DWG, DXF}`): it does not stop the folders above.
        let collection = unexplained > TOLERATED_UNEXPLAINED;
        let below = collection || subs.iter().any(|s| collection_below[s]);
        collection_below.insert(d, below);

        let wrapper = files.is_empty() && subs.len() == 1;
        // Unexplained subfolders only count as parts next to something that is clearly
        // part of the project (`Laser/{Puzzles, Cards}` is not a project).
        let unanchored = unexplained > 0 && unexplained == subs.len() && files.is_empty();
        let set = subs.is_empty() && (looks_like_collection(files) || looks_like_format_set(files));
        if !below
            && !split
            && !wrapper
            && !unanchored
            && !set
            && count > 0
            && count <= MAX_PROJECT_FILES
        {
            out.projects.insert(d.to_string());
        }
    }
    // Numbered series inside format splits.
    for (dir, files) in dir_files {
        let in_split = out
            .splits
            .iter()
            .any(|s| s.is_empty() || dir.starts_with(&format!("{s}/")));
        if in_split && is_numbered_series(files) {
            out.numbered.insert(dir.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn analysis(files: &[&str]) -> Analysis {
        let mut dir_files: HashMap<String, Vec<String>> = HashMap::new();
        for f in files {
            let (d, n) = split_rel(f);
            dir_files
                .entry(d.to_string())
                .or_default()
                .push(n.to_string());
        }
        analyse(&dir_files)
    }

    fn run(files: &[&str]) -> HashSet<String> {
        analysis(files).projects
    }

    #[test]
    fn format_splits_are_collections_of_items() {
        let mut files = Vec::new();
        for i in 1..=16 {
            files.push(format!(
                "Fathers Day/FATHER_S DAY AI/FATHER_S DAY/FATHER_S DAY ({i}).ai"
            ));
            files.push(format!(
                "Fathers Day/FATHER_S DAY CDR/Fathers Day/Fathers day ({i}).cdr"
            ));
            files.push(format!(
                "Fathers Day/FATHER_S DAY DXF/FATHER_S DAY ({i}).dxf"
            ));
        }
        // A small project with format folders stays one project.
        files.extend(["Box/SVG/box.svg", "Box/DXF/box.dxf", "Box/SVG/lid.svg"].map(String::from));
        // Format folders next to other roles are parts of a project.
        for i in 1..=16 {
            files.push(format!("Oven/EPS/sheet{i}.eps"));
            files.push(format!("Oven/PDF/sheet{i}.pdf"));
        }
        files.push("Oven/Fotos/oven.jpg".into());
        // A split inside a project is its parts folder.
        for i in 1..=20 {
            files.push(format!("Bobcat/Partes-2D/DWG/part{i}.dwg"));
            files.push(format!("Bobcat/Partes-2D/DXF/part{i}.dxf"));
        }
        files.push("Bobcat/Fotos/bobcat.jpg".into());
        let refs: Vec<&str> = files.iter().map(String::as_str).collect();
        let a = analysis(&refs);
        assert!(a.splits.contains("Fathers Day"));
        assert!(!a.projects.iter().any(|p| p.starts_with("Fathers Day")));
        assert!(a.projects.contains("Box") && !a.splits.contains("Box"));
        assert!(a.projects.contains("Oven") && !a.splits.contains("Oven"));
        assert!(a.projects.contains("Bobcat"));
        assert_eq!(
            split_item("FATHER_S DAY (3).ai"),
            split_item("Fathers day (3).cdr")
        );
        assert_eq!(
            split_item("Flowers-Laser-cut-01-CDR.cdr"),
            "flowerslasercut01"
        );
        assert_eq!(
            split_item("Layered Flowers Laser Cut 3,175mm-01.cdr"),
            split_item("Layered Flowers Laser Cut 3mm-01.svg")
        );
    }

    #[test]
    fn motifs_ignore_numbering() {
        assert_eq!(motif("Gate_fold_card_40.svg"), "gate_fold_card");
        assert_eq!(motif("LacedFrame47a.GSD"), "lacedframe");
        assert_eq!(motif("001.jpg"), "");
        assert_eq!(motif("bead.svg"), "bead");
    }

    #[test]
    fn roles_and_similar_names() {
        for n in [
            "Fotos",
            "Corel Draw_Plantillas",
            "Autocad_Partes-2D_3mm",
            "SVG",
            "Instructions",
            "Model Rally Car step file",
            "Tie_Interceptor_3.175mm",
        ] {
            assert!(is_role_name(n), "{n}");
        }
        for n in [
            "Gentle flower compositions execution of wedding invitation (3)",
            "Tanque",
            "Pluto",
            "Locomotoras tren tranvias",
        ] {
            assert!(!is_role_name(n), "{n}");
        }
        assert!(similar_names(
            "High_detail_laser_cut_Tie_Interceptor",
            "Starwars_High_detail_laser_cut_Tie_Interceptor"
        ));
        assert!(similar_names(
            "star-wars-snowspeeder-1",
            "Star_Wars_Snowspeeder"
        ));
        assert!(!similar_names("Pluto", "Disney"));
    }

    #[test]
    fn flat_and_nested_projects_side_by_side() {
        let p = run(&[
            "Bicycle/bicycle_3mm.dxf",
            "Bicycle/bicycle_3mm.cdr",
            "Bicycle/photo.jpg",
            "Tie/Fotos/1.jpg",
            "Tie/Fotos/2.jpg",
            "Tie/High_detail_Tie/tie_3mm.dxf",
            "Tie/High_detail_Tie/tie_3mm.cdr",
            "Tank/tank.jpg",
            "Tank/Tanque/tanque.dxf",
            "Tank/Corel Draw Templates/a.cdr",
        ]);
        assert!(p.contains("Bicycle"));
        assert!(p.contains("Tie"));
        assert!(p.contains("Tank"));
        assert!(!p.contains(""), "the library itself is a collection");
    }

    #[test]
    fn collections_are_not_projects() {
        let mut files = vec!["Disney/cover.jpg".to_string()];
        for f in ["Pluto", "Goofy", "Mickey", "Minnie"] {
            files.push(format!("Disney/{f}/{f}.pdf"));
            files.push(format!("Disney/{f}/Corel Draw/{f}.cdr"));
        }
        // Wrapper folder around a pack of cars.
        for car in ["1 - Gol", "2 - Golf", "3 - Kombi"] {
            files.push(format!("Pack/Pack/{car}/{car}.dxf"));
            files.push(format!("Pack/Pack/{car}/Instructions/001.jpg"));
        }
        let refs: Vec<&str> = files.iter().map(String::as_str).collect();
        let p = run(&refs);
        assert!(!p.contains("Disney"));
        assert!(p.contains("Disney/Pluto"));
        assert!(!p.contains("Pack") && !p.contains("Pack/Pack"));
        assert!(p.contains("Pack/Pack/1 - Gol"));
    }

    #[test]
    fn flat_sets_of_designs_are_not_projects() {
        let mut files = Vec::new();
        for i in 1..=5 {
            for ext in ["svg", "dxf", "pdf"] {
                files.push(format!("Cards/Others formats/Bag_{i}.{ext}"));
                files.push(format!("Cards/Others formats/Card_{i}.{ext}"));
                files.push(format!("Cards/Others formats/Box_{i}.{ext}"));
            }
        }
        for i in 1..=8 {
            files.push(format!("Puzzles/motif{i}-{}.zip", ["a", "b"][i % 2]));
        }
        files.extend(
            ["fuchs", "hase", "igel", "eule", "reh", "baer"].map(|a| format!("Tiere/{a}.svg")),
        );
        let refs: Vec<&str> = files.iter().map(String::as_str).collect();
        let p = run(&refs);
        assert!(!p.contains("Cards/Others formats"));
        assert!(!p.contains("Tiere"));
        assert!(!p.contains("Cards"));
    }

    #[test]
    fn unrelated_folders_without_anchor_are_not_one_project() {
        let p = run(&["Laser/Puzzles/a.dxf", "Laser/Cards/b.svg"]);
        assert!(!p.contains("Laser"));
        assert!(p.contains("Laser/Puzzles"));
    }
}
