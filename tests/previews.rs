mod common;

use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::Request;
use common::{TestApp, body_bytes};
use kramuri::library::grouping::Strategy;
use kramuri::preview::cover;
use kramuri::preview::queue::process_next;

fn fixture(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/synthetic")
        .join(rel)
}

fn copy(rel: &str, to: &Path) {
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::copy(fixture(rel), to).unwrap();
}

async fn process_all(app: &TestApp) {
    while process_next(&app.state, false).await.unwrap() {}
}

async fn preview_of(app: &TestApp, rel: &str) -> (String, Option<String>, Option<String>) {
    sqlx::query_as(
        "SELECT p.status, p.reason, p.origin FROM preview p JOIN file f ON f.id = p.file_id WHERE f.rel_path = ?",
    )
    .bind(rel)
    .fetch_one(&app.state.db)
    .await
    .unwrap()
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(w, h, image::Rgba([200, 100, 50, 255]));
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
    buf.into_inner()
}

#[tokio::test]
async fn previews_metadata_and_categories_end_to_end() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    copy("svg/fuchs.svg", &root.join("tiere/fuchs.svg"));
    copy("raster/photo.jpg", &root.join("tiere/fuchs.jpg"));
    copy(
        "lightburn/no-thumbnail.lbrn2",
        &root.join("tiere/fuchs.lbrn2"),
    );
    copy("freecad/with-thumbnail.FCStd", &root.join("box/box.FCStd"));
    copy("stl/cube-binary.stl", &root.join("box/box.stl"));
    copy("gcode/prusaslicer.gcode", &root.join("box/box.gcode"));
    std::fs::write(root.join("anleitung.pdf"), b"%PDF-1.4 synthetic").unwrap();
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app.hash_all().await;
    process_all(&app).await;

    assert_eq!(preview_of(&app, "tiere/fuchs.svg").await.0, "ready");
    assert_eq!(preview_of(&app, "tiere/fuchs.jpg").await.0, "ready");
    assert_eq!(
        preview_of(&app, "tiere/fuchs.lbrn2").await,
        ("unsupported".into(), Some("no_thumbnail".into()), None)
    );
    assert_eq!(
        preview_of(&app, "box/box.stl").await,
        ("unsupported".into(), Some("client".into()), None)
    );
    assert_eq!(preview_of(&app, "box/box.FCStd").await.0, "ready");
    assert_eq!(preview_of(&app, "box/box.gcode").await.0, "ready");
    assert_eq!(
        preview_of(&app, "anleitung.pdf").await.1.as_deref(),
        Some("no_handler")
    );

    // Metadata and search text are stored.
    let meta: String =
        sqlx::query_scalar("SELECT metadata FROM file WHERE rel_path = 'box/box.stl'")
            .fetch_one(&app.state.db)
            .await
            .unwrap();
    let meta: serde_json::Value = serde_json::from_str(&meta).unwrap();
    assert_eq!(meta["triangles"], 12);

    // Categories of a mixed design; cover ranking: photo beats SVG, G-Code beats CAD.
    let fuchs = app.design_of("tiere/fuchs.svg").await;
    let boxd = app.design_of("box/box.stl").await;
    let v = cover::visuals(&app.state.db, &[fuchs, boxd]).await.unwrap();
    assert_eq!(v[&fuchs].categories, vec!["vector", "image"]);
    assert_eq!(
        v[&fuchs].cover_file_id,
        Some(app.file_id("tiere/fuchs.jpg").await)
    );
    assert_eq!(v[&boxd].categories, vec!["cad", "mesh", "machine_code"]);
    assert_eq!(
        v[&boxd].cover_file_id,
        Some(app.file_id("box/box.gcode").await)
    );
    assert_eq!(v[&boxd].icon_category, "cad");

    // Preview is served as WebP.
    let fid = app.file_id("tiere/fuchs.svg").await;
    let resp = app.get(&format!("/api/files/{fid}/preview")).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.headers()["content-type"], "image/webp");
    let bytes = body_bytes(resp).await;
    let img = image::load_from_memory(&bytes).unwrap();
    assert_eq!((img.width(), img.height()), (512, 256));

    // Initialization completed.
    kramuri::indexer::hash::advance_phases(&app.state)
        .await
        .unwrap();
    let phase: String = sqlx::query_scalar("SELECT init_phase FROM library WHERE id = ?")
        .bind(lib)
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    assert_eq!(phase, "ready");
}

