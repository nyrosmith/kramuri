//! Handler tests against the synthetic fixtures in tests/fixtures/synthetic/.

use std::path::PathBuf;

use kramuri::handlers::{HandlerOutput, PreviewData, handler_for};
use kramuri::registry::registry;

fn fixture(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/synthetic")
        .join(rel)
}

fn process(rel: &str) -> HandlerOutput {
    let path = fixture(rel);
    let ft = registry().detect(&path, None);
    let h = handler_for(&ft.id).unwrap_or_else(|| panic!("no handler for {}", ft.id));
    h.process(&path)
}

fn image_dims(p: &PreviewData) -> (u32, u32) {
    match p {
        PreviewData::Image(bytes) => {
            let img = image::load_from_memory(bytes).expect("decodable preview");
            (img.width(), img.height())
        }
        other => panic!("expected image, got {other:?}"),
    }
}

#[test]
fn svg_renders_and_extracts_text() {
    let out = process("svg/fuchs.svg");
    assert_eq!(out.metadata["width"], "100mm");
    assert_eq!(out.metadata["height"], "50mm");
    assert_eq!(out.metadata["view_box"], "0 0 200 100");
    assert_eq!(out.metadata["title"], "Fuchs Schild");
    assert!(
        out.search_text.contains("Weihnachts"),
        "{}",
        out.search_text
    );
    assert!(out.search_text.contains("fuchs"));
    let (w, h) = image_dims(&out.preview);
    assert_eq!((w, h), (1024, 512));
}

#[test]
fn svg_never_loads_external_resources() {
    let out = process("svg/external-refs.svg");
    // Renders (the rect) without touching /etc/hostname, relative files or the network.
    let PreviewData::Image(bytes) = &out.preview else {
        panic!("expected preview: {:?}", out.preview);
    };
    let img = image::load_from_memory(bytes).unwrap().to_rgba8();
    // Only the small blue rect is drawn; the area of the <image> elements stays empty.
    let px = img.get_pixel(img.width() - 1, img.height() - 1);
    assert_eq!(px[3], 0, "external image was rendered");
}

#[test]
fn broken_svg_fails_gracefully() {
    assert!(matches!(
        process("svg/broken.svg").preview,
        PreviewData::Error(_)
    ));
    assert!(matches!(
        process("svg/not-svg.svg").preview,
        PreviewData::Error(_)
    ));
}

#[test]
fn raster_images() {
    for f in ["raster/photo.png", "raster/photo.jpg", "raster/photo.webp"] {
        let out = process(f);
        assert_eq!(out.metadata["width_px"], 160, "{f}");
        assert_eq!(out.metadata["height_px"], 90, "{f}");
        assert_eq!(image_dims(&out.preview), (160, 90));
    }
    // A truncated image: metadata may still be read, the preview conversion fails centrally.
    let out = process("raster/truncated.png");
    assert!(
        kramuri::preview::to_webp(
            match &out.preview {
                PreviewData::Image(b) => b,
                _ => panic!(),
            },
            128,
            false
        )
        .is_err()
    );
}

#[test]
fn stl_binary_and_ascii() {
    for f in [
        "stl/cube-binary.stl",
        "stl/cube-binary-solid-header.stl",
        "stl/cube-ascii.stl",
    ] {
        let out = process(f);
        assert_eq!(out.metadata["triangles"], 12, "{f}");
        assert_eq!(out.metadata["size"]["x"], 20.0, "{f}");
        assert_eq!(out.metadata["size"]["y"], 20.0, "{f}");
        assert_eq!(out.metadata["size"]["z"], 10.0, "{f}");
        assert!(
            matches!(&out.preview, PreviewData::None(r) if r == "client"),
            "{f}"
        );
    }
    assert_eq!(process("stl/cube-binary.stl").metadata["format"], "binary");
    assert_eq!(
        process("stl/cube-binary-solid-header.stl").metadata["format"],
        "binary"
    );
    let ascii = process("stl/cube-ascii.stl");
    assert_eq!(ascii.metadata["format"], "ascii");
    assert_eq!(ascii.metadata["name"], "Wuerfel");
    assert_eq!(
        process("stl/cube-binary.stl").metadata["name"],
        "Kramuri cube"
    );
    assert!(matches!(
        process("stl/broken.stl").preview,
        PreviewData::Error(_)
    ));
}

#[test]
fn threemf_thumbnail_via_rels() {
    let out = process("3mf/with-thumbnail.3mf");
    assert_eq!(image_dims(&out.preview), (128, 128));
    assert_eq!(out.metadata["metadata"]["Title"], "Fuchs Anhänger");
    assert!(out.search_text.contains("Fuchs Anhänger"));

    let out = process("3mf/without-thumbnail.3mf");
    assert!(matches!(&out.preview, PreviewData::None(r) if r == "client"));
    assert_eq!(out.metadata["metadata"]["Designer"], "Kramuri Test");
}

