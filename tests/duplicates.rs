mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use common::{TestApp, body_json, write};
use kramuri::library::grouping::Strategy;
use serde_json::{Value, json};

async fn post(app: &TestApp, uri: &str, body: Value) -> (StatusCode, Value) {
    let resp = app
        .request(
            Request::post(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await;
    let status = resp.status();
    let body = if status == StatusCode::NO_CONTENT {
        Value::Null
    } else {
        body_json(resp).await
    };
    (status, body)
}

fn sorted<T: Ord>(mut v: Vec<T>) -> Vec<T> {
    v.sort();
    v
}

/// Sorted design-id sets of the entries in a section of a view.
fn section_designs(o: &Value, section: &str) -> Vec<Vec<i64>> {
    let mut v: Vec<Vec<i64>> = o[section]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            e["designs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| d["id"].as_i64().unwrap())
                .collect::<Vec<_>>()
        })
        .map(|mut d| {
            d.sort();
            d
        })
        .collect();
    v.sort();
    v
}

#[tokio::test]
async fn duplicates_overview_ignore_and_remove_copy() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("Tiere/fuchs.svg"), b"<svg>fox</svg>");
    write(&root.join("Tiere/fuchs.lbrn2"), b"laser fox");
    write(&root.join("Downloads/fuchs.svg"), b"<svg>fox</svg>");
    write(&root.join("Downloads/fuchs.lbrn2"), b"laser fox");
    write(&root.join("fuchs.svg"), b"<svg>fox</svg>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app.hash_all().await;

    let a = app.design_of("Tiere/fuchs.svg").await;
    let b = app.design_of("Downloads/fuchs.svg").await;
    let c = app.design_of("fuchs.svg").await;
    let mut ab = vec![a, b];
    ab.sort();
    let mut abc = vec![a, b, c];
    abc.sort();

    // Every design is a complete copy: a and b hold the same, c a part of it. One entry,
    // led by the lower id of the identical pair, no shared-files entries.
    let o = app.get_json("/api/duplicates").await;
    assert_eq!(o["entries"], json!([]));
    assert_eq!(section_designs(&o, "copies"), vec![abc.clone()]);
    assert_eq!(o["copies"][0]["designs"][0]["id"], json!(ab[0]));
    assert_eq!(
        app.get_json("/api/catalog").await["duplicate_groups"],
        json!(1)
    );
    let copy = o["copies"][0]["designs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == json!(b))
        .unwrap();
    assert_eq!(copy["full_copy"], json!(true));

    // The card counts the design's duplicated files.
    let found = app.get_json("/api/designs?q=status:duplikat").await;
    let card = found["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == json!(b))
        .unwrap();
    assert_eq!(card["duplicate_files"], json!(2));
    assert_eq!(copy["folder"], json!("Downloads"));

    // Ignoring the laser file: a and b are no complete copies in the open view any more,
    // they share the svg (c stays a complete copy); the laser file is ignored.
    let entry = &o["copies"][0];
    let at = entry["files"]
        .as_array()
        .unwrap()
        .iter()
        .position(|f| f["name"] == json!("fuchs.lbrn2"))
        .unwrap();
    let lbrn = json!({ "hashes": [entry["hashes"][at]] });
    let (s, _) = post(&app, "/api/duplicates/ignore", lbrn).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let o = app.get_json("/api/duplicates").await;
    assert_eq!(o["open_total"], json!(2));
    assert_eq!(section_designs(&o, "entries"), vec![ab.clone()]);
    assert_eq!(o["copies"][0]["designs"][0]["id"], json!(c));
    assert_eq!(o["ignored_total"], json!(1));
    let ignored = app.get_json("/api/duplicates?ignored=true").await;
    assert_eq!(section_designs(&ignored, "entries"), vec![ab.clone()]);

    // Removing every copy of a content is refused.
    let svg_a = app.file_id("Tiere/fuchs.svg").await;
    let svg_b = app.file_id("Downloads/fuchs.svg").await;
    let svg_c = app.file_id("fuchs.svg").await;
    let (s, _) = post(
        &app,
        "/api/duplicates/remove",
        json!({ "file_ids": [svg_a, svg_b, svg_c] }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // Removing the copy in the root: root-anchored ignore pattern, the design is gone
    // and a rescan does not bring it back (nor hides the other `fuchs.svg`).
    let (s, r) = post(
        &app,
        "/api/duplicates/remove",
        json!({ "file_ids": [svg_c] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r["designs_deleted"], json!(1));
    let l = app.get_json(&format!("/api/libraries/{lib}")).await;
    assert!(
        l["ignore_patterns"]
            .as_array()
            .unwrap()
            .contains(&json!("/fuchs.svg"))
    );
    app.scan(lib).await;
    assert_eq!(
        app.count("SELECT COUNT(*) FROM file WHERE rel_path = 'fuchs.svg'")
            .await,
        0
    );
    assert_eq!(app.file_status("Tiere/fuchs.svg").await, "present");
    assert!(root.join("fuchs.svg").exists());

    // A copy in yet another design shows the ignored content again.
    write(&root.join("Neu/fuchs.lbrn2"), b"laser fox");
    app.scan(lib).await;
    app.hash_all().await;
    let o = app.get_json("/api/duplicates").await;
    assert_eq!(o["ignored_total"], json!(0));

    // Missing files are no duplicates.
    std::fs::remove_file(root.join("Downloads/fuchs.svg")).unwrap();
    std::fs::remove_file(root.join("Downloads/fuchs.lbrn2")).unwrap();
    std::fs::remove_file(root.join("Neu/fuchs.lbrn2")).unwrap();
    app.scan(lib).await;
    let o = app.get_json("/api/duplicates").await;
    assert_eq!(o["open_total"], json!(0));
    let d = app.get_json(&format!("/api/designs/{a}")).await;
    assert!(
        d["files"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["duplicates"].as_array().unwrap().is_empty())
    );
    let found = app.get_json("/api/designs?q=status:duplikat").await;
    assert_eq!(found["total"], json!(0));

    // The exception of the removed copy goes once the file is deleted on disk.
    std::fs::remove_file(root.join("fuchs.svg")).unwrap();
    app.scan(lib).await;
    let l = app.get_json(&format!("/api/libraries/{lib}")).await;
    assert!(
        !l["ignore_patterns"]
            .as_array()
            .unwrap()
            .contains(&json!("/fuchs.svg"))
    );
    assert_eq!(
        app.count("SELECT COUNT(*) FROM duplicate_exclusion").await,
        0
    );
}

#[tokio::test]
async fn complete_copies_and_shared_files_are_separate() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("A/x.svg"), b"X");
    write(&root.join("A/own.svg"), b"only A");
    write(&root.join("B/x.svg"), b"X");
    write(&root.join("B/own.svg"), b"only B");
    write(&root.join("C/x.svg"), b"X");
    write(&root.join("D/y.svg"), b"Y");
    write(&root.join("E/y.svg"), b"Y");
    let lib = app.add_library("lib", &root, Strategy::Folder).await;
    app.scan(lib).await;
    app.hash_all().await;
    let [a, b, c, d, e] = [
        app.design_of("A/x.svg").await,
        app.design_of("B/x.svg").await,
        app.design_of("C/x.svg").await,
        app.design_of("D/y.svg").await,
        app.design_of("E/y.svg").await,
    ];

    // C is a complete copy of content in A and B; D and E are identical (one entry). A and
    // B have files of their own: they share x.svg, without C.
    let o = app.get_json("/api/duplicates").await;
    assert_eq!(o["copies_total"], json!(2));
    assert_eq!(o["entries_total"], json!(1));
    assert_eq!(o["open_total"], json!(3));
    assert_eq!(
        section_designs(&o, "copies"),
        sorted(vec![sorted(vec![a, b, c]), sorted(vec![d, e])])
    );
    assert_eq!(section_designs(&o, "entries"), vec![sorted(vec![a, b])]);
    let copy_c = o["copies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["designs"][0]["id"] == json!(c))
        .unwrap();
    assert_eq!(copy_c["designs"][0]["full_copy"], json!(true));
    assert_eq!(copy_c["designs"][1]["full_copy"], json!(false));
    assert_eq!(copy_c["wasted"], json!(1));
    assert_eq!(o["entries"][0]["wasted"], json!(1));
    assert_eq!(
        app.get_json("/api/catalog").await["duplicate_groups"],
        json!(3)
    );
    let only_a = app.get_json(&format!("/api/duplicates?design={a}")).await;
    assert_eq!(only_a["open_total"], json!(2));

    // Removing the complete copy removes the design; A and B still share x.svg.
    let (s, r) = post(
        &app,
        "/api/duplicates/remove",
        json!({ "file_ids": copy_c["designs"][0]["shared_file_ids"] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r["designs_deleted"], json!(1));
    let o = app.get_json("/api/duplicates").await;
    assert_eq!(section_designs(&o, "copies"), vec![sorted(vec![d, e])]);
    assert_eq!(section_designs(&o, "entries"), vec![sorted(vec![a, b])]);
}

#[tokio::test]
async fn ignores_of_vanished_content_are_dropped() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("A/fuchs.svg"), b"<svg>fox</svg>");
    write(&root.join("B/fuchs.svg"), b"<svg>fox</svg>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app.hash_all().await;
    let o = app.get_json("/api/duplicates").await;
    let hashes = o["copies"][0]["hashes"].clone();
    post(&app, "/api/duplicates/ignore", json!({ "hashes": hashes })).await;
    assert_eq!(app.count("SELECT COUNT(*) FROM duplicate_ignore").await, 1);

    // Missing files still hold the content: the ignore stays until they leave the index.
    std::fs::remove_file(root.join("A/fuchs.svg")).unwrap();
    std::fs::remove_file(root.join("B/fuchs.svg")).unwrap();
    app.scan(lib).await;
    assert_eq!(app.count("SELECT COUNT(*) FROM duplicate_ignore").await, 1);
    let missing: Vec<i64> = app
        .get_json("/api/files/missing")
        .await
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["file_id"].as_i64().unwrap())
        .collect();
    let (s, _) = post(
        &app,
        "/api/files/missing/forget",
        json!({ "file_ids": missing }),
    )
    .await;
    assert!(s.is_success());
    assert_eq!(app.count("SELECT COUNT(*) FROM duplicate_ignore").await, 0);
}
