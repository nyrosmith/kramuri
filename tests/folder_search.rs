mod common;

use common::{TestApp, write};
use kramuri::library::grouping::Strategy;
use serde_json::Value;

async fn setup() -> TestApp {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(
        &root.join("Weihnachten/Sterne/stern-klein.svg"),
        b"<svg>1</svg>",
    );
    write(&root.join("Weihnachten/Sterne/komet.svg"), b"<svg>2</svg>");
    write(&root.join("Weihnachten/baum.svg"), b"<svg>3</svg>");
    write(&root.join("Ostern/hase.svg"), b"<svg>4</svg>");
    write(&root.join("sterne-set.svg"), b"<svg>5</svg>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app
}

async fn search(app: &TestApp, q: &str) -> Value {
    let enc: String = q
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    app.get_json(&format!("/api/designs?q={enc}")).await
}

fn names(v: &Value) -> Vec<(String, String)> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["name"].as_str().unwrap().to_string(),
                i["tier"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn folder_segments_are_searchable_and_rank_last() {
    let app = setup().await;
    let r = search(&app, "weihnachten").await;
    let mut n = names(&r);
    n.sort();
    assert_eq!(
        n,
        vec![
            ("baum".to_string(), "folder".to_string()),
            ("komet".into(), "folder".into()),
            ("stern-klein".into(), "folder".into())
        ]
    );
    // Name hits (exact, then fuzzy) before hits only in the folder path.
    let r = search(&app, "sterne").await;
    assert_eq!(
        names(&r),
        vec![
            ("sterne-set".to_string(), "exact".to_string()),
            ("stern-klein".into(), "fuzzy".into()),
            ("komet".into(), "folder".into())
        ]
    );
    // Typos in folder names, via the dictionary.
    let r = search(&app, "weihnahcten").await;
    assert_eq!(r["total"], 3);
    // Substrings of folder names (trigram).
    assert_eq!(search(&app, "nachten").await["total"], 3);
}

#[tokio::test]
async fn folder_filter_and_facet() {
    let app = setup().await;
    let total = |v: Value| v["total"].as_i64().unwrap();
    assert_eq!(total(search(&app, "ordner:weihnachten").await), 3);
    assert_eq!(total(search(&app, "folder:Weihnachten/Sterne").await), 2);
    assert_eq!(total(search(&app, "ordner:/weihnachten/sterne/").await), 2);
    // Prefix on whole segments only.
    assert_eq!(total(search(&app, "ordner:Weih").await), 0);
    assert_eq!(total(search(&app, "-ordner:weihnachten").await), 2);
    assert_eq!(
        total(search(&app, "ordner:ostern,weihnachten/sterne").await),
        3
    );

    let r = search(&app, "").await;
    let facet: Vec<(String, i64)> = r["facets"]["folders"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["value"].as_str().unwrap().into(),
                f["count"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        facet,
        vec![("Weihnachten".to_string(), 3), ("Ostern".into(), 1)]
    );
    // Drill-down below a selected folder.
    let r = search(&app, "ordner:Weihnachten").await;
    assert_eq!(r["facets"]["folders"][0]["value"], "Weihnachten/Sterne");
    assert_eq!(r["facets"]["folders"][0]["count"], 2);
    assert_eq!(r["query"]["folders"][0], "Weihnachten");
}