#[test]
fn step_header() {
    let out = process("step/bracket.step");
    assert_eq!(out.metadata["description"][0], "Halterung für Regal");
    assert_eq!(out.metadata["name"], "bracket.step");
    assert_eq!(out.metadata["authors"][0], "Alex Beispiel");
    assert_eq!(out.metadata["organizations"][0], "Werkstatt Über GmbH");
    assert_eq!(out.metadata["originating_system"], "FreeCAD 0.21");
    assert!(matches!(out.preview, PreviewData::None(_)));
    assert!(out.search_text.contains("Alex Beispiel"));
    let bad = process("step/not-step.stp");
    assert!(bad.metadata.get("error").is_some());
}

#[test]
fn gcode_slicers() {
    let p = process("gcode/prusaslicer.gcode");
    assert_eq!(p.metadata["slicer"], "PrusaSlicer");
    assert_eq!(p.metadata["slicer_version"], "2.7.1+linux-x64-GTK3");
    assert_eq!(p.metadata["print_time_s"], 3723);
    assert_eq!(p.metadata["filament_g"], 12.03);
    assert_eq!(p.metadata["filament_type"], "PETG");
    assert_eq!(p.metadata["layer_height_mm"], 0.2);
    assert_eq!(p.metadata["printer_model"], "MK4");
    // Largest thumbnail wins.
    assert_eq!(image_dims(&p.preview), (220, 124));

    let o = process("gcode/orcaslicer.gcode");
    assert_eq!(o.metadata["slicer"], "OrcaSlicer");
    assert_eq!(o.metadata["print_time_s"], 2710);
    assert_eq!(o.metadata["layer_height_mm"], 0.16);
    assert_eq!(o.metadata["printer_model"], "Bambu Lab X1 Carbon");
    assert_eq!(image_dims(&o.preview), (220, 124));

    let c = process("gcode/cura.gcode");
    assert_eq!(c.metadata["slicer"], "Cura");
    assert_eq!(c.metadata["slicer_version"], "5.4.0");
    assert_eq!(c.metadata["print_time_s"], 3723);
    assert_eq!(c.metadata["filament_mm"], 1520.0);
    assert_eq!(c.metadata["layer_height_mm"], 0.12);

    let plain = process("gcode/plain.nc");
    assert!(matches!(&plain.preview, PreviewData::None(r) if r == "no_thumbnail"));
}

#[test]
fn freecad_document() {
    let out = process("freecad/with-thumbnail.FCStd");
    let props = &out.metadata["properties"];
    assert_eq!(props["Label"], "Box");
    assert_eq!(props["Comment"], "Deckel mit Scharnier");
    assert_eq!(props["License"], "CC-BY-SA 4.0");
    assert_eq!(
        props["LicenseURL"],
        "https://creativecommons.org/licenses/by-sa/4.0/"
    );
    assert_eq!(props["CreatedBy"], "Kramuri Test");
    // Object labels are not document properties.
    assert!(props.get("FileName").is_none());
    assert_eq!(out.metadata["program_version"], "0.21R33771 (Git)");
    assert!(out.search_text.contains("Deckel"));
    assert!(out.search_text.contains("Boden"));
    assert_eq!(image_dims(&out.preview), (128, 128));

    let out = process("freecad/without-thumbnail.FCStd");
    assert!(matches!(&out.preview, PreviewData::None(r) if r == "no_thumbnail"));
    assert_eq!(out.metadata["properties"]["Label"], "Halter");

    assert!(matches!(
        process("freecad/broken.FCStd").preview,
        PreviewData::Error(_)
    ));
}

#[test]
fn lightburn_project_without_thumbnail() {
    let path = fixture("lightburn/no-thumbnail.lbrn2");
    let ft = registry().detect(&path, None);
    assert_eq!((ft.id.as_str(), ft.category.as_str()), ("lbrn2", "vector"));
    let out = process("lightburn/no-thumbnail.lbrn2");
    assert_eq!(out.metadata["layers"][0]["name"], "Gravur Birke");
    assert_eq!(out.metadata["shapes"]["Rect"], 1);
    assert!(matches!(&out.preview, PreviewData::None(r) if r == "no_thumbnail"));
    assert!(matches!(
        process("lightburn/broken.lbrn2").preview,
        PreviewData::Error(_)
    ));
}

#[test]
fn dxf_geometry_is_rendered() {
    let out = process("dxf/bracket.dxf");
    assert_eq!(out.metadata["units"], "mm");
    // Rectangle 100 x 40 with a half-circle bulge on the right (radius 20).
    assert_eq!(out.metadata["size"]["x"], 120.0);
    assert_eq!(out.metadata["size"]["y"], 40.0);
    assert_eq!(out.metadata["entities"]["INSERT"], 1);
    assert_eq!(out.metadata["texts"][0], "Halter Links");
    assert!(out.search_text.contains("Bohrung"));
    let (w, h) = image_dims(&out.preview);
    assert_eq!(w, 1024);
    assert!(h > 300 && h < 400, "{h}");
    assert!(matches!(
        process("dxf/binary.dxf").preview,
        PreviewData::Error(_)
    ));
}

#[test]
fn every_handler_type_is_registered() {
    for t in [
        "svg", "png", "jpeg", "webp", "stl", "3mf", "step", "gcode", "fcstd", "lbrn2", "lbrn",
        "dxf",
    ] {
        assert!(registry().file_type(t).is_some(), "{t}");
        assert!(handler_for(t).is_some(), "{t}");
    }
}
