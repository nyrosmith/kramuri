mod common;

use axum::body::Body;
use axum::http::Request;
use common::{TestApp, write};
use kramuri::library::grouping::Strategy;

fn v(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[tokio::test]
async fn stem_default_makes_one_design_per_unrelated_file() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    for i in 0..5 {
        write(&root.join(format!("svgs/motiv{i}.svg")), b"<svg/>");
    }
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 5);
}

#[tokio::test]
async fn folder_opt_in_groups_direct_children_only() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("Schachtel/boden.svg"), b"<svg/>");
    write(&root.join("Schachtel/deckel.svg"), b"<svg/>");
    write(&root.join("Schachtel/foto.jpg"), b"j");
    write(&root.join("Schachtel/alt/v1.svg"), b"<svg/>");
    let lib = app.add_library("lib", &root, Strategy::Folder).await;
    app.scan(lib).await;
    assert_eq!(
        app.designs().await,
        vec![
            (
                "Schachtel".into(),
                v(&[
                    "lib:Schachtel/boden.svg",
                    "lib:Schachtel/deckel.svg",
                    "lib:Schachtel/foto.jpg"
                ])
            ),
            ("alt".into(), v(&["lib:Schachtel/alt/v1.svg"])),
        ]
    );
}

#[tokio::test]
async fn per_folder_override_and_strategy_change_regroup() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("projekte/box/a.svg"), b"<svg/>");
    write(&root.join("projekte/box/b.svg"), b"<svg/>");
    write(&root.join("einzeln/x.svg"), b"<svg/>");
    write(&root.join("einzeln/y.svg"), b"<svg/>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 4);
    let a = app.design_of("projekte/box/a.svg").await;
    app.add_tag(a, "kiste").await;

    // Folder strategy for "projekte" (applies to subfolders).
    let resp = app
        .request(
            Request::put(format!("/api/libraries/{lib}/folder-grouping"))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"folder":"projekte","grouping":"folder"}"#))
                .unwrap(),
        )
        .await;
    assert!(resp.status().is_success());
    assert_eq!(
        app.designs().await,
        vec![
            (
                "box".into(),
                v(&["lib:projekte/box/a.svg", "lib:projekte/box/b.svg"])
            ),
            ("x".into(), v(&["lib:einzeln/x.svg"])),
            ("y".into(), v(&["lib:einzeln/y.svg"])),
        ]
    );
    // The tag of the absorbed design survives on the merged one.
    let boxd = app.design_of("projekte/box/a.svg").await;
    assert_eq!(app.tags(boxd).await, vec!["kiste"]);

    // Back to stem: the folder design splits again; tags are carried along.
    let resp = app
        .request(
            Request::put(format!("/api/libraries/{lib}/folder-grouping"))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"folder":"projekte","grouping":null}"#))
                .unwrap(),
        )
        .await;
    assert!(resp.status().is_success());
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 4);
    let a = app.design_of("projekte/box/a.svg").await;
    let b = app.design_of("projekte/box/b.svg").await;
    assert_ne!(a, b);
    assert_eq!(app.tags(a).await, vec!["kiste"]);
    assert_eq!(app.tags(b).await, vec!["kiste"]);
}

#[tokio::test]
async fn manual_assignments_survive_rescan_and_regroup() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("fuchs.svg"), b"<svg/>");
    write(&root.join("fuchs.lbrn2"), b"l");
    write(&root.join("foto-vom-fuchs.jpg"), b"j");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let fuchs = app.design_of("fuchs.svg").await;
    let foto = app.design_of("foto-vom-fuchs.jpg").await;
    assert_ne!(fuchs, foto);

    // Merge the photo into the fox design, split the lightburn file out.
    kramuri::design::merge(&app.state, &[fuchs, foto], fuchs)
        .await
        .unwrap();
    let lb = app.file_id("fuchs.lbrn2").await;
    let split = kramuri::design::split(&app.state, fuchs, &[lb], false)
        .await
        .unwrap();
    assert_eq!(split.len(), 1);

    let expected = vec![
        (
            "fuchs".into(),
            v(&["lib:foto-vom-fuchs.jpg", "lib:fuchs.svg"]),
        ),
        ("fuchs".into(), v(&["lib:fuchs.lbrn2"])),
    ];
    assert_eq!(app.designs().await, expected);

    // Rescan: unchanged.
    app.scan(lib).await;
    assert_eq!(app.designs().await, expected);

    // Strategy change: manual assignments untouched.
    let resp = app
        .request(
            Request::patch(format!("/api/libraries/{lib}"))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"grouping":"folder"}"#))
                .unwrap(),
        )
        .await;
    assert!(resp.status().is_success());
    assert_eq!(app.designs().await, expected);

    // New files are still grouped by the strategy (now: folder).
    write(&root.join("neu.svg"), b"<svg>n</svg>");
    write(&root.join("neu.png"), b"p");
    app.scan(lib).await;
    let neu = app.design_of("neu.svg").await;
    assert_eq!(app.design_of("neu.png").await, neu);
}

