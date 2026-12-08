mod common;

use axum::body::Body;
use axum::http::Request;
use common::{TestApp, body_json, write};
use kramuri::library::grouping::Strategy;
use serde_json::Value;

async fn send(app: &TestApp, method: &str, uri: &str, body: &str) -> (u16, Value) {
    let resp = app
        .request(
            Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await;
    let status = resp.status().as_u16();
    let bytes = common::body_bytes(resp).await;
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn names(v: &Value) -> Vec<String> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn collection_order_and_filtering() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    for n in ["alpha", "beta", "gamma", "delta"] {
        write(&root.join(format!("{n}.svg")), n.as_bytes());
    }
    write(&root.join("foto.jpg"), b"j");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let id = |n: &'static str| app.design_of(Box::leak(format!("{n}.svg").into_boxed_str()));
    let (a, b, g, d) = (
        id("alpha").await,
        id("beta").await,
        id("gamma").await,
        id("delta").await,
    );
    let foto = app.design_of("foto.jpg").await;

    let (st, c) = send(
        &app,
        "POST",
        "/api/collections",
        r#"{"name":"Weihnachten 2024"}"#,
    )
    .await;
    assert_eq!(st, 200);
    let cid = c["id"].as_i64().unwrap();
    // Unique names (case-insensitive).
    assert_eq!(
        send(
            &app,
            "POST",
            "/api/collections",
            r#"{"name":"weihnachten 2024"}"#
        )
        .await
        .0,
        409
    );

    send(
        &app,
        "POST",
        &format!("/api/collections/{cid}/items"),
        &format!(r#"{{"design_ids":[{g},{a},{foto}]}}"#),
    )
    .await;
    // Adding again does not duplicate; new ones go to the end.
    let (_, c) = send(
        &app,
        "POST",
        &format!("/api/collections/{cid}/items"),
        &format!(r#"{{"design_ids":[{a},{d}]}}"#),
    )
    .await;
    assert_eq!(c["item_count"], 4);

    let q = "col:%22Weihnachten%202024%22";
    let r = app
        .get_json(&format!("/api/designs?q={q}&sort=manual"))
        .await;
    assert_eq!(names(&r), vec!["gamma", "alpha", "foto", "delta"]);

    // Reorder (partial list: the rest keeps its order after).
    assert_eq!(
        send(
            &app,
            "PUT",
            &format!("/api/collections/{cid}/order"),
            &format!(r#"{{"design_ids":[{d},{g}]}}"#)
        )
        .await
        .0,
        204
    );
    let r = app
        .get_json(&format!("/api/designs?q={q}&sort=manual"))
        .await;
    assert_eq!(names(&r), vec!["delta", "gamma", "alpha", "foto"]);

    // Base context + category filter = "collection within a category".
    let r = app
        .get_json(&format!("/api/designs?base={q}&q=kat:bild&sort=manual"))
        .await;
    assert_eq!(names(&r), vec!["foto"]);
    assert!(r["query"]["collections"].as_array().unwrap().is_empty());

    // Remove, cover, delete.
    send(
        &app,
        "POST",
        &format!("/api/collections/{cid}/items/remove"),
        &format!(r#"{{"design_ids":[{g}]}}"#),
    )
    .await;
    let (st, c) = send(
        &app,
        "PATCH",
        &format!("/api/collections/{cid}"),
        &format!(r#"{{"cover_design_id":{foto}}}"#),
    )
    .await;
    assert_eq!(st, 200);
    assert_eq!(c["cover_design_id"].as_i64(), Some(foto));
    assert_eq!(
        send(
            &app,
            "PATCH",
            &format!("/api/collections/{cid}"),
            &format!(r#"{{"cover_design_id":{b}}}"#)
        )
        .await
        .0,
        400
    );
    assert_eq!(
        send(&app, "DELETE", &format!("/api/collections/{cid}"), "")
            .await
            .0,
        204
    );
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 5);
    let _ = body_json;
}

#[tokio::test]
async fn design_in_many_collections_and_merge_keeps_membership() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("x.svg"), b"x");
    write(&root.join("y.svg"), b"y");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let x = app.design_of("x.svg").await;
    let y = app.design_of("y.svg").await;
    for name in ["Eins", "Zwei"] {
        let (_, c) = send(
            &app,
            "POST",
            "/api/collections",
            &format!(r#"{{"name":"{name}"}}"#),
        )
        .await;
        let cid = c["id"].as_i64().unwrap();
        send(
            &app,
            "POST",
            &format!("/api/collections/{cid}/items"),
            &format!(r#"{{"design_ids":[{y}]}}"#),
        )
        .await;
    }
    kramuri::design::merge(&app.state, &[x, y], x)
        .await
        .unwrap();
    let detail = app.get_json(&format!("/api/designs/{x}")).await;
    assert_eq!(detail["collections"].as_array().unwrap().len(), 2);
}
