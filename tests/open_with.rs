mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::{TestApp, body_bytes, body_json, write};
use kramuri::library::grouping::Strategy;
use serde_json::json;

/// A program link's download works without the session (the program has none), also on a
/// password-protected instance; only for the types the program opens by link.
#[tokio::test]
async fn program_links_download_with_a_ticket() {
    let app = TestApp::with_config(|c| c.password = Some("geheim-123".into())).await;
    let root = app.lib_dir("lib");
    write(&root.join("Box/box.3mf"), b"3mf bytes");
    write(&root.join("Box/box.stl"), b"stl bytes");
    let lib = app.add_library("lib", &root, Strategy::Folder).await;
    app.scan(lib).await;
    let three_mf = app.file_id("Box/box.3mf").await;
    let stl = app.file_id("Box/box.stl").await;

    let resp = app
        .request(
            Request::post("/api/login")
                .header("content-type", "application/json")
                .body(Body::from(json!({ "password": "geheim-123" }).to_string()))
                .unwrap(),
        )
        .await;
    assert!(resp.status().is_success());
    let session = resp
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .find_map(|v| {
            v.to_str()
                .ok()?
                .split(';')
                .next()
                .filter(|c| c.starts_with("kramuri_session="))
                .map(str::to_string)
        })
        .unwrap();
    let link = |id: i64, program: &str| {
        Request::post(format!("/api/files/{id}/link"))
            .header("content-type", "application/json")
            .header("cookie", format!("{session}; kramuri_csrf=t"))
            .header("x-csrf-token", "t")
            .body(Body::from(json!({ "app": program }).to_string()))
            .unwrap()
    };

    let resp = app.request(link(three_mf, "bambustudio")).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let path = body_json(resp).await["path"].as_str().unwrap().to_string();
    assert!(path.ends_with("/box.3mf"));
    let resp = app
        .raw_request(Request::get(&path).body(Body::empty()).unwrap())
        .await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(body_bytes(resp).await, b"3mf bytes");

    // Bambu Studio takes only 3MF by link; OrcaSlicer takes STL; LightBurn has no link.
    let resp = app.request(link(stl, "bambustudio")).await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    let resp = app.request(link(stl, "orcaslicer")).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let resp = app.request(link(stl, "lightburn")).await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // Without a session no ticket; an unknown ticket gets nothing.
    let resp = app
        .request(
            Request::post(format!("/api/files/{stl}/link"))
                .header("content-type", "application/json")
                .body(Body::from(json!({ "app": "orcaslicer" }).to_string()))
                .unwrap(),
        )
        .await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    let resp = app
        .raw_request(
            Request::get("/api/fetch/nope/box.stl")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

/// Settings, suggestions and the program picker are refused for a browser on another
/// computer (the test requests carry no loopback peer).
#[tokio::test]
async fn program_settings_only_locally() {
    let app = TestApp::new().await;
    let s = app.get_json("/api/programs/settings").await;
    assert_eq!(s["editable"], json!(false));
    assert_eq!(s["programs"], json!([]));
    let resp = app
        .request(
            Request::put("/api/programs/settings")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "programs": [{ "name": "x", "path": "/bin/sh", "extensions": ["stl"] }],
                        "links": {}
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    for uri in ["/api/programs/suggestions", "/api/fs/dirs?programs=true"] {
        assert_eq!(app.get(uri).await.status(), StatusCode::FORBIDDEN, "{uri}");
    }
    // Remotely only program links.
    let list = app.get_json("/api/programs").await;
    let got: Vec<(&str, &str)> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|a| (a["id"].as_str().unwrap(), a["method"].as_str().unwrap()))
        .collect();
    assert_eq!(got, vec![("orcaslicer", "link"), ("bambustudio", "link")]);
}
