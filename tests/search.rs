mod common;

use common::{TestApp, write};
use kramuri::library::grouping::Strategy;
use serde_json::Value;

async fn setup() -> (TestApp, i64) {
    let app = TestApp::new().await;
    let root = app.lib_dir("laser");
    write(&root.join("Weihnachtsfuchs_v2.svg"), b"<svg/>");
    write(&root.join("fuchs.svg"), b"<svg>1</svg>");
    write(&root.join("fuchs.lbrn2"), b"lb");
    write(&root.join("Fuchsbau.svg"), b"<svg>2</svg>");
    write(&root.join("Schlüsselanhänger.svg"), b"<svg>3</svg>");
    write(&root.join("hase.svg"), b"<svg>4</svg>");
    write(&root.join("weihnachten/stern.svg"), b"<svg>5</svg>");
    write(&root.join("weihnachten/stern.jpg"), b"jpg");
    write(&root.join("box.stl"), b"solid x\nendsolid x\n");
    write(&root.join("box.FCStd"), b"PK");
    write(&root.join("elefant.svg"), b"<svg>6</svg>");
    let lib = app.add_library("Laser NAS", &root, Strategy::Stem).await;
    app.scan(lib).await;
    (app, lib)
}

async fn search(app: &TestApp, q: &str) -> Value {
    let q = urlencode(q);
    app.get_json(&format!("/api/designs?q={q}&limit=200")).await
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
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
async fn exact_partial_and_fuzzy_ranking() {
    let (app, _) = setup().await;
    let r = search(&app, "fuchs").await;
    let n = names(&r);
    // Exact word first, then prefix/substring matches ("Fuchsbau", "Weihnachtsfuchs_v2").
    assert_eq!(n[0], "fuchs");
    assert!(n.contains(&"Fuchsbau".to_string()));
    assert!(
        n.contains(&"Weihnachtsfuchs_v2".to_string()),
        "compound via trigram: {n:?}"
    );
    assert_eq!(r["items"][0]["tier"], "exact");
    assert_eq!(r["items"][1]["tier"], "partial");
    assert!(!n.contains(&"hase".to_string()));
}

#[tokio::test]
async fn diacritics_are_ignored() {
    let (app, _) = setup().await;
    assert_eq!(
        names(&search(&app, "schlussel").await),
        vec!["Schlüsselanhänger"]
    );
    assert_eq!(
        names(&search(&app, "SCHLÜSSELANHÄNGER").await),
        vec!["Schlüsselanhänger"]
    );
}

#[tokio::test]
async fn fuzzy_tolerance_depends_on_length() {
    let (app, _) = setup().await;
    // 5 chars, 1 typo → found (fuzzy tier, after exact/partial matches)
    let r = search(&app, "fuchz").await;
    assert!(names(&r).contains(&"fuchs".to_string()), "{:?}", names(&r));
    let fuchs = r["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == "fuchs")
        .unwrap();
    assert_eq!(fuchs["tier"], "fuzzy");
    // 3 chars: no tolerance
    assert!(names(&search(&app, "hsa").await).is_empty());
    // 4 chars, 1 typo ok; 2 typos not
    assert_eq!(names(&search(&app, "hade").await), vec!["hase"]);
    assert!(names(&search(&app, "hxde").await).is_empty());
    // 7 chars ("elefant"), 2 typos → too many
    assert!(names(&search(&app, "elwfanz").await).is_empty());
    assert_eq!(names(&search(&app, "elefamt").await), vec!["elefant"]);
    // ≥ 8 chars: 2 typos allowed, 3 not
    assert_eq!(
        names(&search(&app, "weinachtsfuchz").await),
        vec!["Weihnachtsfuchs_v2"]
    );
    assert!(names(&search(&app, "weinachtzfuchz").await).is_empty());
}

#[tokio::test]
async fn ranking_exact_before_partial_before_fuzzy() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("stern.svg"), b"<svg/>");
    write(&root.join("sternchen.svg"), b"<svg>1</svg>");
    write(&root.join("stein.svg"), b"<svg>2</svg>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let r = search(&app, "stern").await;
    assert_eq!(names(&r), vec!["stern", "sternchen", "stein"]);
    let tiers: Vec<&str> = r["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["tier"].as_str().unwrap())
        .collect();
    assert_eq!(tiers, vec!["exact", "partial", "fuzzy"]);
}

#[tokio::test]
async fn did_you_mean() {
    let (app, _) = setup().await;
    let r = search(&app, "elefamt").await;
    assert_eq!(r["suggestion"], "elefant");
    let r = search(&app, "kat:laser hasr").await;
    assert_eq!(r["suggestion"], "kat:vector hase");
    // Enough exact hits: no suggestion.
    assert!(search(&app, "fuchs").await["suggestion"].is_null());
}

#[tokio::test]
async fn filter_syntax_and_localized_categories() {
    let (app, _) = setup().await;
    let all_vector = names(&search(&app, "kat:vector").await);
    assert_eq!(names(&search(&app, "kat:laser").await), all_vector);
    assert_eq!(names(&search(&app, "cat:Vektor").await), all_vector);
    assert!(all_vector.contains(&"fuchs".to_string()));
    assert!(!all_vector.contains(&"box".to_string()));
    assert_eq!(names(&search(&app, "kat:cad").await), vec!["box"]);
    assert_eq!(names(&search(&app, "kat:3d").await), vec!["box"]);
    assert_eq!(names(&search(&app, "typ:lbrn2").await), vec!["fuchs"]);
    assert_eq!(names(&search(&app, "kat:bild").await), vec!["stern"]);
    assert_eq!(names(&search(&app, "-kat:vector").await), vec!["box"]);
    assert_eq!(
        names(&search(&app, r#"lib:"laser nas" kat:cad"#).await),
        vec!["box"]
    );
    // The parsed query comes back as structure.
    let r = search(&app, "kat:laser fuchs").await;
    assert_eq!(r["query"]["categories"][0], "vector");
    assert_eq!(r["query"]["text"][0], "fuchs");
}

#[tokio::test]
async fn tags_and_or_not_and_facet_counts() {
    let (app, _) = setup().await;
    let fuchs = app.design_of("fuchs.svg").await;
    let hase = app.design_of("hase.svg").await;
    let stern = app.design_of("weihnachten/stern.svg").await;
    app.add_tag(fuchs, "holz").await;
    app.add_tag(fuchs, "tier").await;
    app.add_tag(hase, "tier").await;
    app.add_tag(hase, "acryl").await;
    app.add_tag(stern, "holz").await;
    app.add_tag(stern, "test").await;

    assert_eq!(
        names(&search(&app, "tag:tier tag:holz").await),
        vec!["fuchs"]
    );
    assert_eq!(
        names(&search(&app, "tag:holz,acryl").await),
        vec!["fuchs", "hase", "stern"]
    );
    assert_eq!(
        names(&search(&app, "tag:holz -tag:test").await),
        vec!["fuchs"]
    );
    assert_eq!(
        names(&search(&app, "tag:Holz").await),
        vec!["fuchs", "stern"]
    );

    let r = search(&app, "tag:holz").await;
    let facet = |dim: &str, value: &str| -> i64 {
        r["facets"][dim]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["value"] == value)
            .map(|f| f["count"].as_i64().unwrap())
            .unwrap_or(0)
    };
    assert_eq!(facet("tags", "holz"), 2);
    assert_eq!(facet("tags", "tier"), 1);
    assert_eq!(facet("tags", "test"), 1);
    assert_eq!(facet("categories", "vector"), 2);
    assert_eq!(facet("categories", "image"), 1);
    assert_eq!(facet("libraries", "Laser NAS"), 2);
    assert_eq!(r["total"], 2);

    // Category facet is disjunctive: selecting a category keeps the others countable.
    let r = search(&app, "kat:cad").await;
    let cats = r["facets"]["categories"].as_array().unwrap();
    assert!(
        cats.iter()
            .any(|c| c["value"] == "vector" && c["count"].as_i64().unwrap() > 1)
    );
}

#[tokio::test]
async fn favorites_status_and_sorting() {
    let (app, _) = setup().await;
    let hase = app.design_of("hase.svg").await;
    let r = app
        .request(
            axum::http::Request::put(format!("/api/designs/{hase}/favorite"))
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(r.status(), 204);
    assert_eq!(names(&search(&app, "fav:ja").await), vec!["hase"]);
    assert_eq!(search(&app, "").await["facets"]["favorite"], 1);
    assert!(!names(&search(&app, "fav:nein").await).contains(&"hase".to_string()));

    std::fs::remove_file(app.dir.path().join("laser/elefant.svg")).unwrap();
    let lib: i64 = sqlx::query_scalar("SELECT id FROM library WHERE kind = 'external'")
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    app.scan(lib).await;
    assert_eq!(
        names(&search(&app, "status:fehlend").await),
        vec!["elefant"]
    );
    assert_eq!(search(&app, "").await["facets"]["missing"], 1);

    let by_name = names(&app.get_json("/api/designs?sort=name&limit=200").await);
    let mut sorted = by_name.clone();
    sorted.sort_by_key(|s| s.to_lowercase());
    assert_eq!(by_name, sorted);
}

#[tokio::test]
async fn duplicates_filter() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("a/eins.svg"), b"<svg>same</svg>");
    write(&root.join("b/zwei.svg"), b"<svg>same</svg>");
    write(&root.join("c/drei.svg"), b"<svg>other</svg>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app.hash_all().await;
    assert_eq!(
        names(&search(&app, "status:duplikat").await),
        vec!["eins", "zwei"]
    );
    let d = app.design_of("a/eins.svg").await;
    let detail = app.get_json(&format!("/api/designs/{d}")).await;
    assert_eq!(detail["files"][0]["duplicates"][0]["design_name"], "zwei");
    // Original location: absolute path on the server.
    let path = std::path::PathBuf::from(detail["files"][0]["path"].as_str().unwrap());
    assert!(path.is_absolute());
    assert_eq!(
        dunce::canonicalize(&path).unwrap(),
        dunce::canonicalize(root.join("a/eins.svg")).unwrap()
    );
}

#[tokio::test]
async fn search_follows_renames_and_tags() {
    let (app, _) = setup().await;
    let hase = app.design_of("hase.svg").await;
    let r = app
        .request(
            axum::http::Request::patch(format!("/api/designs/{hase}"))
                .header("content-type", "application/json")
                .body(axum::body::Body::from(
                    r#"{"name":"Osterhase","description":"Für Ostern"}"#,
                ))
                .unwrap(),
        )
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(names(&search(&app, "osterhase").await), vec!["Osterhase"]);
    // Exact hit in the description first; "stern" follows as fuzzy match (1 edit).
    assert_eq!(
        names(&search(&app, "ostern").await),
        vec!["Osterhase", "stern"]
    );
    let r = app
        .request(
            axum::http::Request::post("/api/designs/tags")
                .header("content-type", "application/json")
                .body(axum::body::Body::from(format!(
                    r#"{{"design_ids":[{hase}],"add":["  Frühling "]}}"#
                )))
                .unwrap(),
        )
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(app.tags(hase).await, vec!["frühling"]);
    assert_eq!(names(&search(&app, "fruhling").await), vec!["Osterhase"]);
}
