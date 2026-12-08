mod common;

use axum::body::Body;
use axum::http::Request;
use common::{TestApp, body_bytes, write};
use kramuri::backup::{self, Kind};
use kramuri::library::grouping::Strategy;

#[tokio::test]
async fn manual_and_automatic_backups() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("fuchs.svg"), b"<svg/>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;

    // Off by default.
    let o = app.get_json("/api/backups").await;
    assert_eq!(o["settings"]["interval_hours"], 0);
    assert_eq!(o["backups"].as_array().unwrap().len(), 0);

    // Manual backup: a complete database.
    let resp = app
        .request(Request::post("/api/backups").body(Body::empty()).unwrap())
        .await;
    assert!(resp.status().is_success());
    let o = common::body_json(resp).await;
    let name = o["backups"][0]["name"].as_str().unwrap().to_string();
    assert_eq!(o["backups"][0]["kind"], "manual");
    let path = std::path::PathBuf::from(o["dir"].as_str().unwrap()).join(&name);
    let copy = sqlx::SqlitePool::connect(&format!("sqlite://{}?mode=ro", path.display()))
        .await
        .unwrap();
    let designs: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM design")
        .fetch_one(&copy)
        .await
        .unwrap();
    assert_eq!(designs, 1);

    // Download, and nothing outside the backup folder.
    let resp = app.get(&format!("/api/backups/{name}")).await;
    assert_eq!(resp.status(), 200);
    assert!(body_bytes(resp).await.starts_with(b"SQLite format 3"));
    assert_eq!(app.get("/api/backups/..%2Fkramuri.db").await.status(), 404);

    // Automatic ones are pruned to `keep`, manual ones stay.
    let resp = app
        .request(
            Request::put("/api/backups/settings")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"interval_hours":24,"keep":2,"dir":null}"#))
                .unwrap(),
        )
        .await;
    assert!(resp.status().is_success());
    let dir = std::path::PathBuf::from(o["dir"].as_str().unwrap());
    for old in [
        "kramuri-20200101-000000-auto.db",
        "kramuri-20200102-000000-auto.db",
    ] {
        std::fs::write(dir.join(old), b"old").unwrap();
    }
    backup::run(&app.state, Kind::Auto).await.unwrap();
    let names: Vec<String> = backup::list(&dir).into_iter().map(|b| b.name).collect();
    assert_eq!(names.iter().filter(|n| n.ends_with("-auto.db")).count(), 2);
    assert!(!names.contains(&"kramuri-20200101-000000-auto.db".to_string()));
    assert!(names.contains(&name));
}
