mod common;

use axum::body::Body;
use axum::http::Request;
use common::{TestApp, write};
use kramuri::library::grouping::Strategy;
use kramuri::preview::queue::process_next;

async fn failed_count(app: &TestApp, lib: i64) -> i64 {
    app.get_json(&format!("/api/libraries/{lib}")).await["stats"]["previews_failed"]
        .as_i64()
        .unwrap()
}

async fn ack(app: &TestApp, lib: i64, body: &str) {
    let resp = app
        .request(
            Request::post(format!("/api/libraries/{lib}/problems/ack"))
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await;
    assert!(resp.status().is_success());
}

#[tokio::test]
async fn problems_can_be_acknowledged_and_show_in_the_design() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("kaputt.svg"), b"<svg this is not xml");
    write(&root.join("gut.svg"), br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="5" height="5"/></svg>"#);
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    while process_next(&app.state, false).await.unwrap() {}
    assert_eq!(failed_count(&app, lib).await, 1);

    let list = app
        .get_json(&format!("/api/libraries/{lib}/problems"))
        .await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["kind"], "preview");
    assert_eq!(list[0]["acknowledged"], false);
    let file = list[0]["file_id"].as_i64().unwrap();

    // Shown on the file in its design.
    let design = list[0]["design_id"].as_i64().unwrap();
    let d = app.get_json(&format!("/api/designs/{design}")).await;
    assert_eq!(d["files"][0]["problem"]["kind"], "preview");

    // Acknowledged: not counted, still listed.
    ack(
        &app,
        lib,
        &format!(r#"{{"file_id":{file},"kind":"preview"}}"#),
    )
    .await;
    assert_eq!(failed_count(&app, lib).await, 0);
    let list = app
        .get_json(&format!("/api/libraries/{lib}/problems"))
        .await;
    assert_eq!(list[0]["acknowledged"], true);

    // A different failure shows again.
    sqlx::query("UPDATE preview SET reason = 'other' WHERE file_id = ?")
        .bind(file)
        .execute(&app.state.db)
        .await
        .unwrap();
    assert_eq!(failed_count(&app, lib).await, 1);

    // All at once, and taken back.
    ack(&app, lib, r#"{"kind":"preview"}"#).await;
    assert_eq!(failed_count(&app, lib).await, 0);
    ack(&app, lib, r#"{"kind":"preview","ack":false}"#).await;
    assert_eq!(failed_count(&app, lib).await, 1);
}

#[tokio::test]
async fn missing_files_can_be_removed_from_the_index() {
    let app = TestApp::new().await;
    let root = app.lib_dir("Acryllampen");
    write(&root.join("Lampen/1.svg"), b"<svg>1</svg>");
    write(&root.join("Lampen/2.svg"), b"<svg>2</svg>");
    write(&root.join("Sterne/stern.svg"), b"<svg>s</svg>");
    let lib = app
        .add_library("Acryllampen", &root, Strategy::Folder)
        .await;
    app.scan(lib).await;
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 2);

    std::fs::remove_dir_all(root.join("Lampen")).unwrap();
    app.scan(lib).await;
    let missing = app.get_json("/api/files/missing").await;
    let ids: Vec<i64> = missing
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["file_id"].as_i64().unwrap())
        .collect();
    assert_eq!(ids.len(), 2);
    assert_eq!(missing[0]["design_files"], 2);

    // A file id that is not missing is ignored.
    let present = app.file_id("Sterne/stern.svg").await;
    let resp = app
        .request(
            Request::post("/api/files/missing/forget")
                .header("content-type", "application/json")
                .body(Body::from(format!(
                    r#"{{"file_ids":[{},{},{present}]}}"#,
                    ids[0], ids[1]
                )))
                .unwrap(),
        )
        .await;
    let r = common::body_json(resp).await;
    assert_eq!(r["files"], 2);
    assert_eq!(r["designs_deleted"], 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM file").await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 1);
    assert_eq!(
        app.get_json("/api/files/missing")
            .await
            .as_array()
            .unwrap()
            .len(),
        0
    );
}
