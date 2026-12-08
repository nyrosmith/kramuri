mod common;

use std::io::Read;

use axum::body::Body;
use axum::http::Request;
use common::{TestApp, body_bytes, write};
use kramuri::library::grouping::Strategy;

#[tokio::test]
async fn diagnostics_package_has_state_and_logs() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("a.svg"), b"<svg/>");
    let lib = app.add_library("Laser", &root, Strategy::Stem).await;
    app.scan(lib).await;
    std::fs::create_dir_all(app.cfg.log_dir()).unwrap();
    std::fs::write(
        app.cfg.log_dir().join("kramuri.2026-09-30.log"),
        "INFO scan finished\n",
    )
    .unwrap();

    let resp = app.get("/api/diagnostics").await;
    assert_eq!(resp.status(), 200);
    let bytes = body_bytes(resp).await;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut state = String::new();
    zip.by_name("state.json")
        .unwrap()
        .read_to_string(&mut state)
        .unwrap();
    let state: serde_json::Value = serde_json::from_str(&state).unwrap();
    assert_eq!(state["libraries"].as_array().unwrap().len(), 2);
    assert_eq!(state["config"]["password_set"], false);
    assert!(!state.to_string().contains("password\":\""), "no secrets");
    let mut log = String::new();
    zip.by_name("logs/kramuri.2026-09-30.log")
        .unwrap()
        .read_to_string(&mut log)
        .unwrap();
    assert!(log.contains("scan finished"));
}

#[tokio::test]
async fn client_errors_are_accepted() {
    let app = TestApp::new().await;
    let resp = app
        .request(
            Request::post("/api/client-error")
                .header("content-type", "application/json")
                .body(Body::from(
                    r#"{"message":"TypeError: x is undefined","url":"/designs/1"}"#,
                ))
                .unwrap(),
        )
        .await;
    assert!(resp.status().is_success());
}

#[tokio::test]
async fn opening_files_needs_a_local_browser() {
    let app = TestApp::new().await;
    // Test requests carry no connection info: like a remote browser.
    assert_eq!(app.get_json("/api/info").await["local_actions"], false);
    let resp = app
        .request(
            Request::post("/api/files/1/open")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"reveal":true}"#))
                .unwrap(),
        )
        .await;
    assert_eq!(resp.status(), 403);
}
