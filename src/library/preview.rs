//! Grouping preview: how the files of a folder would form designs under each strategy,
//! before a library is added or a strategy is changed. Nothing is written.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use serde::Serialize;
use walkdir::WalkDir;

use super::IgnoreMatcher;
use super::auto::looks_like_collection;
use super::grouping::{FolderStrategies, Strategy, group_key, split_rel};

/// Folders larger than this are analysed on the first files only.
pub const MAX_FILES: usize = 300_000;

/// Auto first: it wins exact ties.
pub const STRATEGIES: [Strategy; 4] = [
    Strategy::Auto,
    Strategy::Stem,
    Strategy::Folder,
    Strategy::Tree,
];

#[derive(Debug, Serialize)]
pub struct Group {
    pub name: String,
    pub folder: String,
    pub files: usize,
    /// A few file names of the design.
    pub sample: Vec<String>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Warning {
    /// Designs so large they are unusable (a flat folder of unrelated files).
    Giant { designs: usize, files: usize },
    /// Folders of unrelated motifs of one type merged into one design each.
    Collection { designs: usize, files: usize },
    /// Files that end up alone although their folder holds more.
    Fragmented { files: usize },
}

#[derive(Debug, Serialize)]
pub struct OptionPreview {
    pub strategy: Strategy,
    pub designs: usize,
    pub single_file_designs: usize,
    pub largest: Vec<Group>,
    pub warnings: Vec<Warning>,
    #[serde(skip)]
    penalty: f64,
}

#[derive(Debug, Serialize)]
pub struct Preview {
    pub files: usize,
    pub truncated: bool,
    pub options: Vec<OptionPreview>,
    pub recommended: Strategy,
}

/// Relative paths of all files below `root` that a scan would index.
pub fn walk(root: &Path, ignores: &IgnoreMatcher) -> (Vec<String>, bool) {
    let rel_of = |p: &Path| -> Option<String> {
        let parts: Option<Vec<&str>> = p
            .strip_prefix(root)
            .ok()?
            .components()
            .map(|c| c.as_os_str().to_str())
            .collect();
        Some(parts?.join("/"))
    };
    let mut out = Vec::new();
    let it = WalkDir::new(root)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0
                || matches!((rel_of(e.path()), e.file_name().to_str()),
                    (Some(rel), Some(name)) if !ignores.is_ignored(&rel, name))
        });
    for e in it.flatten() {
        if !e.file_type().is_file() {
            continue;
        }
        if out.len() >= MAX_FILES {
            return (out, true);
        }
        if let Some(rel) = rel_of(e.path()) {
            out.push(rel);
        }
    }
    (out, false)
}

