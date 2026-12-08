mod common;

use axum::body::Body;
use axum::http::{Request, header};
use common::{TestApp, body_json};

fn json_req(method: &str, uri: &str, body: &str, cookie: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("cookie", format!("kramuri_csrf=t; {cookie}"))
        .header("x-csrf-token", "t")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn session_from(resp: &axum::http::Response<Body>) -> String {
    resp.headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with("kramuri_session="))
        .map(|v| v.split(';').next().unwrap().to_string())
        .unwrap()
}

#[tokio::test]
async fn csrf_is_required_for_mutations() {
    let app = TestApp::new().await;
    // No header/cookie.
    let r = app
        .raw_request(
            Request::post("/api/collections")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name":"x"}"#))
                .unwrap(),
        )
        .await;
    assert_eq!(r.status(), 403);
    // Mismatch.
    let r = app
        .raw_request(
            Request::post("/api/collections")
                .header("content-type", "application/json")
                .header("cookie", "kramuri_csrf=a")
                .header("x-csrf-token", "b")
                .body(Body::from(r#"{"name":"x"}"#))
                .unwrap(),
        )
        .await;
    assert_eq!(r.status(), 403);
    // GET issues the cookie.
    let r = app
        .raw_request(Request::get("/api/info").body(Body::empty()).unwrap())
        .await;
    let c = r.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(
        c.starts_with("kramuri_csrf=") && c.contains("SameSite=Strict"),
        "{c}"
    );
    // Matching token works.
    assert_eq!(
        app.raw_request(json_req("POST", "/api/collections", r#"{"name":"x"}"#, ""))
            .await
            .status(),
        200
    );
}

#[tokio::test]
async fn open_instance_without_password() {
    let app = TestApp::new().await;
    let s = app.get_json("/api/session").await;
    assert_eq!(s["authenticated"], true);
    assert_eq!(s["password_set"], false);
    assert_eq!(app.get("/api/designs").await.status(), 200);
}

#[tokio::test]
async fn password_set_login_logout() {
    let app = TestApp::new().await;
    assert_eq!(
        app.raw_request(json_req(
            "PUT",
            "/api/password",
            r#"{"password":"kurz"}"#,
            ""
        ))
        .await
        .status(),
        400
    );
    let r = app
        .raw_request(json_req(
            "PUT",
            "/api/password",
            r#"{"password":"geheim123"}"#,
            "",
        ))
        .await;
    assert_eq!(r.status(), 204);
    let session = session_from(&r);

    // Without session: protected endpoints are locked, public ones are not.
    assert_eq!(app.get("/api/designs").await.status(), 401);
    assert_eq!(app.get("/api/files/1/preview").await.status(), 401);
    assert_eq!(app.get("/api/info").await.status(), 200);
    let s = app.get_json("/api/session").await;
    assert_eq!(
        (s["authenticated"].as_bool(), s["password_set"].as_bool()),
        (Some(false), Some(true))
    );

    // The session from setting the password works.
    let r = app
        .raw_request(json_req("GET", "/api/designs", "", &session))
        .await;
    assert_eq!(r.status(), 200);

    // Login.
    assert_eq!(
        app.raw_request(json_req(
            "POST",
            "/api/login",
            r#"{"password":"falsch"}"#,
            ""
        ))
        .await
        .status(),
        401
    );
    let r = app
        .raw_request(json_req(
            "POST",
            "/api/login",
            r#"{"password":"geheim123"}"#,
            "",
        ))
        .await;
    assert_eq!(r.status(), 204);
    let cookie = r.headers()[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"),
        "{cookie}"
    );
    let session = session_from(&r);
    assert_eq!(
        app.raw_request(json_req("GET", "/api/designs", "", &session))
            .await
            .status(),
        200
    );

    // Changing requires the current password.
    assert_eq!(
        app.raw_request(json_req(
            "PUT",
            "/api/password",
            r#"{"current":"nope","password":null}"#,
            &session
        ))
        .await
        .status(),
        403
    );

    // Logout ends the session.
    assert_eq!(
        app.raw_request(json_req("POST", "/api/logout", "", &session))
            .await
            .status(),
        204
    );
    assert_eq!(
        app.raw_request(json_req("GET", "/api/designs", "", &session))
            .await
            .status(),
        401
    );
}

#[tokio::test]
async fn env_password_cannot_be_changed() {
    let app = TestApp::with_config(|c| c.password = Some("vom-env-123".into())).await;
    assert_eq!(app.get("/api/designs").await.status(), 401);
    let r = app
        .raw_request(json_req(
            "POST",
            "/api/login",
            r#"{"password":"vom-env-123"}"#,
            "",
        ))
        .await;
    assert_eq!(r.status(), 204);
    let session = session_from(&r);
    let r = app
        .raw_request(json_req(
            "PUT",
            "/api/password",
            r#"{"current":"vom-env-123","password":null}"#,
            &session,
        ))
        .await;
    assert_eq!(r.status(), 409);
    let s = body_json(
        app.raw_request(json_req("GET", "/api/session", "", &session))
            .await,
    )
    .await;
    assert_eq!(s["password_from_env"], true);
}

#[tokio::test]
async fn user_themes_and_settings() {
    let app = TestApp::new().await;
    let r = app
        .raw_request(json_req("POST", "/api/themes", r##"{"name":"Werkstatt Grün","schemaVersion":1,"base":"dark","tokens":{"color-accent":"#4fb37a"}}"##, ""))
        .await;
    assert_eq!(r.status(), 200);
    let id = body_json(r).await["id"].as_str().unwrap().to_string();
    assert_eq!(id, "werkstatt-gr-n");
    std::fs::write(app.cfg.themes_dir().join("kaputt.json"), "{ nope").unwrap();
    let list = app.get_json("/api/themes").await;
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert_eq!(list[1]["theme"]["base"], "dark");
    assert!(list[0]["error"].is_string());
    assert_eq!(
        app.raw_request(json_req("DELETE", "/api/themes/..%2Fkramuri", "", ""))
            .await
            .status(),
        400
    );
    assert_eq!(
        app.raw_request(json_req("DELETE", &format!("/api/themes/{id}"), "", ""))
            .await
            .status(),
        204
    );

    let r = app
        .raw_request(json_req(
            "PUT",
            "/api/settings",
            r#"{"theme":"dark","custom_css":"body{}","show_folder_facet":true}"#,
            "",
        ))
        .await;
    assert_eq!(r.status(), 200);
    let s = app.get_json("/api/settings").await;
    assert_eq!(s["theme"], "dark");
    assert_eq!(s["show_folder_facet"], true);
    assert_eq!(
        app.raw_request(json_req("PUT", "/api/settings", r#"{"evil":1}"#, ""))
            .await
            .status(),
        400
    );
}
