//! Preview and upload folders outside the data directory (e.g. on a NAS), and moving them.

mod common;

use axum::body::Body;
use axum::http::{Request, header};
use common::{TestApp, body_bytes};
use kramuri::library::grouping::Strategy;
use kramuri::preview::queue::process_next;

async fn process_all(app: &TestApp) {
    while process_next(&app.state, false).await.unwrap() {}
}

async fn preview_status(app: &TestApp, rel: &str) -> String {
    sqlx::query_scalar(
        "SELECT p.status FROM preview p JOIN file f ON f.id = p.file_id WHERE f.rel_path = ?",
    )
    .bind(rel)
    .fetch_one(&app.state.db)
    .await
    .unwrap()
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &to.join(e.file_name()));
        } else {
            std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}

const BOUNDARY: &str = "kramuri-test-boundary";

async fn upload(app: &TestApp, name: &str, data: &[u8]) -> u16 {
    let mut body = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"files\"; filename=\"{name}\"\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    let resp = app
        .request(
            Request::post("/api/upload")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={BOUNDARY}"),
                )
                .body(Body::from(body))
                .unwrap(),
        )
        .await;
    let status = resp.status().as_u16();
    let _ = body_bytes(resp).await;
    status
}

#[tokio::test]
async fn previews_follow_a_moved_preview_folder() {
    let mut app = TestApp::new().await;
    let root = app.lib_dir("lib");
    common::write(&root.join("a.svg"), br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="5" height="5"/></svg>"#);
    common::write(&root.join("b.svg"), br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><circle cx="5" cy="5" r="4"/></svg>"#);
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    process_all(&app).await;
    assert_eq!(preview_status(&app, "a.svg").await, "ready");

    // Moved with its content: nothing to regenerate.
    let copied = app.dir.path().join("nas/previews");
    copy_dir(&app.cfg.preview_dir(), &copied);
    app.cfg.preview_dir = Some(copied.clone());
    app.restart().await;
    assert_eq!(preview_status(&app, "a.svg").await, "ready");
    assert_eq!(preview_status(&app, "b.svg").await, "ready");

    // Pointed at an empty folder: previews are generated again, there.
    let empty = app.dir.path().join("nas/empty");
    app.cfg.preview_dir = Some(empty.clone());
    app.restart().await;
    assert_eq!(preview_status(&app, "a.svg").await, "pending");
    process_all(&app).await;
    assert_eq!(preview_status(&app, "a.svg").await, "ready");
    let files = walkdir::WalkDir::new(&empty)
        .into_iter()
        .filter(|e| e.as_ref().is_ok_and(|e| e.file_type().is_file()))
        .count();
    assert_eq!(files, 2);
}

#[tokio::test]
async fn moved_upload_folder_goes_offline_instead_of_losing_uploads() {
    let mut app = TestApp::new().await;
    assert_eq!(upload(&app, "fuchs.svg", b"<svg/>").await, 200);
    let old = app.cfg.managed_dir();
    let managed: i64 = app
        .count("SELECT id FROM library WHERE kind = 'managed'")
        .await;

    // New, still empty upload folder: offline, files stay present, uploads refused.
    let new = app.dir.path().join("nas/uploads");
    app.cfg.upload_dir = Some(new.clone());
    app.restart().await;
    app.scan(managed).await;
    assert_eq!(
        app.count("SELECT COUNT(*) FROM file WHERE status = 'missing'")
            .await,
        0
    );
    assert_eq!(upload(&app, "hase.svg", b"<svg/>").await, 409);

    // After copying the uploads over, everything is back.
    copy_dir(&old, &new);
    app.scan(managed).await;
    assert_eq!(
        app.count("SELECT COUNT(*) FROM library WHERE kind = 'managed' AND status = 'online'")
            .await,
        1
    );
    assert_eq!(upload(&app, "hase.svg", b"<svg/>").await, 200);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM file WHERE status = 'present'")
            .await,
        2
    );
}

async fn put_storage(
    app: &TestApp,
    kind: &str,
    path: Option<&std::path::Path>,
) -> (u16, serde_json::Value) {
    let body = serde_json::json!({ "path": path.map(|p| p.display().to_string()) });
    let resp = app
        .request(
            Request::put(format!("/api/storage/{kind}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await;
    let status = resp.status().as_u16();
    let bytes = body_bytes(resp).await;
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

#[tokio::test]
async fn folders_can_be_switched_at_runtime_and_persist() {
    let mut app = TestApp::new().await;
    let root = app.lib_dir("lib");
    common::write(&root.join("a.svg"), br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="5" height="5"/></svg>"#);
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    process_all(&app).await;
    assert_eq!(upload(&app, "fuchs.svg", b"<svg/>").await, 200);

    let nas = app.dir.path().join("nas");
    let previews = nas.join("previews");
    std::fs::create_dir_all(&previews).unwrap();
    let (st, r) = put_storage(&app, "previews", Some(&previews)).await;
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["folders"][0]["is_default"], false);
    assert_eq!(preview_status(&app, "a.svg").await, "pending");
    process_all(&app).await;
    assert_eq!(preview_status(&app, "a.svg").await, "ready");

    // Uploads: a new empty folder takes the uploads offline instead of losing them.
    let uploads = nas.join("uploads");
    std::fs::create_dir_all(&uploads).unwrap();
    let (st, _) = put_storage(&app, "uploads", Some(&uploads)).await;
    assert_eq!(st, 200);
    let managed = app
        .count("SELECT id FROM library WHERE kind = 'managed'")
        .await;
    app.scan(managed).await;
    assert_eq!(
        app.count("SELECT COUNT(*) FROM file WHERE status = 'missing'")
            .await,
        0
    );
    assert_eq!(upload(&app, "hase.svg", b"<svg/>").await, 409);

    // The choice survives a restart; back to the default afterwards.
    app.restart().await;
    let storage = app.get_json("/api/storage").await;
    assert_eq!(storage["folders"][1]["is_default"], false);
    let (st, r) = put_storage(&app, "uploads", None).await;
    assert_eq!(st, 200);
    assert_eq!(r["folders"][1]["is_default"], true);
    app.scan(managed).await;
    assert_eq!(upload(&app, "hase.svg", b"<svg/>").await, 200);
}

#[tokio::test]
async fn invalid_or_configured_folders_are_refused() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    common::write(&root.join("a.svg"), b"<svg/>");
    app.add_library("lib", &root, Strategy::Stem).await;
    // Inside a library (the previews would be indexed), relative, or the other folder.
    let inside = root.join("previews");
    std::fs::create_dir_all(&inside).unwrap();
    assert_eq!(put_storage(&app, "previews", Some(&inside)).await.0, 400);
    assert_eq!(
        put_storage(&app, "previews", Some(std::path::Path::new("rel/dir")))
            .await
            .0,
        400
    );
    assert_eq!(
        put_storage(&app, "previews", Some(&app.cfg.managed_dir()))
            .await
            .0,
        400
    );

    let dir = app.dir.path().join("fixed");
    let fixed = TestApp::with_config(|c| c.preview_dir = Some(dir.clone())).await;
    let storage = fixed.get_json("/api/storage").await;
    assert_eq!(storage["folders"][0]["locked"], true);
    let other = fixed.dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    assert_eq!(put_storage(&fixed, "previews", Some(&other)).await.0, 409);
}