#[tokio::test]
async fn subprocess_jobs_work_and_time_out() {
    let app = TestApp::with_config(|c| {
        c.job_subprocess = true;
        c.job_worker_exe = Some(env!("CARGO_BIN_EXE_kramuri").into());
    })
    .await;
    let root = app.lib_dir("lib");
    copy("svg/fuchs.svg", &root.join("fuchs.svg"));
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    process_all(&app).await;
    assert_eq!(preview_of(&app, "fuchs.svg").await.0, "ready");

    // A job that exceeds the timeout is killed and marked failed; the file stays usable.
    let slow = TestApp::with_config(|c| {
        c.job_subprocess = true;
        c.job_worker_exe = Some(env!("CARGO_BIN_EXE_kramuri").into());
        c.job_timeout_secs = 1;
        c.job_test_delay_ms = 10_000;
    })
    .await;
    let root = slow.lib_dir("lib");
    copy("svg/fuchs.svg", &root.join("fuchs.svg"));
    let lib = slow.add_library("lib", &root, Strategy::Stem).await;
    slow.scan(lib).await;
    let started = std::time::Instant::now();
    process_all(&slow).await;
    assert!(
        started.elapsed().as_secs() < 5,
        "job was not stopped at the timeout"
    );
    let (status, reason, _) = preview_of(&slow, "fuchs.svg").await;
    assert_eq!(status, "failed");
    assert!(reason.unwrap().contains("timeout"));
    assert_eq!(slow.file_status("fuchs.svg").await, "present");
}

#[tokio::test]
async fn oversized_files_are_not_processed() {
    let app = TestApp::with_config(|c| c.job_max_file_size = 100).await;
    let root = app.lib_dir("lib");
    copy("svg/fuchs.svg", &root.join("fuchs.svg"));
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    process_all(&app).await;
    let (status, reason, _) = preview_of(&app, "fuchs.svg").await;
    assert_eq!(status, "failed");
    assert!(reason.unwrap().contains("too large"));
}

#[tokio::test]
async fn client_previews_are_validated() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    copy("stl/cube-ascii.stl", &root.join("wuerfel.stl"));
    copy("svg/fuchs.svg", &root.join("fuchs.svg"));
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    process_all(&app).await;
    let stl = app.file_id("wuerfel.stl").await;
    let svg = app.file_id("fuchs.svg").await;

    let post = |id: i64, body: Vec<u8>| {
        Request::post(format!("/api/files/{id}/client-preview"))
            .header("content-type", "image/png")
            .body(Body::from(body))
            .unwrap()
    };

    // Not a PNG.
    let jpg = std::fs::read(fixture("raster/photo.jpg")).unwrap();
    assert_eq!(app.request(post(stl, jpg)).await.status(), 400);
    // Too large in pixels.
    assert_eq!(app.request(post(stl, png(2000, 100))).await.status(), 400);
    // Garbage.
    assert_eq!(
        app.request(post(stl, b"\x89PNG\r\n\x1a\nnope".to_vec()))
            .await
            .status(),
        400
    );
    // Wrong file type.
    assert_eq!(app.request(post(svg, png(64, 64))).await.status(), 400);
    // Valid.
    assert_eq!(app.request(post(stl, png(400, 300))).await.status(), 200);
    assert_eq!(
        preview_of(&app, "wuerfel.stl").await,
        ("ready".into(), None, Some("client".into()))
    );
    let resp = app.get(&format!("/api/files/{stl}/preview")).await;
    let img = image::load_from_memory(&body_bytes(resp).await).unwrap();
    assert_eq!((img.width(), img.height()), (400, 300));

    // Reprocessing keeps the client preview (the server still has none).
    let r = app
        .request(
            Request::post(format!("/api/files/{stl}/reprocess"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(preview_of(&app, "wuerfel.stl").await.0, "pending");
    process_all(&app).await;
    assert_eq!(preview_of(&app, "wuerfel.stl").await.0, "ready");
}

#[tokio::test]
async fn visible_designs_are_processed_first() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    for i in 0..5 {
        copy("svg/fuchs.svg", &root.join(format!("motiv{i}.svg")));
    }
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let last = app.design_of("motiv4.svg").await;
    app.state.indexer.set_visible(vec![last]);
    assert!(process_next(&app.state, true).await.unwrap());
    assert_eq!(preview_of(&app, "motiv4.svg").await.0, "ready");
    assert_eq!(preview_of(&app, "motiv0.svg").await.0, "pending");
    // Nothing visible left.
    assert!(!process_next(&app.state, true).await.unwrap());
}

#[tokio::test]
async fn reprocess_library_and_global() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    copy("svg/fuchs.svg", &root.join("a.svg"));
    copy("raster/photo.png", &root.join("b.png"));
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    process_all(&app).await;
    let r = app
        .request(
            Request::post(format!("/api/libraries/{lib}/reprocess"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(common::body_json(r).await["queued"], 2);
    process_all(&app).await;
    let r = app
        .request(Request::post("/api/reprocess").body(Body::empty()).unwrap())
        .await;
    assert_eq!(common::body_json(r).await["queued"], 2);
}

#[tokio::test]
async fn previews_are_always_revalidated() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    copy("svg/fuchs.svg", &root.join("a.svg"));
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    process_all(&app).await;
    let fid = app.file_id("a.svg").await;
    let resp = app.get(&format!("/api/files/{fid}/preview")).await;
    assert_eq!(resp.headers()["cache-control"], "private, no-cache");
    let etag = resp.headers()["etag"].to_str().unwrap().to_string();
    let resp = app
        .request(
            Request::get(format!("/api/files/{fid}/preview"))
                .header("if-none-match", &etag)
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(resp.status(), 304);
}
