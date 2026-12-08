mod common;

use axum::http::header;

#[tokio::test]
async fn info_reports_version() {
    let app = common::TestApp::new().await;
    let info = app.get_json("/api/info").await;
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
    assert!(info["feedback_url"].is_null());
}

#[tokio::test]
async fn security_headers_are_set() {
    let app = common::TestApp::new().await;
    let resp = app.get("/api/info").await;
    let h = resp.headers();
    assert!(h.get(header::CONTENT_SECURITY_POLICY).is_some());
    assert_eq!(h.get(header::X_CONTENT_TYPE_OPTIONS).unwrap(), "nosniff");
}

#[tokio::test]
async fn unknown_api_path_is_404_not_spa() {
    let app = common::TestApp::new().await;
    let resp = app.get("/api/does-not-exist").await;
    assert_eq!(resp.status(), 404);
}

#[tokio::test]
async fn missing_build_asset_is_404_not_spa() {
    let app = common::TestApp::new().await;
    let resp = app.get("/assets/Viewer-old.js").await;
    assert_eq!(resp.status(), 404);
}
