mod common;

use axum::body::Body;
use axum::http::Request;
use common::{TestApp, body_json, write};
use kramuri::library::grouping::Strategy;
use serde_json::{Value, json};

async fn send(app: &TestApp, method: &str, uri: &str, body: Value) -> Value {
    let r = app
        .request(
            Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await;
    assert!(r.status().is_success(), "{method} {uri}: {}", r.status());
    body_json(r).await
}

async fn sources(app: &TestApp, design: i64) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT t.name, dt.source FROM design_tag dt JOIN tag t ON t.id = dt.tag_id WHERE dt.design_id = ? ORDER BY t.name",
    )
    .bind(design)
    .fetch_all(&app.state.db)
    .await
    .unwrap()
}

fn p(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

async fn setup() -> (TestApp, i64) {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("Weihnachten/Sterne/stern.svg"), b"<svg>1</svg>");
    write(&root.join("Weihnachten/Sterne/komet.svg"), b"<svg>2</svg>");
    write(&root.join("Weihnachten/2024/neu/baum.svg"), b"<svg>3</svg>");
    write(&root.join("Ostern/hase.svg"), b"<svg>4</svg>");
    write(&root.join("lose.svg"), b"<svg>5</svg>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    (app, lib)
}

#[tokio::test]
async fn off_by_default_and_preview_before_applying() {
    let (app, lib) = setup().await;
    assert_eq!(app.count("SELECT COUNT(*) FROM design_tag").await, 0);
    let preview = send(
        &app,
        "POST",
        &format!("/api/libraries/{lib}/folder-tags/preview"),
        json!({}),
    )
    .await;
    // Defaults ignore "neu" and pure numbers such as "2024".
    let tags: Vec<(String, i64)> = preview
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["tag"].as_str().unwrap().into(),
                t["designs"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        tags,
        vec![
            ("weihnachten".to_string(), 3),
            ("sterne".into(), 2),
            ("ostern".into(), 1)
        ]
    );
    // Preview with a changed ignore list (a deselected tag).
    let preview = send(
        &app,
        "POST",
        &format!("/api/libraries/{lib}/folder-tags/preview"),
        json!({ "ignores": ["neu", "ostern"] }),
    )
    .await;
    assert_eq!(preview.as_array().unwrap().len(), 2);
    // Nothing was written by the previews.
    assert_eq!(app.count("SELECT COUNT(*) FROM design_tag").await, 0);

    // Apply with "ostern" deselected (it goes to the ignore list).
    let lib_dto = send(
        &app,
        "PATCH",
        &format!("/api/libraries/{lib}"),
        json!({ "folder_tags": true, "folder_tag_ignores": ["neu", "Ostern"] }),
    )
    .await;
    assert_eq!(lib_dto["folder_tag_ignores"], json!(["neu", "ostern"]));
    assert_eq!(lib_dto["auto_tag_count"], 5);
    let stern = app.design_of("Weihnachten/Sterne/stern.svg").await;
    assert_eq!(
        sources(&app, stern).await,
        p(&[("sterne", "auto_folder"), ("weihnachten", "auto_folder")])
    );
    assert!(
        sources(&app, app.design_of("Ostern/hase.svg").await)
            .await
            .is_empty()
    );
    assert!(
        sources(&app, app.design_of("lose.svg").await)
            .await
            .is_empty()
    );
    // Auto tags are searchable like any tag and marked in the detail view.
    assert_eq!(app.get_json("/api/designs?q=tag:sterne").await["total"], 2);
    let detail = app.get_json(&format!("/api/designs/{stern}")).await;
    assert_eq!(detail["auto_tags"], json!(["sterne", "weihnachten"]));
}

#[tokio::test]
async fn manual_tags_coexist_and_removed_auto_tags_stay_removed() {
    let (app, lib) = setup().await;
    let stern = app.design_of("Weihnachten/Sterne/stern.svg").await;
    app.add_tag(stern, "weihnachten").await; // manual before enabling
    send(
        &app,
        "PATCH",
        &format!("/api/libraries/{lib}"),
        json!({ "folder_tags": true }),
    )
    .await;
    assert_eq!(
        sources(&app, stern).await,
        p(&[("sterne", "auto_folder"), ("weihnachten", "manual")])
    );

    // Removing the automatic tag: tombstone, not re-added by rescans or re-syncs.
    send(
        &app,
        "POST",
        "/api/designs/tags",
        json!({ "design_ids": [stern], "remove": ["sterne"] }),
    )
    .await;
    app.scan(lib).await;
    send(
        &app,
        "PATCH",
        &format!("/api/libraries/{lib}"),
        json!({ "folder_tags": true }),
    )
    .await;
    assert_eq!(sources(&app, stern).await, p(&[("weihnachten", "manual")]));
    // Other designs keep it.
    let komet = app.design_of("Weihnachten/Sterne/komet.svg").await;
    assert!(
        sources(&app, komet)
            .await
            .contains(&("sterne".into(), "auto_folder".into()))
    );

    // Adding an automatic tag by hand makes it manual.
    send(
        &app,
        "POST",
        "/api/designs/tags",
        json!({ "design_ids": [komet], "add": ["sterne"] }),
    )
    .await;
    assert!(
        sources(&app, komet)
            .await
            .contains(&("sterne".into(), "manual".into()))
    );

    // Collective removal: manual tags stay, feature is switched off.
    let before = app.get_json(&format!("/api/libraries/{lib}")).await["auto_tag_count"]
        .as_i64()
        .unwrap();
    let r = send(
        &app,
        "POST",
        &format!("/api/libraries/{lib}/folder-tags/remove"),
        json!({}),
    )
    .await;
    assert_eq!(r["removed"].as_i64().unwrap(), before);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM design_tag WHERE source = 'auto_folder'")
            .await,
        0
    );
    assert_eq!(sources(&app, stern).await, p(&[("weihnachten", "manual")]));
    assert!(
        sources(&app, komet)
            .await
            .contains(&("sterne".into(), "manual".into()))
    );
    assert_eq!(
        app.get_json(&format!("/api/libraries/{lib}")).await["folder_tags"],
        false
    );
    app.scan(lib).await;
    assert_eq!(
        app.count("SELECT COUNT(*) FROM design_tag WHERE source = 'auto_folder'")
            .await,
        0
    );
}