/// `files` relative to the library root; `base` fixes the strategies for everything
/// outside the analysed folder; `folder` is where the option applies ("" = library).
pub fn analyse(
    files: &[String],
    truncated: bool,
    base: &FolderStrategies,
    folder: &str,
    library_name: &str,
) -> Preview {
    let n = files.len();
    let mut per_dir: HashMap<&str, usize> = HashMap::new();
    for f in files {
        *per_dir.entry(split_rel(f).0).or_default() += 1;
    }
    // Model packs with a few hundred part files are fine; a quarter of everything in one
    // design is not (flat folders of unrelated motifs).
    let giant_limit = 300.max(n / 4);
    // `whole` only makes sense for a single folder.
    let strategies: Vec<Strategy> = STRATEGIES
        .iter()
        .copied()
        .chain((!folder.is_empty()).then_some(Strategy::Whole))
        .collect();
    let options: Vec<OptionPreview> = strategies
        .iter()
        .map(|&strategy| {
            let mut s = base.clone();
            if folder.is_empty() {
                s.default = strategy;
                s.overrides.remove("");
            } else {
                s.overrides.insert(folder.to_string(), strategy);
            }
            files.iter().for_each(|f| s.note_file(f));
            let mut groups: BTreeMap<String, (String, Vec<&str>)> = BTreeMap::new();
            for f in files {
                let gk = group_key(&s, f, library_name);
                groups
                    .entry(gk.key)
                    .or_insert_with(|| (gk.name, Vec::new()))
                    .1
                    .push(f);
            }
            let (mut giant, mut giant_files, mut coll, mut coll_files, mut frag) = (0, 0, 0, 0, 0);
            for (_, members) in groups.values() {
                if members.len() > giant_limit {
                    giant += 1;
                    giant_files += members.len();
                } else if strategy != Strategy::Stem && looks_like_collection(members) {
                    coll += 1;
                    coll_files += members.len();
                }
                if members.len() == 1 && per_dir[split_rel(members[0]).0] >= 3 {
                    frag += 1;
                }
            }
            let mut largest: Vec<Group> = groups
                .values()
                .map(|(name, members)| Group {
                    name: name.clone(),
                    folder: split_rel(members[0]).0.to_string(),
                    files: members.len(),
                    sample: members
                        .iter()
                        .take(4)
                        .map(|m| split_rel(m).1.to_string())
                        .collect(),
                })
                .collect();
            largest.sort_by(|a, b| b.files.cmp(&a.files).then(a.name.cmp(&b.name)));
            let single_file_designs = largest.iter().filter(|g| g.files == 1).count();
            let designs = largest.len();
            largest.truncate(3);
            let mut warnings = Vec::new();
            if giant > 0 {
                warnings.push(Warning::Giant {
                    designs: giant,
                    files: giant_files,
                });
            }
            if coll > 0 {
                warnings.push(Warning::Collection {
                    designs: coll,
                    files: coll_files,
                });
            }
            // Only worth mentioning when it concerns a noticeable share.
            if frag * 5 >= n.max(1) {
                warnings.push(Warning::Fragmented { files: frag });
            }
            let share = |x: usize| x as f64 / n.max(1) as f64;
            OptionPreview {
                strategy,
                designs,
                single_file_designs,
                largest,
                warnings,
                penalty: 3.0 * share(giant_files) + 2.0 * share(coll_files) + share(frag),
            }
        })
        .collect();
    // Lowest penalty; then auto; then fewer designs; exact ties keep the order of `STRATEGIES`.
    // One design always wins on count; `whole` is a deliberate choice, not a recommendation.
    let recommended = options
        .iter()
        .filter(|o| o.strategy != Strategy::Whole)
        .min_by(|a, b| {
            a.penalty
                .partial_cmp(&b.penalty)
                .unwrap_or(std::cmp::Ordering::Equal)
                // Without warnings either way, auto is the safer choice for files added later.
                .then((a.strategy != Strategy::Auto).cmp(&(b.strategy != Strategy::Auto)))
                .then(a.designs.cmp(&b.designs))
        })
        .map(|o| o.strategy)
        .unwrap_or(Strategy::Stem);
    Preview {
        files: n,
        truncated,
        options,
        recommended,
    }
}

/// Groups shown per side of a folder diff; the rest is only counted.
pub const DIFF_GROUPS: usize = 40;

/// A file of the folder whose grouping is about to change.
pub struct DiffFile {
    pub id: i64,
    pub rel_path: String,
    pub design_id: i64,
    pub manual: bool,
}

#[derive(Debug, Serialize)]
pub struct DiffGroup {
    pub name: String,
    /// Existing design (after: the one that will most likely keep these files).
    pub design_id: Option<i64>,
    pub files: usize,
    /// A few paths relative to the folder.
    pub sample: Vec<String>,
    /// Composition differs between before and after.
    pub changed: bool,
}

#[derive(Debug, Serialize)]
pub struct FolderDiff {
    pub before: Vec<DiffGroup>,
    pub after: Vec<DiffGroup>,
    pub before_total: usize,
    pub after_total: usize,
    pub changed_files: usize,
    /// Manually assigned files: they stay where they are.
    pub manual_files: usize,
}