#[tokio::test]
async fn new_file_joins_existing_group() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("fuchs.svg"), b"<svg/>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let d = app.design_of("fuchs.svg").await;
    write(&root.join("FUCHS.jpg"), b"j");
    app.scan(lib).await;
    assert_eq!(app.design_of("FUCHS.jpg").await, d);
}

#[tokio::test]
async fn designs_can_span_libraries() {
    let app = TestApp::new().await;
    let a = app.lib_dir("a");
    let b = app.lib_dir("b");
    write(&a.join("fuchs.svg"), b"<svg/>");
    write(&b.join("fuchs.3mf"), b"PK");
    let la = app.add_library("a", &a, Strategy::Stem).await;
    let lb = app.add_library("b", &b, Strategy::Stem).await;
    app.scan(la).await;
    app.scan(lb).await;
    // Same stem, different libraries: separate designs by default.
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 2);
    let d1 = app.design_of("fuchs.svg").await;
    let d2 = app.design_of("fuchs.3mf").await;
    kramuri::design::merge(&app.state, &[d1, d2], d1)
        .await
        .unwrap();
    app.scan(la).await;
    app.scan(lb).await;
    assert_eq!(
        app.designs().await,
        vec![("fuchs".into(), v(&["a:fuchs.svg", "b:fuchs.3mf"]))]
    );
}

#[tokio::test]
async fn freecad_exports_join_their_document() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("cad/StockBuddy.FCStd"), b"PK");
    write(
        &root.join("cad/StockBuddy-Body.stl"),
        b"solid a\nendsolid a\n",
    );
    write(
        &root.join("cad/StockBuddy-Deckel.stl"),
        b"solid b\nendsolid b\n",
    );
    write(&root.join("cad/Box-Body.stl"), b"solid c\nendsolid c\n");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let doc = app.design_of("cad/StockBuddy.FCStd").await;
    assert_eq!(app.design_of("cad/StockBuddy-Body.stl").await, doc);
    assert_ne!(app.design_of("cad/StockBuddy-Deckel.stl").await, doc);

    // The document appears after its export was indexed: the export moves over, its tags too.
    let box_stl = app.design_of("cad/Box-Body.stl").await;
    app.add_tag(box_stl, "werkstatt").await;
    write(&root.join("cad/Box.FCStd"), b"PK2");
    app.scan(lib).await;
    let box_doc = app.design_of("cad/Box.FCStd").await;
    assert_eq!(app.design_of("cad/Box-Body.stl").await, box_doc);
    assert_eq!(app.tags(box_doc).await, vec!["werkstatt"]);
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 3);
}

#[tokio::test]
async fn tree_merges_subfolders_and_follows_new_files() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("Pack/Pack/Tanker/tanker.dxf"), b"d");
    write(&root.join("Pack/Pack/Tanker/Instructions/001.jpg"), b"j1");
    write(&root.join("Pack/Pack/Gol/gol.dxf"), b"d2");
    write(&root.join("Pack/Pack/Kombi/Manual/001.jpg"), b"j2");
    write(&root.join("Pack/Pack/Kombi/Manual/002.jpg"), b"j3");
    let lib = app.add_library("lib", &root, Strategy::Tree).await;
    app.scan(lib).await;
    assert_eq!(
        app.designs().await,
        vec![
            ("Gol".into(), v(&["lib:Pack/Pack/Gol/gol.dxf"])),
            (
                "Manual".into(),
                v(&[
                    "lib:Pack/Pack/Kombi/Manual/001.jpg",
                    "lib:Pack/Pack/Kombi/Manual/002.jpg"
                ])
            ),
            (
                "Tanker".into(),
                v(&[
                    "lib:Pack/Pack/Tanker/Instructions/001.jpg",
                    "lib:Pack/Pack/Tanker/tanker.dxf"
                ])
            ),
        ]
    );
    let lib_json = app.get_json(&format!("/api/libraries/{lib}")).await;
    assert_eq!(lib_json["grouping"], "tree");

    // A file appearing in Kombi/ pulls its Manual/ into the Kombi design.
    let manual = app.design_of("Pack/Pack/Kombi/Manual/001.jpg").await;
    app.add_tag(manual, "anleitung").await;
    write(&root.join("Pack/Pack/Kombi/kombi.dxf"), b"d3");
    app.scan(lib).await;
    let kombi = app.design_of("Pack/Pack/Kombi/kombi.dxf").await;
    assert_eq!(app.design_of("Pack/Pack/Kombi/Manual/002.jpg").await, kombi);
    assert_eq!(app.tags(kombi).await, vec!["anleitung".to_string()]);
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 3);
}

