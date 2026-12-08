mod common;

use common::{TestApp, write};
use kramuri::library::grouping::Strategy;

#[tokio::test]
async fn lists_subfolders_only() {
    let app = TestApp::new().await;
    let root = app.lib_dir("maker");
    write(&root.join("Laser/a.svg"), b"<svg/>");
    write(&root.join("druck/b.stl"), b"x");
    write(&root.join(".versteckt/c.svg"), b"x");
    write(&root.join("datei.txt"), b"x");
    app.add_library("Laser-Lib", &root.join("Laser"), Strategy::Stem)
        .await;

    let enc = |p: &std::path::Path| p.display().to_string().replace('/', "%2F");
    let r = app
        .get_json(&format!("/api/fs/dirs?path={}", enc(&root)))
        .await;
    let names: Vec<&str> = r["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["druck", "Laser"]);
    assert_eq!(r["entries"][1]["library"], "Laser-Lib");
    assert_eq!(r["entries"][1]["has_children"], false);
    assert_eq!(r["files"], 1);
    // A folder without subfolders can be listed (and chosen) like any other.
    let leaf = app
        .get_json(&format!("/api/fs/dirs?path={}", enc(&root.join("druck"))))
        .await;
    assert_eq!(leaf["entries"].as_array().unwrap().len(), 0);
    assert_eq!(leaf["files"], 1);
    assert_eq!(
        r["parent"],
        root.parent()
            .unwrap()
            .canonicalize()
            .unwrap()
            .display()
            .to_string()
    );
    let r = app
        .get_json(&format!("/api/fs/dirs?path={}&hidden=true", enc(&root)))
        .await;
    assert_eq!(r["entries"].as_array().unwrap().len(), 3);

    assert_eq!(app.get("/api/fs/dirs?path=relativ").await.status(), 400);
    assert_eq!(
        app.get(&format!(
            "/api/fs/dirs?path={}",
            enc(&root.join("datei.txt"))
        ))
        .await
        .status(),
        400
    );
    let r = app
        .get_json(&format!("/api/fs/dirs?path={}", enc(&app.cfg.data_dir)))
        .await;
    assert_eq!(r["is_data_dir"], true);
    // Breadcrumb segments come from the server.
    let r = app
        .get_json(&format!("/api/fs/dirs?path={}", enc(&root.join("druck"))))
        .await;
    let crumbs = r["crumbs"].as_array().unwrap();
    assert_eq!(crumbs[0]["label"], "/");
    assert_eq!(crumbs.last().unwrap()["label"], "druck");
    assert_eq!(crumbs.last().unwrap()["path"], r["path"]);
}