/// Designs of a folder now and under `strategies` (with the new setting applied). Only
/// automatically assigned files take part; `names` are the current design names.
pub fn folder_diff(
    files: &[DiffFile],
    strategies: &FolderStrategies,
    folder: &str,
    library_name: &str,
    names: &HashMap<i64, String>,
) -> FolderDiff {
    let auto: Vec<&DiffFile> = files.iter().filter(|f| !f.manual).collect();
    let mut before: BTreeMap<i64, BTreeSet<i64>> = BTreeMap::new();
    let mut after: BTreeMap<String, (String, BTreeSet<i64>)> = BTreeMap::new();
    for f in &auto {
        before.entry(f.design_id).or_default().insert(f.id);
        let gk = group_key(strategies, &f.rel_path, library_name);
        after
            .entry(gk.key)
            .or_insert_with(|| (gk.name, BTreeSet::new()))
            .1
            .insert(f.id);
    }
    let by_id: HashMap<i64, &DiffFile> = auto.iter().map(|f| (f.id, *f)).collect();
    let sample = |ids: &BTreeSet<i64>| -> Vec<String> {
        let mut paths: Vec<&str> = ids
            .iter()
            .map(|id| {
                let p = by_id[id].rel_path.as_str();
                p.strip_prefix(folder)
                    .map(|r| r.trim_start_matches('/'))
                    .filter(|_| !folder.is_empty())
                    .unwrap_or(p)
            })
            .collect();
        paths.sort_by(|a, b| crate::design::natural_cmp(a, b));
        paths.into_iter().take(4).map(String::from).collect()
    };
    let after_sets: BTreeSet<&BTreeSet<i64>> = after.values().map(|(_, s)| s).collect();

    let mut changed_files = 0;
    let mut before_groups: Vec<DiffGroup> = before
        .iter()
        .map(|(did, ids)| {
            let changed = !after_sets.contains(ids);
            DiffGroup {
                name: names.get(did).cloned().unwrap_or_default(),
                design_id: Some(*did),
                files: ids.len(),
                sample: sample(ids),
                changed,
            }
        })
        .collect();
    let mut after_groups: Vec<DiffGroup> = after
        .values()
        .map(|(name, ids)| {
            let mut counts: HashMap<i64, usize> = HashMap::new();
            for id in ids {
                *counts.entry(by_id[id].design_id).or_default() += 1;
            }
            let design_id = counts
                .into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
                .map(|(d, _)| d);
            let changed = design_id.and_then(|d| before.get(&d)) != Some(ids);
            if changed {
                changed_files += ids
                    .iter()
                    .filter(|id| Some(by_id[*id].design_id) != design_id)
                    .count();
            }
            DiffGroup {
                name: name.clone(),
                design_id,
                files: ids.len(),
                sample: sample(ids),
                changed,
            }
        })
        .collect();
    let order = |a: &DiffGroup, b: &DiffGroup| {
        b.changed
            .cmp(&a.changed)
            .then(b.files.cmp(&a.files))
            .then_with(|| crate::design::natural_cmp(&a.name, &b.name))
    };
    before_groups.sort_by(order);
    after_groups.sort_by(order);
    let (before_total, after_total) = (before_groups.len(), after_groups.len());
    before_groups.truncate(DIFF_GROUPS);
    after_groups.truncate(DIFF_GROUPS);
    FolderDiff {
        before: before_groups,
        after: after_groups,
        before_total,
        after_total,
        changed_files,
        manual_files: files.len() - auto.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opt(p: &Preview, s: Strategy) -> &OptionPreview {
        p.options.iter().find(|o| o.strategy == s).unwrap()
    }

    fn run(files: &[&str]) -> Preview {
        let files: Vec<String> = files.iter().map(|s| s.to_string()).collect();
        analyse(
            &files,
            false,
            &FolderStrategies::new(Strategy::Stem),
            "",
            "lib",
        )
    }

    #[test]
    fn multi_format_sets_recommend_stem() {
        let mut files = Vec::new();
        for i in 0..400 {
            for ext in ["svg", "dxf", "studio"] {
                files.push(format!("Others/Card_{i}.{ext}"));
            }
        }
        let refs: Vec<&str> = files.iter().map(String::as_str).collect();
        let p = run(&refs);
        // Auto finds no projects and groups by stem, which wins the tie.
        assert_eq!(p.recommended, Strategy::Auto);
        assert_eq!(
            opt(&p, Strategy::Auto).designs,
            opt(&p, Strategy::Stem).designs
        );
        let folder = opt(&p, Strategy::Folder);
        assert_eq!(folder.designs, 1);
        assert!(matches!(
            folder.warnings[0],
            Warning::Giant { files: 1200, .. }
        ));
    }

    #[test]
    fn project_folders_with_manuals_recommend_tree() {
        let mut files = Vec::new();
        for car in ["Gol", "Kombi", "Tanker"] {
            files.push(format!("Pack/Pack/{car}/{car} 3mm.dxf"));
            files.push(format!("Pack/Pack/{car}/Render.jpg"));
            files.push(format!("Pack/Pack/{car}/Manual {car}.pdf"));
            for page in 1..=12 {
                files.push(format!("Pack/Pack/{car}/Instructions/{page:03}.jpg"));
            }
        }
        let refs: Vec<&str> = files.iter().map(String::as_str).collect();
        let p = run(&refs);
        assert_eq!(p.recommended, Strategy::Auto);
        assert_eq!(opt(&p, Strategy::Tree).designs, 3);
        assert_eq!(opt(&p, Strategy::Auto).designs, 3);
        assert!(
            opt(&p, Strategy::Stem)
                .warnings
                .iter()
                .any(|w| matches!(w, Warning::Fragmented { .. }))
        );
    }

    #[test]
    fn large_model_packs_are_not_giant() {
        // One model with many parts among others, each with photos in a subfolder.
        let mut files = Vec::new();
        let models: Vec<(String, usize)> = std::iter::once(("Villa".to_string(), 360))
            .chain((0..30).map(|i| (format!("Model{i}"), 40)))
            .collect();
        for (model, parts) in &models {
            for p in 0..*parts {
                files.push(format!("{model}/{model}/part_{p}.dxf"));
            }
            files.push(format!("{model}/{model}.pdf"));
            files.push(format!("{model}/Fotos/photo.jpg"));
        }
        let refs: Vec<&str> = files.iter().map(String::as_str).collect();
        let p = run(&refs);
        assert_eq!(p.recommended, Strategy::Auto);
        assert_eq!(opt(&p, Strategy::Tree).designs, 31);
        assert_eq!(opt(&p, Strategy::Auto).designs, 31);
        assert!(
            opt(&p, Strategy::Tree).warnings.is_empty(),
            "{:?}",
            opt(&p, Strategy::Tree).warnings
        );
    }

    #[test]
    fn folders_of_unrelated_motifs_stay_by_name() {
        let files = [
            "tiere/fuchs.svg",
            "tiere/hase.svg",
            "tiere/igel.svg",
            "tiere/eule.svg",
            "tiere/reh.svg",
            "tiere/baer.svg",
            "tiere/luchs.svg",
            "tiere/dachs.svg",
        ];
        let p = run(&files);
        assert!(matches!(p.recommended, Strategy::Auto | Strategy::Stem));
        assert_eq!(opt(&p, Strategy::Auto).designs, 8);
        assert!(
            opt(&p, Strategy::Folder)
                .warnings
                .iter()
                .any(|w| matches!(w, Warning::Collection { .. }))
        );
    }

    #[test]
    fn folder_diff_marks_changed_designs() {
        let f = |id, rel: &str, design_id, manual| DiffFile {
            id,
            rel_path: rel.to_string(),
            design_id,
            manual,
        };
        // Now: one design per file name; the photo folder is a design of its own.
        let files = vec![
            f(1, "Fuchs/fuchs.svg", 10, false),
            f(2, "Fuchs/fuchs.lbrn2", 10, false),
            f(3, "Fuchs/Fotos/1.jpg", 11, false),
            f(4, "Fuchs/Fotos/2.jpg", 12, false),
            f(5, "Fuchs/extra.svg", 13, true),
        ];
        let names: HashMap<i64, String> = [(10, "fuchs"), (11, "1"), (12, "2"), (13, "extra")]
            .map(|(i, n)| (i, n.to_string()))
            .into();
        let mut s = FolderStrategies::new(Strategy::Stem);
        s.overrides.insert("Fuchs".into(), Strategy::Whole);
        files.iter().for_each(|x| s.note_file(&x.rel_path));
        let d = folder_diff(&files, &s, "Fuchs", "lib", &names);
        assert_eq!((d.before_total, d.after_total), (3, 1));
        assert_eq!(d.manual_files, 1);
        assert!(d.before.iter().all(|g| g.changed));
        let a = &d.after[0];
        assert_eq!((a.files, a.design_id, a.changed), (4, Some(10), true));
        assert_eq!(a.sample[0], "Fotos/1.jpg");
        assert_eq!(d.changed_files, 2);

        // Same setting as now: nothing changes.
        let s = FolderStrategies::new(Strategy::Stem);
        let d = folder_diff(&files[..2], &s, "Fuchs", "lib", &names);
        assert!(!d.after[0].changed && !d.before[0].changed);
        assert_eq!(d.changed_files, 0);
    }
}