#[tokio::test]
async fn grouping_preview_for_new_and_existing_libraries() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    for car in ["Gol", "Kombi"] {
        write(&root.join(format!("Pack/{car}/{car}.dxf")), b"d");
        write(&root.join(format!("Pack/{car}/Render.jpg")), b"j");
        for p in 1..=4 {
            write(
                &root.join(format!("Pack/{car}/Manual/{p:03}.jpg")),
                format!("{car}{p}").as_bytes(),
            );
        }
    }
    write(&root.join(".hidden/x.svg"), b"<svg/>");
    let post = |body: String| {
        Request::post("/api/libraries/grouping-preview")
            .header("content-type", "application/json")
            .body(Body::from(body))
            .unwrap()
    };
    let resp = app
        .request(post(format!(
            r#"{{"root_path":{:?}}}"#,
            root.display().to_string()
        )))
        .await;
    assert!(resp.status().is_success());
    let p = common::body_json(resp).await;
    assert_eq!(p["files"], 12, "ignored folders are left out");
    assert_eq!(p["recommended"], "auto");
    assert_eq!(option(&p, "tree")["designs"], 2);
    assert_eq!(option(&p, "auto")["designs"], 2);
    // Nothing was created.
    assert_eq!(
        app.count("SELECT COUNT(*) FROM library WHERE kind = 'external'")
            .await,
        0
    );

    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let resp = app
        .request(post(format!(
            r#"{{"library_id":{lib},"folder":"Pack/Gol"}}"#
        )))
        .await;
    let p = common::body_json(resp).await;
    assert_eq!(p["files"], 6);
    assert_eq!(option(&p, "tree")["designs"], 1);
    assert_eq!(option(&p, "whole")["designs"], 1);
    assert_eq!(option(&p, "stem")["designs"], 6);
}

fn option<'a>(preview: &'a serde_json::Value, strategy: &str) -> &'a serde_json::Value {
    preview["options"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["strategy"] == strategy)
        .unwrap()
}

#[tokio::test]
async fn auto_detects_projects_and_folder_corrections_stick() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    // Flat project, nested project, collection of projects.
    write(&root.join("Bicycle/bicycle_3mm.dxf"), b"b1");
    write(&root.join("Bicycle/bicycle_3mm.cdr"), b"b2");
    write(&root.join("Bicycle/photo.jpg"), b"b3");
    write(&root.join("Tie/Fotos/1.jpg"), b"t1");
    write(&root.join("Tie/High_detail_Tie/tie.dxf"), b"t2");
    for (i, f) in ["Pluto", "Goofy", "Mickey"].iter().enumerate() {
        write(
            &root.join(format!("Disney/{f}/{f}.pdf")),
            format!("d{i}").as_bytes(),
        );
        write(
            &root.join(format!("Disney/{f}/Corel Draw/{f}.cdr")),
            format!("c{i}").as_bytes(),
        );
    }
    let lib = app.add_library("lib", &root, Strategy::Auto).await;
    app.scan(lib).await;
    let names: Vec<String> = app.designs().await.into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, v(&["Bicycle", "Goofy", "Mickey", "Pluto", "Tie"]));
    let lib_json = app.get_json(&format!("/api/libraries/{lib}")).await;
    assert_eq!(lib_json["grouping"], "auto");

    // Correction from a design page: Disney is one design after all.
    let file = app.file_id("Disney/Pluto/Pluto.pdf").await;
    let resp = app
        .request(
            Request::put(format!("/api/libraries/{lib}/folder-grouping"))
                .header("content-type", "application/json")
                .body(Body::from(format!(
                    r#"{{"folder":"Disney","grouping":"whole","file_id":{file}}}"#
                )))
                .unwrap(),
        )
        .await;
    assert!(resp.status().is_success());
    let body = common::body_json(resp).await;
    let disney = app.design_of("Disney/Goofy/Corel Draw/Goofy.cdr").await;
    assert_eq!(body["design_id"], disney);
    assert_eq!(app.design_of("Disney/Pluto/Pluto.pdf").await, disney);

    // Survives a rescan with new files.
    write(&root.join("Disney/Donald/Donald.pdf"), b"d9");
    app.scan(lib).await;
    assert_eq!(app.design_of("Disney/Donald/Donald.pdf").await, disney);

    // `whole` is not allowed as library default.
    let resp = app
        .request(
            Request::patch(format!("/api/libraries/{lib}"))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"grouping":"whole"}"#))
                .unwrap(),
        )
        .await;
    assert_eq!(resp.status(), 400);
}

