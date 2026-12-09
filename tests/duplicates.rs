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

/// Sorted design-id sets of the entries in a view.
fn entry_designs(o: &Value) -> Vec<Vec<i64>> {
    let mut v: Vec<Vec<i64>> = o["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            e["designs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| d["id"].as_i64().unwrap())
                .collect()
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

    // One entry per set of designs sharing content.
    let o = app.get_json("/api/duplicates").await;
    assert_eq!(entry_designs(&o), {
        let mut v = vec![ab.clone(), abc.clone()];
        v.sort();
        v
    });
    assert_eq!(
        app.get_json("/api/catalog").await["duplicate_groups"],
        json!(2)
    );
    let copy = o["entries"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|e| e["designs"].as_array().unwrap())
        .find(|d| d["id"] == json!(b))
        .unwrap();
    assert_eq!(copy["full_copy"], json!(false)); // shares one file per entry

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

    // Ignoring the laser file: gone from the open view and from the search filter.
    let lbrn = o["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["files"][0]["name"] == json!("fuchs.lbrn2"))
        .unwrap()
        .clone();
    let (s, _) = post(
        &app,
        "/api/duplicates/ignore",
        json!({ "hashes": lbrn["hashes"] }),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let o = app.get_json("/api/duplicates").await;
    assert_eq!(o["open_total"], json!(1));
    assert_eq!(o["ignored_total"], json!(1));
    let ignored = app.get_json("/api/duplicates?ignored=true").await;
    assert_eq!(entry_designs(&ignored), vec![ab.clone()]);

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
async fn ignores_of_vanished_content_are_dropped() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("A/fuchs.svg"), b"<svg>fox</svg>");
    write(&root.join("B/fuchs.svg"), b"<svg>fox</svg>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app.hash_all().await;
    let o = app.get_json("/api/duplicates").await;
    let hashes = o["entries"][0]["hashes"].clone();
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