#[tokio::test]
async fn new_and_moved_files_follow_their_folders() {
    let (app, lib) = setup().await;
    send(
        &app,
        "PATCH",
        &format!("/api/libraries/{lib}"),
        json!({ "folder_tags": true }),
    )
    .await;
    let root = app.dir.path().join("lib");

    // New file gets folder tags while indexing.
    write(&root.join("Garten/Vogelhaus/haus.svg"), b"<svg>6</svg>");
    app.scan(lib).await;
    let haus = app.design_of("Garten/Vogelhaus/haus.svg").await;
    assert_eq!(
        sources(&app, haus).await,
        p(&[("garten", "auto_folder"), ("vogelhaus", "auto_folder")])
    );

    // Moving the file: auto tags follow the new path, manual tags stay.
    app.hash_all().await;
    app.add_tag(haus, "holz").await;
    std::fs::create_dir_all(root.join("Ostern/Deko")).unwrap();
    std::fs::rename(
        root.join("Garten/Vogelhaus/haus.svg"),
        root.join("Ostern/Deko/haus.svg"),
    )
    .unwrap();
    let r = app.scan(lib).await;
    assert_eq!(r.moved, 1);
    assert_eq!(app.design_of("Ostern/Deko/haus.svg").await, haus);
    assert_eq!(
        sources(&app, haus).await,
        p(&[
            ("deko", "auto_folder"),
            ("holz", "manual"),
            ("ostern", "auto_folder")
        ])
    );
}
