//! Generates the synthetic test fixtures under `tests/fixtures/synthetic/`.
//! Built from the public format specifications, not from real files:
//! run `cargo run --example gen_fixtures` and commit the output.

use std::io::Write;
use std::path::{Path, PathBuf};

use base64::Engine;
use image::{ImageFormat, Rgba, RgbaImage};
use zip::write::SimpleFileOptions;

fn out_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/synthetic")
}

fn write(rel: &str, data: &[u8]) {
    let p = out_dir().join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

/// Simple gradient test image.
fn picture(w: u32, h: u32, seed: u8) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        Rgba([
            (x * 255 / w.max(1)) as u8 ^ seed,
            (y * 255 / h.max(1)) as u8,
            seed.wrapping_mul(3),
            255,
        ])
    })
}

fn encode(img: &RgbaImage, format: ImageFormat) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    match format {
        ImageFormat::Jpeg => image::DynamicImage::ImageRgba8(img.clone())
            .to_rgb8()
            .write_to(&mut buf, format)
            .unwrap(),
        _ => img.write_to(&mut buf, format).unwrap(),
    }
    buf.into_inner()
}

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in entries {
        w.start_file(*name, SimpleFileOptions::default()).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn cube_triangles() -> Vec<[[f32; 3]; 3]> {
    let (a, b) = (0.0f32, 20.0f32);
    let v = |x, y, z| [x, y, z];
    let quads = [
        [v(a, a, a), v(b, a, a), v(b, b, a), v(a, b, a)],
        [v(a, a, b), v(b, a, b), v(b, b, b), v(a, b, b)],
        [v(a, a, a), v(b, a, a), v(b, a, b), v(a, a, b)],
        [v(a, b, a), v(b, b, a), v(b, b, b), v(a, b, b)],
        [v(a, a, a), v(a, b, a), v(a, b, b), v(a, a, b)],
        [v(b, a, a), v(b, b, a), v(b, b, b), v(b, a, b)],
    ];
    let mut out = Vec::new();
    for q in quads {
        out.push([q[0], q[1], q[2]]);
        out.push([q[0], q[2], q[3]]);
    }
    // Make it 20 x 20 x 10 so the axes are distinguishable.
    for t in &mut out {
        for p in t.iter_mut() {
            p[2] /= 2.0;
        }
    }
    out
}

fn stl_binary(header: &[u8], tris: &[[[f32; 3]; 3]]) -> Vec<u8> {
    let mut out = vec![0u8; 80];
    out[..header.len()].copy_from_slice(header);
    out.extend((tris.len() as u32).to_le_bytes());
    for t in tris {
        out.extend([0u8; 12]); // normal
        for p in t {
            for c in p {
                out.extend(c.to_le_bytes());
            }
        }
        out.extend([0u8; 2]);
    }
    out
}

fn stl_ascii(name: &str, tris: &[[[f32; 3]; 3]]) -> Vec<u8> {
    let mut s = format!("solid {name}\n");
    for t in tris {
        s.push_str("  facet normal 0 0 0\n    outer loop\n");
        for p in t {
            s.push_str(&format!("      vertex {} {} {}\n", p[0], p[1], p[2]));
        }
        s.push_str("    endloop\n  endfacet\n");
    }
    s.push_str(&format!("endsolid {name}\n"));
    s.into_bytes()
}

const MODEL_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
  <metadata name="Title">Fuchs Anhänger</metadata>
  <metadata name="Designer">Kramuri Test</metadata>
  <metadata name="Application">Synthetic</metadata>
  <resources>
    <object id="1" type="model">
      <mesh>
        <vertices>
          <vertex x="0" y="0" z="0"/><vertex x="10" y="0" z="0"/><vertex x="0" y="10" z="0"/><vertex x="0" y="0" z="10"/>
        </vertices>
        <triangles>
          <triangle v1="0" v2="2" v3="1"/><triangle v1="0" v2="1" v3="3"/><triangle v1="0" v2="3" v3="2"/><triangle v1="1" v2="2" v3="3"/>
        </triangles>
      </mesh>
    </object>
  </resources>
  <build><item objectid="1"/></build>
</model>
"#;

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
  <Default Extension="png" ContentType="image/png"/>
</Types>
"#;

fn rels(with_thumbnail: bool) -> String {
    let thumb = if with_thumbnail {
        r#"<Relationship Target="/Metadata/custom_thumb.png" Id="rel1" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail"/>"#
    } else {
        ""
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Target="/3D/3dmodel.model" Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel"/>
  {thumb}
</Relationships>
"#
    )
}

fn gcode_thumbnail_block(tag: &str, w: u32, h: u32, data: &[u8]) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(data);
    let mut s = format!("; {tag} begin {w}x{h} {}\n", b64.len());
    for chunk in b64.as_bytes().chunks(78) {
        s.push_str(&format!("; {}\n", std::str::from_utf8(chunk).unwrap()));
    }
    s.push_str(&format!("; {tag} end\n;\n"));
    s
}

