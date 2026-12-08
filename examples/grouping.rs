//! Prints the designs a grouping strategy forms in a folder, for calibrating the auto
//! detection on real packs: `cargo run --example grouping -- <folder> [auto|stem|folder|tree]`

use std::collections::BTreeMap;
use std::path::Path;

use kramuri::library::grouping::{FolderStrategies, Strategy, group_key, split_rel};
use kramuri::library::{DEFAULT_IGNORES, IgnoreMatcher, preview};

fn main() {
    let mut args = std::env::args().skip(1);
    let root = args.next().expect("folder");
    let strategy = match args.next().as_deref() {
        None | Some("auto") => Strategy::Auto,
        Some("stem") => Strategy::Stem,
        Some("folder") => Strategy::Folder,
        Some("tree") => Strategy::Tree,
        Some(other) => panic!("unknown strategy {other}"),
    };
    let ignores: Vec<String> = DEFAULT_IGNORES.iter().map(|s| s.to_string()).collect();
    let (files, _) = preview::walk(Path::new(&root), &IgnoreMatcher::new(&ignores).unwrap());
    let mut s = FolderStrategies::new(strategy);
    files.iter().for_each(|f| s.note_file(f));
    let mut groups: BTreeMap<String, (String, Vec<&str>)> = BTreeMap::new();
    for f in &files {
        let gk = group_key(&s, f, "lib");
        groups
            .entry(gk.key)
            .or_insert_with(|| (gk.name, Vec::new()))
            .1
            .push(f);
    }
    // Per folder of the first file: designs with file count and a sample.
    let mut by_folder: BTreeMap<&str, Vec<(&str, usize, &str)>> = BTreeMap::new();
    for (name, members) in groups.values() {
        let folder = split_rel(members[0]).0;
        by_folder
            .entry(folder)
            .or_default()
            .push((name, members.len(), members[0]));
    }
    for (folder, designs) in &by_folder {
        println!("{folder}/  ({} designs)", designs.len());
        for (name, n, first) in designs.iter().take(6) {
            println!("    {n:>5}  {name}   [{}]", split_rel(first).1);
        }
        if designs.len() > 6 {
            println!("    …");
        }
    }
    println!("{} files, {} designs", files.len(), groups.len());
}