#[tokio::test]
async fn fix_dialog_origin_diff_split_and_unpin() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    for f in ["fuchs.svg", "Fuchs.lbrn2", "hase.svg", "hase_3mm.dxf"] {
        write(&root.join(format!("Mix/{f}")), f.as_bytes());
    }
    let lib = app.add_library("lib", &root, Strategy::Auto).await;
    app.scan(lib).await;
    let mix = app.design_of("Mix/fuchs.svg").await;
    assert_eq!(app.design_of("Mix/hase.svg").await, mix);

    // Why: project folder under the library default.
    let d = app.get_json(&format!("/api/designs/{mix}")).await;
    assert_eq!(d["origin"]["kind"], "tree");
    assert_eq!(d["origin"]["folder"], "Mix");
    assert_eq!(d["origin"]["strategy"], "auto");
    assert!(d["origin"]["rule_folder"].is_null());

    // Before/after for "by file name" on the folder; nothing is written.
    let resp = app
        .request(
            Request::post(format!("/api/libraries/{lib}/folder-grouping/diff"))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"folder":"Mix","grouping":"stem"}"#))
                .unwrap(),
        )
        .await;
    assert!(resp.status().is_success());
    let diff = common::body_json(resp).await;
    assert_eq!(diff["before_total"], 1);
    assert_eq!(diff["after_total"], 3);
    assert_eq!(diff["before"][0]["changed"], true);
    assert_eq!(app.design_of("Mix/hase.svg").await, mix);

    // Split suggestion by name: thickness and case ignored.
    let s = app
        .get_json(&format!("/api/designs/{mix}/split-preview"))
        .await;
    let groups = s["by_name"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    let ids: Vec<Vec<i64>> = groups
        .iter()
        .map(|g| {
            g["file_ids"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_i64().unwrap())
                .collect()
        })
        .collect();
    let resp = app
        .request(
            Request::post(format!("/api/designs/{mix}/split"))
                .header("content-type", "application/json")
                .body(Body::from(serde_json::json!({ "groups": ids }).to_string()))
                .unwrap(),
        )
        .await;
    assert!(resp.status().is_success());
    let fuchs = app.design_of("Mix/fuchs.svg").await;
    let hase = app.design_of("Mix/hase.svg").await;
    assert_ne!(fuchs, hase);
    assert!(fuchs == mix || hase == mix);
    assert_eq!(app.design_of("Mix/hase_3mm.dxf").await, hase);

    // Back to automatic: the hare files rejoin the project folder design.
    let moved = if hase == mix { fuchs } else { hase };
    let moved_files: Vec<i64> = if moved == hase {
        vec![
            app.file_id("Mix/hase.svg").await,
            app.file_id("Mix/hase_3mm.dxf").await,
        ]
    } else {
        vec![
            app.file_id("Mix/fuchs.svg").await,
            app.file_id("Mix/Fuchs.lbrn2").await,
        ]
    };
    let resp = app
        .request(
            Request::post(format!("/api/designs/{moved}/unpin"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({ "file_ids": moved_files }).to_string(),
                ))
                .unwrap(),
        )
        .await;
    assert!(resp.status().is_success());
    assert_eq!(common::body_json(resp).await["design_id"], mix);
    assert_eq!(app.design_of("Mix/hase.svg").await, mix);
    assert_eq!(app.design_of("Mix/fuchs.svg").await, mix);
}

#[tokio::test]
async fn neighbours_within_one_folder_similar_names_first() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    for f in [
        "Tiere/Fuchs/fuchs.svg",
        "Tiere/Fuchs/Fotos/1.jpg",
        "Tiere/fuchs-anleitung.pdf",
        "Tiere/Hase/hase.svg",
        "Tiere/Hase/Fotos/2.jpg",
        "Andere/fuchs.dxf",
    ] {
        write(&root.join(f), f.as_bytes());
    }
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let fuchs = app.design_of("Tiere/Fuchs/fuchs.svg").await;
    let n = app
        .get_json(&format!("/api/designs/{fuchs}/neighbours"))
        .await;
    let got: Vec<(String, String, bool)> = n
        .as_array()
        .unwrap()
        .iter()
        .map(|x| {
            (
                x["folder"].as_str().unwrap().to_string(),
                x["relation"].as_str().unwrap().to_string(),
                x["similar"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            ("Tiere".into(), "parent".into(), true),
            ("Tiere/Fuchs/Fotos".into(), "child".into(), false),
            ("Tiere/Hase".into(), "sibling".into(), false),
        ]
    );
}