fn freecad_document(label: &str, comment: &str, objects: &[&str]) -> String {
    let mut object_data = String::new();
    for o in objects {
        object_data.push_str(&format!(
            r#"        <Object name="{o}Obj">
            <Properties Count="2" TransientCount="0">
                <Property name="Label" type="App::PropertyString" status="134217728">
                    <String value="{o}"/>
                </Property>
                <Property name="Placement" type="App::PropertyPlacement">
                    <PropertyPlacement Px="0" Py="0" Pz="0" Q0="0" Q1="0" Q2="0" Q3="1" A="0" Ox="0" Oy="0" Oz="1"/>
                </Property>
            </Properties>
        </Object>
"#
        ));
    }
    format!(
        r#"<?xml version='1.0' encoding='utf-8'?>
<!--
 FreeCAD Document, see https://www.freecad.org for more information...
-->
<Document SchemaVersion="4" ProgramVersion="0.21R33771 (Git)" FileVersion="1" StringHasher="1">
    <Properties Count="6" TransientCount="0">
        <Property name="Comment" type="App::PropertyString" status="1">
            <String value="{comment}"/>
        </Property>
        <Property name="CreatedBy" type="App::PropertyString" status="1">
            <String value="Kramuri Test"/>
        </Property>
        <Property name="Label" type="App::PropertyString" status="1">
            <String value="{label}"/>
        </Property>
        <Property name="License" type="App::PropertyString" status="1">
            <String value="CC-BY-SA 4.0"/>
        </Property>
        <Property name="LicenseURL" type="App::PropertyString" status="1">
            <String value="https://creativecommons.org/licenses/by-sa/4.0/"/>
        </Property>
        <Property name="FileName" type="App::PropertyString" status="1">
            <String value="/home/test/{label}.FCStd"/>
        </Property>
    </Properties>
    <Objects Count="{n}" Dependencies="1">
    </Objects>
    <ObjectData Count="{n}">
{object_data}    </ObjectData>
</Document>
"#,
        n = objects.len()
    )
}

