mod common;

use std::io::Write;

use axum::body::Body;
use axum::http::{Request, header};
use common::{TestApp, body_bytes, body_json};
use serde_json::Value;

const BOUNDARY: &str = "kramuriboundary";

fn multipart(fields: &[(&str, Option<&str>, &[u8])]) -> Vec<u8> {
    let mut body = Vec::new();
    for (name, file_name, data) in fields {
        write!(
            body,
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\""
        )
        .unwrap();
        if let Some(f) = file_name {
            write!(
                body,
                "; filename=\"{f}\"\r\nContent-Type: application/octet-stream"
            )
            .unwrap();
        }
        write!(body, "\r\n\r\n").unwrap();
        body.extend_from_slice(data);
        write!(body, "\r\n").unwrap();
    }
    write!(body, "--{BOUNDARY}--\r\n").unwrap();
    body
}

async fn create_token(app: &TestApp) -> (i64, String) {
    let resp = app
        .request(
            Request::post("/api/tokens")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"name":"shapesmith"}"#))
                .unwrap(),
        )
        .await;
    assert_eq!(resp.status(), 200);
    let v = body_json(resp).await;
    (
        v["id"].as_i64().unwrap(),
        v["token"].as_str().unwrap().to_string(),
    )
}

async fn ping(app: &TestApp, token: Option<&str>) -> u16 {
    let mut req = Request::get("/api/v1/ping");
    if let Some(t) = token {
        req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    app.raw_request(req.body(Body::empty()).unwrap())
        .await
        .status()
        .as_u16()
}

async fn import(
    app: &TestApp,
    token: &str,
    fields: &[(&str, Option<&str>, &[u8])],
) -> (u16, Value) {
    let resp = app
        .raw_request(
            Request::post("/api/v1/import")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={BOUNDARY}"),
                )
                .body(Body::from(multipart(fields)))
                .unwrap(),
        )
        .await;
    let status = resp.status().as_u16();
    let bytes = body_bytes(resp).await;
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

fn shapesmith<'a>(
    id: &'a str,
    name: &'a str,
    model: &'a [u8],
) -> Vec<(&'a str, Option<&'a str>, &'a [u8])> {
    vec![
        ("app", None, b"shapesmith"),
        ("external_id", None, id.as_bytes()),
        ("name", None, name.as_bytes()),
        ("tags", None, b"shapesmith"),
        ("tags", None, b"Ausstecher"),
        ("files", Some("stern.3mf"), model),
        (
            "files",
            Some("stern.shapesmith.json"),
            b"{\"format\":\"shapesmith\"}",
        ),
        ("cover", Some("stern-vorschau.png"), b"\x89PNG\r\n\x1a\n"),
    ]
}

