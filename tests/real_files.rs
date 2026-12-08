//! Handler checks against real files in tests/fixtures/real/. The files are not part of the
//! repository (unclear redistribution rights); put local copies there to run these checks.
//! Each file is listed with what it must yield; missing files are skipped.

use std::path::PathBuf;

use kramuri::handlers::{HandlerOutput, PreviewData, handler_for};
use kramuri::registry::registry;

fn real(name: &str) -> Option<PathBuf> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/real")
        .join(name);
    p.exists().then_some(p)
}

fn process(name: &str) -> Option<HandlerOutput> {
    let path = real(name)?;
    let t = registry().detect(&path, None);
    Some(handler_for(&t.id).expect("handler").process(&path))
}

fn thumb(out: &HandlerOutput) -> (u32, u32) {
    match &out.preview {
        PreviewData::Image(b) => {
            let img = image::load_from_memory(b).expect("thumbnail decodes");
            (img.width(), img.height())
        }
        other => panic!("expected thumbnail, got {other:?}"),
    }
}

#[test]
fn freecad_documents() {
    // (file, label, FreeCAD major.minor)
    let cases = [
        ("BionicleBall.FCStd", "BionicleBall", "26.3"),
        ("demo1.FCStd", "demo1", "1.1"),
        ("SDS_Schutz.FCStd", "SDS_Schutz", "1.0"),
        ("StockBuddy.FCStd", "StockBuddy", "1.1"),
        ("vacuum_robot_blocker.FCStd", "vacuum_robot_blocker", "1.1"),
        (
            "Werkzeugwand_Grundplatte.FCStd",
            "Werkzeugwand_Grundplatte",
            "1.0",
        ),
        ("Wuerfel_anton.fcstd", "Wuerfel_anton", "1.1"),
    ];
    for (file, label, version) in cases {
        let Some(out) = process(file) else { continue };
        assert_eq!(
            registry().detect(&real(file).unwrap(), None).category,
            "cad"
        );
        assert_eq!(out.metadata["properties"]["Label"], label, "{file}");
        assert!(
            out.metadata["program_version"]
                .as_str()
                .unwrap()
                .starts_with(version),
            "{file}: {}",
            out.metadata["program_version"]
        );
        assert!(out.metadata["objects"].as_u64().unwrap() > 0, "{file}");
        assert_eq!(thumb(&out), (256, 256), "{file}");
        // Default feature/origin labels are not search text.
        for noise in ["Sketch", "X-axis", "XY-plane", "Pocket", "Origin"] {
            assert!(
                !out.search_text.split(' ').any(|w| w == noise),
                "{file}: {}",
                out.search_text
            );
        }
        assert!(out.search_text.contains(label));
    }
    // Renamed objects are kept.
    if let Some(out) = process("vacuum_robot_blocker.FCStd") {
        assert!(
            out.search_text.contains("vacuum_robo_blocker001 (Solid)"),
            "{}",
            out.search_text
        );
    }
}

#[test]
fn stl_files() {
    // (file, triangles, size x/y/z in mm)
    let cases = [
        ("schablone_hinten.stl", 88, [13.14, 39.44, 2.0]),
        ("schablone_hinten_VOLL.stl", 232, [22.64, 39.44, 2.0]),
        ("StockBuddy-Body.stl", 51160, [92.93, 30.0, 45.52]),
        ("vacuum_robot_blocker-Body.stl", 61510, [90.36, 50.0, 25.0]),
    ];
    for (file, triangles, size) in cases {
        let Some(out) = process(file) else { continue };
        assert_eq!(out.metadata["format"], "binary", "{file}");
        assert_eq!(out.metadata["triangles"], triangles, "{file}");
        assert_eq!(out.metadata["size"]["x"], size[0], "{file}");
        assert_eq!(out.metadata["size"]["y"], size[1], "{file}");
        assert_eq!(out.metadata["size"]["z"], size[2], "{file}");
        // FreeCAD writes "MESH-MESH-…" into the header: not a name.
        assert!(out.metadata["name"].is_null(), "{file}");
        assert!(out.search_text.is_empty());
        assert!(matches!(&out.preview, PreviewData::None(r) if r == "client"));
    }
}

#[test]
fn lightburn_project() {
    let Some(out) = process("Nutcracker2025.lbrn2") else {
        return;
    };
    assert_eq!(out.metadata["app_version"], "2.0.04");
    assert_eq!(out.metadata["device"], "SD-60-9060");
    let layers: Vec<&str> = out.metadata["layers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        layers,
        vec![".25\" Cut", ".125\" Cut", "Score", ".25\" Cut Inset"]
    );
    assert_eq!(out.metadata["layers"][0]["max_power"], 65.0);
    assert_eq!(out.metadata["layers"][2]["speed"], 50.0);
    assert!(out.metadata["shapes"]["Path"].as_u64().unwrap() > 0);
    assert!(
        out.metadata["notes"]
            .as_str()
            .unwrap()
            .starts_with("Nutcracker File")
    );
    assert!(out.search_text.contains("Score") && out.search_text.contains("Nutcracker"));
    assert_eq!(thumb(&out), (256, 256));
}

#[test]
fn dxf_drawing() {
    let Some(out) = process("Box_5PetalBox.dxf") else {
        return;
    };
    assert_eq!(out.metadata["version"], "AC1015");
    assert_eq!(out.metadata["units"], "mm");
    assert_eq!(out.metadata["entities"]["LINE"], 20);
    assert_eq!(out.metadata["entities"]["ARC"], 10);
    // From the geometry (the header extents of this file are not exact).
    assert_eq!(out.metadata["size"]["x"], 188.77);
    assert_eq!(out.metadata["size"]["y"], 182.46);
    let (w, h) = thumb(&out);
    assert_eq!(w, 1024);
    assert!(h > 950 && h < 1024, "{h}");
}

#[test]
fn threemf_from_bambu_studio() {
    // Package thumbnail is the designer's photo (240×180); the plate render is preferred.
    if let Some(out) = process("Fensterlädenstifte.3mf") {
        assert_eq!(thumb(&out), (512, 512));
        let m = &out.metadata["metadata"];
        assert_eq!(m["Title"], "Replacement Vertical Window Blinds Pin");
        assert_eq!(m["Designer"], "woja");
        assert_eq!(m["License"], "BY-NC-SA");
        assert!(
            m["Application"]
                .as_str()
                .unwrap()
                .starts_with("BambuStudio")
        );
        // HTML removed, placeholders dropped.
        assert!(
            m["Description"]
                .as_str()
                .unwrap()
                .starts_with("The replacement was created")
        );
        assert!(!m["Description"].as_str().unwrap().contains('<'));
        assert!(m.get("Copyright").is_none() && m.get("CopyRight").is_none());
        assert!(out.search_text.contains("woja") && !out.search_text.contains("&lt;"));
    }
    if let Some(out) = process("vacuum-robo-blocker.3mf") {
        assert_eq!(thumb(&out), (512, 512));
        // Empty fields are not kept.
        assert!(out.metadata["metadata"].get("Title").is_none());
    }
}