fn main() {
    let dir = out_dir();
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // SVG
    write(
        "svg/fuchs.svg",
        br##"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="50mm" viewBox="0 0 200 100">
  <title>Fuchs Schild</title>
  <rect x="5" y="5" width="190" height="90" rx="10" fill="none" stroke="#c00" stroke-width="2"/>
  <path d="M40 80 L60 20 L80 80 Z" fill="#e67e22"/>
  <text x="100" y="60" font-size="20">Weihnachts<tspan>fuchs</tspan></text>
</svg>
"##,
    );
    write(
        "svg/external-refs.svg",
        br##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="64" height="64">
  <image href="/etc/hostname" width="64" height="64"/>
  <image xlink:href="https://example.invalid/tracker.png" width="64" height="64"/>
  <image href="../raster/photo.png" width="64" height="64"/>
  <image href="tests/fixtures/synthetic/raster/photo.png" width="64" height="64"/>
  <rect width="10" height="10" fill="blue"/>
</svg>
"##,
    );
    write(
        "svg/broken.svg",
        b"<svg xmlns=\"http://www.w3.org/2000/svg\"><rect",
    );
    write("svg/not-svg.svg", b"<html><body>nope</body></html>");

    // Raster images
    let pic = picture(160, 90, 7);
    write("raster/photo.png", &encode(&pic, ImageFormat::Png));
    write("raster/photo.jpg", &encode(&pic, ImageFormat::Jpeg));
    write("raster/photo.webp", &encode(&pic, ImageFormat::WebP));
    write(
        "raster/truncated.png",
        &encode(&pic, ImageFormat::Png)[..60],
    );

    // STL
    let tris = cube_triangles();
    write("stl/cube-binary.stl", &stl_binary(b"Kramuri cube", &tris));
    // Binary STL whose header starts with "solid" (common exporter quirk).
    write(
        "stl/cube-binary-solid-header.stl",
        &stl_binary(b"solid exported by some CAD", &tris),
    );
    write("stl/cube-ascii.stl", &stl_ascii("Wuerfel", &tris));
    write("stl/broken.stl", b"this is not an stl file at all");

    // 3MF
    let thumb = encode(&picture(128, 128, 42), ImageFormat::Png);
    write(
        "3mf/with-thumbnail.3mf",
        &zip(&[
            ("[Content_Types].xml", CONTENT_TYPES.as_bytes()),
            ("_rels/.rels", rels(true).as_bytes()),
            ("3D/3dmodel.model", MODEL_XML.as_bytes()),
            ("Metadata/custom_thumb.png", &thumb),
        ]),
    );
    write(
        "3mf/without-thumbnail.3mf",
        &zip(&[
            ("[Content_Types].xml", CONTENT_TYPES.as_bytes()),
            ("_rels/.rels", rels(false).as_bytes()),
            ("3D/3dmodel.model", MODEL_XML.as_bytes()),
        ]),
    );

    // STEP (ISO 10303-21 header)
    write(
        "step/bracket.step",
        br#"ISO-10303-21;
HEADER;
/* Generated by a synthetic fixture script */
FILE_DESCRIPTION(('Halterung f\X\FCr Regal','Rev B'),'2;1');
FILE_NAME('bracket.step','2024-03-01T10:00:00',('Alex Beispiel'),('Werkstatt \X2\00DC\X0\ber GmbH'),
  'Synthetic Preprocessor 1.0','FreeCAD 0.21','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));
ENDSEC;
DATA;
#1=CARTESIAN_POINT('',(0.,0.,0.));
ENDSEC;
END-ISO-10303-21;
"#,
    );
    write("step/not-step.stp", b"garbage");

    // G-Code
    let small = encode(&picture(16, 16, 1), ImageFormat::Png);
    let big = encode(&picture(220, 124, 2), ImageFormat::Png);
    let mut prusa = String::from(
        "; generated by PrusaSlicer 2.7.1+linux-x64-GTK3 on 2024-01-05 at 10:00:00 UTC\n\n;\n",
    );
    prusa.push_str(&gcode_thumbnail_block("thumbnail", 16, 16, &small));
    prusa.push_str(&gcode_thumbnail_block("thumbnail", 220, 124, &big));
    prusa.push_str("M73 P0 R62\nG28\nG1 X10 Y10 E1\n");
    prusa.push_str("; filament used [mm] = 4012.34\n; filament used [g] = 12.03\n");
    prusa.push_str(
        "; estimated printing time (normal mode) = 1h 2m 3s\n\n; prusaslicer_config = begin\n",
    );
    prusa.push_str("; filament_type = PETG\n; layer_height = 0.2\n; nozzle_diameter = 0.4\n; printer_model = MK4\n; prusaslicer_config = end\n");
    write("gcode/prusaslicer.gcode", prusa.as_bytes());

    let mut orca = String::from(
        "; HEADER_BLOCK_START\n; generated by OrcaSlicer 2.0.0 on 2024-02-01 at 09:00:00\n; total layer number: 50\n; HEADER_BLOCK_END\n\n",
    );
    orca.push_str("; THUMBNAIL_BLOCK_START\n");
    orca.push_str(&gcode_thumbnail_block("thumbnail", 220, 124, &big));
    orca.push_str("; THUMBNAIL_BLOCK_END\n\n");
    orca.push_str("; filament used [g] = 8.5\n; estimated printing time (normal mode) = 45m 10s\n");
    orca.push_str("; CONFIG_BLOCK_START\n; layer_height = 0.16\n; filament_type = PLA\n; printer_model = Bambu Lab X1 Carbon\n; nozzle_diameter = 0.4\n; CONFIG_BLOCK_END\n");
    write("gcode/orcaslicer.gcode", orca.as_bytes());

    let mut cura =
        String::from(";FLAVOR:Marlin\n;TIME:3723\n;Filament used: 1.52m\n;Layer height: 0.12\n");
    cura.push_str(&gcode_thumbnail_block("thumbnail", 220, 124, &big));
    cura.push_str(";Generated with Cura_SteamEngine 5.4.0\nG28\n");
    write("gcode/cura.gcode", cura.as_bytes());
    write(
        "gcode/plain.nc",
        b"G21\nG90\nG0 X0 Y0\nM3 S1000\nG1 X10 F300\nM5\n",
    );

    // FreeCAD (structure after the FreeCAD sources: Document.xml + thumbnails/Thumbnail.png)
    let fc_thumb = encode(&picture(128, 128, 99), ImageFormat::Png);
    let doc = freecad_document("Box", "Deckel mit Scharnier", &["Deckel", "Boden"]);
    write(
        "freecad/with-thumbnail.FCStd",
        &zip(&[
            ("Document.xml", doc.as_bytes()),
            (
                "GuiDocument.xml",
                b"<?xml version='1.0' encoding='utf-8'?><Document SchemaVersion=\"1\"/>",
            ),
            ("thumbnails/Thumbnail.png", &fc_thumb),
        ]),
    );
    let doc2 = freecad_document("Halter", "", &["Grundplatte"]);
    write(
        "freecad/without-thumbnail.FCStd",
        &zip(&[("Document.xml", doc2.as_bytes())]),
    );
    write("freecad/broken.FCStd", b"PK\x03\x04 truncated");

    // LightBurn: structure as in the real file tests/fixtures/real/Nutcracker2025.lbrn2.
    write(
        "lightburn/no-thumbnail.lbrn2",
        br#"<?xml version="1.0" encoding="UTF-8"?>
<LightBurnProject AppVersion="1.7.03" DeviceName="" FormatVersion="1" MaterialHeight="3">
    <CutSetting type="Scan">
        <index Value="0"/>
        <name Value="Gravur Birke"/>
        <maxPower Value="30"/>
        <speed Value="300"/>
    </CutSetting>
    <Shape Type="Rect" CutIndex="0" W="40" H="20" Cr="0"><XForm>1 0 0 1 20 10</XForm></Shape>
    <Shape Type="Ellipse" CutIndex="0" Rx="5" Ry="5"><XForm>1 0 0 1 0 0</XForm></Shape>
</LightBurnProject>
"#,
    );
    write(
        "lightburn/broken.lbrn2",
        b"synthetic placeholder, not a LightBurn project",
    );

    // DXF (ASCII, R2000): lines, a closed LWPOLYLINE with bulges, circle, text, block insert.
    write(
        "dxf/bracket.dxf",
        b"  0\nSECTION\n  2\nHEADER\n  9\n$ACADVER\n  1\nAC1015\n  9\n$INSUNITS\n 70\n     4\n  0\nENDSEC\n\
  0\nSECTION\n  2\nBLOCKS\n  0\nBLOCK\n  2\nHOLE\n  0\nCIRCLE\n  8\nBohrung\n 10\n0\n 20\n0\n 40\n2\n  0\nENDBLK\n  0\nENDSEC\n\
  0\nSECTION\n  2\nENTITIES\n\
  0\nLWPOLYLINE\n  8\nAussen\n 90\n4\n 70\n1\n 10\n0\n 20\n0\n 10\n100\n 20\n0\n 42\n1\n 10\n100\n 20\n40\n 10\n0\n 20\n40\n\
  0\nLINE\n  8\nGravur\n 10\n10\n 20\n20\n 11\n90\n 21\n20\n\
  0\nCIRCLE\n  8\nBohrung\n 10\n20\n 20\n30\n 40\n4\n\
  0\nINSERT\n  8\nBohrung\n  2\nHOLE\n 10\n80\n 20\n30\n 41\n2\n 42\n2\n\
  0\nMTEXT\n  8\nGravur\n 10\n10\n 20\n10\n  1\n{\\fArial|b1;Halter}\\PLinks\n\
  0\nENDSEC\n  0\nEOF\n",
    );
    write(
        "dxf/binary.dxf",
        b"AutoCAD Binary DXF\r\n\x1a\x00 synthetic",
    );

    write_readme(&dir);
    println!("fixtures written to {}", dir.display());
}

fn write_readme(dir: &Path) {
    std::fs::write(
        dir.join("README.md"),
        "# Synthetische Fixtures\n\nErzeugt mit `cargo run --example gen_fixtures` nach den öffentlichen \
         Formatspezifikationen – **keine** echten Dateien. Echte Dateien liegen unter `tests/fixtures/real/`.\n",
    )
    .unwrap();
}