async fn file_names(app: &TestApp, design: i64) -> Vec<String> {
    let d = app.get_json(&format!("/api/designs/{design}")).await;
    let mut names: Vec<String> = d["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["rel_path"].as_str().unwrap().to_string())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn tokens_are_required_and_scoped() {
    let app = TestApp::new().await;
    // Also on an open instance (no password), v1 needs a token.
    assert_eq!(ping(&app, None).await, 401);
    assert_eq!(ping(&app, Some("kramuri_wrong")).await, 401);
    let (id, token) = create_token(&app).await;
    assert!(token.starts_with("kramuri_"));
    assert_eq!(ping(&app, Some(&token)).await, 200);

    // The list never contains the token.
    let list = app.get_json("/api/tokens").await;
    assert_eq!(list[0]["name"], "shapesmith");
    assert!(list[0].get("token").is_none());
    assert!(list[0]["last_used_at"].as_i64().is_some());

    // A token gives no access to the rest of the API.
    kramuri::auth::set_password(&app.state, Some("geheim123"))
        .await
        .unwrap();
    let resp = app
        .raw_request(
            Request::get("/api/designs")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(resp.status(), 401);
    let resp = app
        .raw_request(
            Request::post("/api/upload")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(resp.status(), 403);
    // Changing the password does not revoke tokens.
    assert_eq!(ping(&app, Some(&token)).await, 200);

    kramuri::auth::set_password(&app.state, None).await.unwrap();
    let resp = app
        .request(
            Request::delete(format!("/api/tokens/{id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(resp.status(), 204);
    assert_eq!(ping(&app, Some(&token)).await, 401);
}

#[tokio::test]
async fn cors_only_for_v1() {
    let app = TestApp::new().await;
    // Preflight from a page opened via file:// (Origin null), before the token check.
    let resp = app
        .raw_request(
            Request::options("/api/v1/import")
                .header(header::ORIGIN, "null")
                .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
                .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "authorization")
                .header("access-control-request-private-network", "true")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert!(resp.status().is_success(), "{}", resp.status());
    assert_eq!(resp.headers()["access-control-allow-origin"], "*");
    assert_eq!(
        resp.headers()["access-control-allow-private-network"],
        "true"
    );

    // Errors carry the header too, so the tool can read them.
    let resp = app
        .raw_request(
            Request::get("/api/v1/ping")
                .header(header::ORIGIN, "http://localhost:5173")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(resp.status(), 401);
    assert_eq!(resp.headers()["access-control-allow-origin"], "*");

    let resp = app
        .raw_request(
            Request::get("/api/info")
                .header(header::ORIGIN, "http://localhost:5173")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
    assert!(!resp.headers().contains_key("access-control-allow-origin"));
}

#[tokio::test]
async fn import_creates_then_updates_the_design() {
    let app = TestApp::new().await;
    let (_, token) = create_token(&app).await;
    let (st, r) = import(&app, &token, &shapesmith("p-1", "Stern", b"model-v1")).await;
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["created"], true);
    let d = r["design_id"].as_i64().unwrap();
    assert_eq!(r["url"], format!("/designs/{d}"));

    let detail = app.get_json(&format!("/api/designs/{d}")).await;
    assert_eq!(detail["name"], "Stern");
    assert_eq!(app.tags(d).await, vec!["ausstecher", "shapesmith"]);
    let cover: Option<i64> = sqlx::query_scalar("SELECT cover_file_id FROM design WHERE id = ?")
        .bind(d)
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    let cover_name: String = sqlx::query_scalar("SELECT rel_path FROM file WHERE id = ?")
        .bind(cover.unwrap())
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    assert_eq!(cover_name, format!("{d}/stern-vorschau.png"));

    // The user adds a photo and a tag and removes the "shapesmith" tag.
    let photo = multipart(&[
        ("design_id", None, d.to_string().as_bytes()),
        ("files", Some("foto.jpg"), b"\xff\xd8\xff"),
    ]);
    let resp = app
        .request(
            Request::post("/api/upload")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={BOUNDARY}"),
                )
                .body(Body::from(photo))
                .unwrap(),
        )
        .await;
    assert_eq!(resp.status(), 200);
    kramuri::tags::apply(
        &app.state,
        &[d],
        &["weihnachten".into()],
        &["shapesmith".into()],
    )
    .await
    .unwrap();

    // Sent again with a new name: same design, files replaced (same names, no suffixes).
    let (st, r) = import(&app, &token, &shapesmith("p-1", "Stern groß", b"model-v2")).await;
    assert_eq!(st, 200, "{r}");
    assert_eq!(r["created"], false);
    assert_eq!(r["design_id"], d);
    assert_eq!(
        file_names(&app, d).await,
        vec![
            format!("{d}/foto.jpg"),
            format!("{d}/stern-vorschau.png"),
            format!("{d}/stern.3mf"),
            format!("{d}/stern.shapesmith.json"),
        ]
    );
    let model = app.cfg.managed_dir().join(format!("{d}/stern.3mf"));
    assert_eq!(std::fs::read(model).unwrap(), b"model-v2");
    let detail = app.get_json(&format!("/api/designs/{d}")).await;
    assert_eq!(detail["name"], "Stern groß");
    // The removed tag stays removed, the user's tag stays.
    assert_eq!(app.tags(d).await, vec!["ausstecher", "weihnachten"]);
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 1);

    // A custom title and a hand-picked cover survive the next import.
    let photo_id: i64 = sqlx::query_scalar("SELECT id FROM file WHERE rel_path LIKE '%foto.jpg'")
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    let resp = app
        .request(
            Request::patch(format!("/api/designs/{d}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"name":"Mein Stern"}"#))
                .unwrap(),
        )
        .await;
    assert!(resp.status().is_success(), "{}", resp.status());
    // As picked in the UI (which requires a finished preview).
    sqlx::query("UPDATE design SET cover_file_id = ? WHERE id = ?")
        .bind(photo_id)
        .bind(d)
        .execute(&app.state.db)
        .await
        .unwrap();
    let (st, _) = import(&app, &token, &shapesmith("p-1", "Stern v3", b"model-v3")).await;
    assert_eq!(st, 200);
    let detail = app.get_json(&format!("/api/designs/{d}")).await;
    assert_eq!(detail["name"], "Mein Stern");
    let cover: Option<i64> = sqlx::query_scalar("SELECT cover_file_id FROM design WHERE id = ?")
        .bind(d)
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    assert_eq!(cover, Some(photo_id));
    // Resetting the title gives the latest name from the tool.
    let resp = app
        .request(
            Request::patch(format!("/api/designs/{d}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"name":""}"#))
                .unwrap(),
        )
        .await;
    assert!(resp.status().is_success());
    let detail = app.get_json(&format!("/api/designs/{d}")).await;
    assert_eq!(detail["name"], "Stern v3");

    // Another project id is another design.
    let (_, r) = import(&app, &token, &shapesmith("p-2", "Herz", b"herz")).await;
    assert_eq!(r["created"], true);
    assert_ne!(r["design_id"], d);
}

#[tokio::test]
async fn deleted_or_merged_designs() {
    let app = TestApp::new().await;
    let (_, token) = create_token(&app).await;
    let (_, r) = import(&app, &token, &shapesmith("p-1", "Stern", b"v1")).await;
    let d = r["design_id"].as_i64().unwrap();
    kramuri::managed::delete_design(&app.state, d)
        .await
        .unwrap();
    let (_, r) = import(&app, &token, &shapesmith("p-1", "Stern", b"v2")).await;
    assert_eq!(r["created"], true);
    let d = r["design_id"].as_i64().unwrap();

    // Merged into another design: the next import updates the merge target.
    let (_, r) = import(&app, &token, &shapesmith("p-2", "Herz", b"herz")).await;
    let other = r["design_id"].as_i64().unwrap();
    kramuri::design::merge(&app.state, &[d, other], other)
        .await
        .unwrap();
    let (_, r) = import(&app, &token, &shapesmith("p-1", "Stern", b"v3")).await;
    assert_eq!(r["created"], false);
    assert_eq!(r["design_id"], other);
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 1);
}

#[tokio::test]
async fn rejects_invalid_imports() {
    let app = TestApp::with_config(|c| c.upload_max_size = 1000).await;
    let (_, token) = create_token(&app).await;
    let (st, _) = import(
        &app,
        &token,
        &[("external_id", None, b"x"), ("files", Some("a.stl"), b"x")],
    )
    .await;
    assert_eq!(st, 400);
    let (st, _) = import(
        &app,
        &token,
        &[("app", None, b"t"), ("external_id", None, b"x")],
    )
    .await;
    assert_eq!(st, 400);
    let (st, _) = import(
        &app,
        &token,
        &[
            ("app", None, b"t"),
            ("external_id", None, b"x"),
            ("files", Some("a.stl"), b"x"),
            ("cover", Some("a.3mf"), b"x"),
        ],
    )
    .await;
    assert_eq!(st, 400);
    let big = vec![0u8; 2000];
    let (st, _) = import(
        &app,
        &token,
        &[
            ("app", None, b"t"),
            ("external_id", None, b"x"),
            ("files", Some("a.stl"), &big),
        ],
    )
    .await;
    assert_eq!(st, 413);
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 0);
}

#[tokio::test]
async fn offline_upload_folder_is_a_conflict() {
    let app = TestApp::new().await;
    let (_, token) = create_token(&app).await;
    let (_, r) = import(&app, &token, &shapesmith("p-1", "Stern", b"v1")).await;
    let d = r["design_id"].as_i64().unwrap();
    // Empty upload folder while files are indexed = offline (not mounted).
    std::fs::remove_dir_all(app.cfg.managed_dir().join(d.to_string())).unwrap();
    let (st, _) = import(&app, &token, &shapesmith("p-1", "Stern", b"v2")).await;
    assert_eq!(st, 409);
}
