mod common;

use axum::body::Body;
use axum::http::Request;
use common::{TestApp, write};
use kramuri::library::grouping::Strategy;

async fn post(app: &TestApp, uri: &str, body: String) -> u16 {
    app.request(
        Request::post(uri)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .unwrap(),
    )
    .await
    .status()
    .as_u16()
}

#[tokio::test]
async fn bulk_tags_rename_and_merge() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    for n in ["a", "b", "c"] {
        write(&root.join(format!("{n}.svg")), n.as_bytes());
    }
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let (a, b, c) = (
        app.design_of("a.svg").await,
        app.design_of("b.svg").await,
        app.design_of("c.svg").await,
    );

    // Normalization and multi-selection.
    assert_eq!(
        post(
            &app,
            "/api/designs/tags",
            format!(r#"{{"design_ids":[{a},{b}],"add":[" Holz ","Material:Sperrholz"]}}"#)
        )
        .await,
        200
    );
    assert_eq!(app.tags(a).await, vec!["holz", "material:sperrholz"]);
    assert_eq!(app.tags(b).await, vec!["holz", "material:sperrholz"]);
    // Invalid tag.
    assert_eq!(
        post(
            &app,
            "/api/designs/tags",
            format!(r#"{{"design_ids":[{a}],"add":["a,b"]}}"#)
        )
        .await,
        400
    );
    // Removal from several designs; unused tags disappear.
    assert_eq!(
        post(
            &app,
            "/api/designs/tags",
            format!(r#"{{"design_ids":[{a},{b}],"remove":["material:sperrholz"]}}"#)
        )
        .await,
        200
    );
    assert_eq!(
        app.count("SELECT COUNT(*) FROM tag WHERE name = 'material:sperrholz'")
            .await,
        0
    );

    // Rename.
    assert_eq!(
        post(
            &app,
            "/api/tags/rename",
            r#"{"from":"holz","to":"Birke"}"#.into()
        )
        .await,
        200
    );
    assert_eq!(app.tags(a).await, vec!["birke"]);
    // Rename onto an existing tag merges.
    assert_eq!(
        post(
            &app,
            "/api/designs/tags",
            format!(r#"{{"design_ids":[{c}],"add":["pappel"]}}"#)
        )
        .await,
        200
    );
    assert_eq!(
        post(
            &app,
            "/api/designs/tags",
            format!(r#"{{"design_ids":[{a}],"add":["pappel"]}}"#)
        )
        .await,
        200
    );
    assert_eq!(
        post(
            &app,
            "/api/tags/rename",
            r#"{"from":"birke","to":"pappel"}"#.into()
        )
        .await,
        200
    );
    assert_eq!(app.tags(a).await, vec!["pappel"]);
    assert_eq!(app.tags(b).await, vec!["pappel"]);
    assert_eq!(app.tags(c).await, vec!["pappel"]);
    assert_eq!(app.count("SELECT COUNT(*) FROM tag").await, 1);

    // Search index follows.
    let r = app.get_json("/api/designs?q=tag:pappel").await;
    assert_eq!(r["total"], 3);
    let r = app.get_json("/api/designs?q=pappel").await;
    assert_eq!(r["total"], 3);
}
