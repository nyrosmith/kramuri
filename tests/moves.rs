//! Nachtrag C: renames and moves (watcher events, rescan fallback, folder settings,
//! automatic names, moves between libraries, manual re-linking).

mod common;

use axum::body::Body;
use axum::http::Request;
use common::{TestApp, write};
use kramuri::indexer::rename::apply_rename;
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
    let bytes = common::body_bytes(r).await;
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

async fn name(app: &TestApp, design: i64) -> String {
    sqlx::query_scalar("SELECT name FROM design WHERE id = ?")
        .bind(design)
        .fetch_one(&app.state.db)
        .await
        .unwrap()
}

async fn overrides(app: &TestApp, lib: i64) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT folder, grouping FROM library_folder_grouping WHERE library_id = ? ORDER BY folder",
    )
    .bind(lib)
    .fetch_all(&app.state.db)
    .await
    .unwrap()
}

#[tokio::test]
async fn rename_event_for_a_file_rewrites_the_path_without_hashing() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("tiere/fuchs.svg"), b"<svg/>");
    write(&root.join("tiere/fuchs.jpg"), b"jpg");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app.hash_all().await;
    let d = app.design_of("tiere/fuchs.svg").await;
    let fid = app.file_id("tiere/fuchs.svg").await;
    app.add_tag(d, "rot").await;
    let hashed = app.state.indexer.hashed_count();

    std::fs::rename(
        root.join("tiere/fuchs.svg"),
        root.join("tiere/rotfuchs.svg"),
    )
    .unwrap();
    let n = apply_rename(
        &app.state,
        &root.join("tiere/fuchs.svg"),
        &root.join("tiere/rotfuchs.svg"),
    )
    .await
    .unwrap();
    assert_eq!(n, Some(1));
    assert_eq!(app.file_id("tiere/rotfuchs.svg").await, fid);
    assert_eq!(app.design_of("tiere/rotfuchs.svg").await, d);
    assert_eq!(app.tags(d).await, vec!["rot"]);
    assert_eq!(app.state.indexer.hashed_count(), hashed);
    // A following rescan finds everything consistent.
    let r = app.scan(lib).await;
    assert_eq!((r.new, r.missing, r.moved), (0, 0, 0));
    assert_eq!(app.state.indexer.hashed_count(), hashed);
}

#[tokio::test]
async fn automatic_names_follow_renames_until_edited() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("stern.svg"), b"<svg/>");
    write(&root.join("mond.svg"), b"<svg>m</svg>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app.hash_all().await;
    let stern = app.design_of("stern.svg").await;
    let mond = app.design_of("mond.svg").await;

    // Event: automatic name follows.
    std::fs::rename(root.join("stern.svg"), root.join("Weihnachtsstern.svg")).unwrap();
    apply_rename(
        &app.state,
        &root.join("stern.svg"),
        &root.join("Weihnachtsstern.svg"),
    )
    .await
    .unwrap();
    assert_eq!(name(&app, stern).await, "Weihnachtsstern");

    // Rescan fallback: follows as well.
    std::fs::rename(
        root.join("Weihnachtsstern.svg"),
        root.join("Stern-gross.svg"),
    )
    .unwrap();
    assert_eq!(app.scan(lib).await.moved, 1);
    assert_eq!(name(&app, stern).await, "Stern-gross");

    // Edited name stays fixed.
    send(
        &app,
        "PATCH",
        &format!("/api/designs/{mond}"),
        json!({ "name": "Halbmond" }),
    )
    .await;
    std::fs::rename(root.join("mond.svg"), root.join("vollmond.svg")).unwrap();
    app.scan(lib).await;
    assert_eq!(name(&app, mond).await, "Halbmond");
    assert_eq!(app.design_of("vollmond.svg").await, mond);

    // The default name followed nevertheless; both names are searchable.
    let detail = app.get_json(&format!("/api/designs/{mond}")).await;
    assert_eq!(detail["default_name"], "vollmond");
    for q in ["halbmond", "vollmond"] {
        let r = app.get_json(&format!("/api/designs?q={q}")).await;
        assert_eq!(r["items"][0]["id"], mond, "{q}");
    }

    // Clearing the custom title shows the default again, which then follows renames.
    send(
        &app,
        "PATCH",
        &format!("/api/designs/{mond}"),
        json!({ "name": "" }),
    )
    .await;
    assert_eq!(name(&app, mond).await, "vollmond");
    let r = app.get_json("/api/designs?q=halbmond").await;
    assert_eq!(r["total"], 0);
    std::fs::rename(root.join("vollmond.svg"), root.join("neumond.svg")).unwrap();
    app.scan(lib).await;
    assert_eq!(name(&app, mond).await, "neumond");
}

#[tokio::test]
async fn folder_rename_event_with_many_files_and_settings() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    for i in 0..320 {
        write(
            &root.join(format!("projekte/weihnachten/teil{i:03}.svg")),
            format!("<svg>{i}</svg>").as_bytes(),
        );
    }
    write(
        &root.join("projekte/weihnachten/archiv/alt.svg"),
        b"<svg>alt</svg>",
    );
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    send(
        &app,
        "PATCH",
        &format!("/api/libraries/{lib}"),
        json!({ "ignore_patterns": [".*", "projekte/weihnachten/archiv/**"] }),
    )
    .await;
    app.scan(lib).await;
    app.hash_all().await;
    send(
        &app,
        "PUT",
        &format!("/api/libraries/{lib}/folder-grouping"),
        json!({ "folder": "projekte/weihnachten", "grouping": "folder" }),
    )
    .await;
    let d = app.design_of("projekte/weihnachten/teil000.svg").await;
    app.add_tag(d, "markt").await;
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 1);
    let hashed = app.state.indexer.hashed_count();

    std::fs::rename(
        root.join("projekte/weihnachten"),
        root.join("projekte/advent"),
    )
    .unwrap();
    let n = apply_rename(
        &app.state,
        &root.join("projekte/weihnachten"),
        &root.join("projekte/advent"),
    )
    .await
    .unwrap();
    assert_eq!(n, Some(320));
    assert_eq!(
        app.state.indexer.hashed_count(),
        hashed,
        "no hashing on rename events"
    );
    assert_eq!(app.design_of("projekte/advent/teil319.svg").await, d);
    assert_eq!(app.tags(d).await, vec!["markt"]);
    // Folder design name follows the folder; settings moved with it.
    assert_eq!(name(&app, d).await, "advent");
    assert_eq!(
        overrides(&app, lib).await,
        vec![("projekte/advent".to_string(), "folder".to_string())]
    );
    let patterns = app.get_json(&format!("/api/libraries/{lib}")).await["ignore_patterns"].clone();
    assert_eq!(patterns, json!([".*", "projekte/advent/archiv/**"]));
    // Rescan: consistent, nothing hashed, still one design.
    let r = app.scan(lib).await;
    assert_eq!((r.new, r.missing), (0, 0));
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 1);
    assert_eq!(app.state.indexer.hashed_count(), hashed);
}

#[tokio::test]
async fn folder_rename_by_rescan_confirms_only_candidates() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    for i in 0..300 {
        write(
            &root.join(format!("sets/box/teil{i:03}.svg")),
            format!("<svg>{i}</svg>").as_bytes(),
        );
    }
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app.hash_all().await;
    send(
        &app,
        "PUT",
        &format!("/api/libraries/{lib}/folder-grouping"),
        json!({ "folder": "sets/box", "grouping": "folder" }),
    )
    .await;
    let d = app.design_of("sets/box/teil000.svg").await;
    app.add_tag(d, "kiste").await;
    let hashed = app.state.indexer.hashed_count();

    // Renamed while the app was not watching; plus unrelated new files.
    std::fs::rename(root.join("sets/box"), root.join("sets/kiste")).unwrap();
    for i in 0..5 {
        write(
            &root.join(format!("neu/x{i}.svg")),
            format!("<svg>neu{i}</svg>").as_bytes(),
        );
    }
    let r = app.scan(lib).await;
    assert_eq!((r.moved, r.new, r.missing), (300, 5, 300));
    // Only the 300 candidates (same size + mtime) were hashed during the scan.
    assert_eq!(app.state.indexer.hashed_count() - hashed, 300);
    assert_eq!(app.design_of("sets/kiste/teil299.svg").await, d);
    assert_eq!(app.tags(d).await, vec!["kiste"]);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM file WHERE status = 'missing'")
            .await,
        0
    );
    // Unambiguous: the folder setting moved.
    assert_eq!(
        overrides(&app, lib).await,
        vec![("sets/kiste".to_string(), "folder".to_string())]
    );
    assert_eq!(name(&app, d).await, "kiste");
}

#[tokio::test]
async fn ambiguous_folder_rename_leaves_an_orphaned_setting() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("box/a.svg"), b"<svg>a</svg>");
    write(&root.join("box/b.svg"), b"<svg>b</svg>");
    write(&root.join("keep.svg"), b"<svg>k</svg>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app.hash_all().await;
    send(
        &app,
        "PUT",
        &format!("/api/libraries/{lib}/folder-grouping"),
        json!({ "folder": "box", "grouping": "folder" }),
    )
    .await;

    // Split into two folders: no unique target.
    std::fs::create_dir_all(root.join("x")).unwrap();
    std::fs::create_dir_all(root.join("y")).unwrap();
    std::fs::rename(root.join("box/a.svg"), root.join("x/a.svg")).unwrap();
    std::fs::rename(root.join("box/b.svg"), root.join("y/b.svg")).unwrap();
    std::fs::remove_dir(root.join("box")).unwrap();
    app.scan(lib).await;
    assert_eq!(
        overrides(&app, lib).await,
        vec![("box".to_string(), "folder".to_string())]
    );
    let folders = app.get_json(&format!("/api/libraries/{lib}/folders")).await;
    let orphan = folders
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["folder"] == "box")
        .unwrap();
    assert_eq!(orphan["orphaned"], true);

    // Reassign to an existing folder.
    send(
        &app,
        "POST",
        &format!("/api/libraries/{lib}/folder-grouping/move"),
        json!({ "from": "box", "to": "x" }),
    )
    .await;
    assert_eq!(
        overrides(&app, lib).await,
        vec![("x".to_string(), "folder".to_string())]
    );
}

#[tokio::test]
async fn moves_between_libraries() {
    let app = TestApp::new().await;
    let a = app.lib_dir("a");
    let b = app.lib_dir("b");
    write(&a.join("fuchs.svg"), b"<svg>fuchs</svg>");
    write(&a.join("bleibt.svg"), b"<svg>x</svg>");
    write(&b.join("anderes.svg"), b"<svg>y</svg>");
    let la = app.add_library("a", &a, Strategy::Stem).await;
    let lb = app.add_library("b", &b, Strategy::Stem).await;
    app.scan(la).await;
    app.scan(lb).await;
    app.hash_all().await;
    let d = app.design_of("fuchs.svg").await;
    app.add_tag(d, "wandert").await;
    let fid = app.file_id("fuchs.svg").await;

    // A online: missing in A, found in B → relinked including library_id.
    std::fs::create_dir_all(b.join("neu")).unwrap();
    std::fs::rename(a.join("fuchs.svg"), b.join("neu/fuchs.svg")).unwrap();
    app.scan(la).await;
    let r = app.scan(lb).await;
    assert_eq!(r.moved, 1);
    assert_eq!(app.file_id("neu/fuchs.svg").await, fid);
    let lib_of: i64 = sqlx::query_scalar("SELECT library_id FROM file WHERE id = ?")
        .bind(fid)
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    assert_eq!(lib_of, lb);
    assert_eq!(app.tags(d).await, vec!["wandert"]);
}

#[tokio::test]
async fn move_while_source_offline_is_resolved_by_manual_relink() {
    let app = TestApp::new().await;
    let a = app.lib_dir("a");
    let b = app.lib_dir("b");
    write(&a.join("halter.stl"), b"solid h\nendsolid h\n");
    write(&a.join("anderes.svg"), b"<svg>a</svg>");
    write(&b.join("b.svg"), b"<svg>b</svg>");
    let la = app.add_library("a", &a, Strategy::Stem).await;
    let lb = app.add_library("b", &b, Strategy::Stem).await;
    app.scan(la).await;
    app.scan(lb).await;
    app.hash_all().await;
    let d = app.design_of("halter.stl").await;
    let fid = app.file_id("halter.stl").await;
    app.add_tag(d, "werkstatt").await;

    // A goes offline; meanwhile the file lands in B.
    let away = app.dir.path().join("a-away");
    std::fs::rename(&a, &away).unwrap();
    std::fs::copy(away.join("halter.stl"), b.join("halter.stl")).unwrap();
    std::fs::remove_file(away.join("halter.stl")).unwrap();
    assert!(app.scan(la).await.offline);
    let r = app.scan(lb).await;
    assert_eq!((r.new, r.moved), (1, 0), "source offline: treated as new");
    app.hash_all().await;

    // A back online, file missing there → candidates suggest B's file by hash.
    std::fs::rename(&away, &a).unwrap();
    app.scan(la).await;
    let status: String = sqlx::query_scalar("SELECT status FROM file WHERE id = ?")
        .bind(fid)
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    assert_eq!(status, "missing");
    let cands = app.get_json(&format!("/api/files/{fid}/candidates")).await;
    assert_eq!(cands[0]["library_name"], "b");
    assert!(
        cands[0]["reasons"]
            .as_array()
            .unwrap()
            .contains(&json!("hash"))
    );
    let chosen = cands[0]["file_id"].as_i64().unwrap();
    let chosen_design = cands[0]["design_id"].as_i64().unwrap();
    app.add_tag(chosen_design, "neu-gefunden").await;
    send(
        &app,
        "POST",
        &format!("/api/files/{fid}/relink"),
        json!({ "file_id": chosen }),
    )
    .await;

    let (lib_of, status, assignment): (i64, String, String) =
        sqlx::query_as("SELECT library_id, status, assignment FROM file WHERE id = ?")
            .bind(fid)
            .fetch_one(&app.state.db)
            .await
            .unwrap();
    assert_eq!(
        (lib_of, status.as_str(), assignment.as_str()),
        (lb, "present", "manual")
    );
    // The chosen file's own design was merged in and removed.
    assert_eq!(
        app.count(&format!(
            "SELECT COUNT(*) FROM design WHERE id = {chosen_design}"
        ))
        .await,
        0
    );
    assert_eq!(app.tags(d).await, vec!["neu-gefunden", "werkstatt"]);
    // Rescans don't undo it.
    app.scan(la).await;
    app.scan(lb).await;
    assert_eq!(app.design_of_in(lb, "halter.stl").await, d);
}

#[tokio::test]
async fn manual_relink_after_rename_and_edit_merges_metadata() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("deckel.svg"), b"<svg>v1</svg>");
    write(&root.join("sonst.svg"), b"<svg>s</svg>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app.hash_all().await;
    let d = app.design_of("deckel.svg").await;
    let fid = app.file_id("deckel.svg").await;
    app.add_tag(d, "holz").await;
    let c = send(&app, "POST", "/api/collections", json!({ "name": "Box" })).await;
    let cid = c["id"].as_i64().unwrap();

    // Renamed and edited: different hash, so no automatic match.
    std::fs::remove_file(root.join("deckel.svg")).unwrap();
    write(&root.join("deckel-v2.svg"), b"<svg>v2 changed</svg>");
    let r = app.scan(lib).await;
    assert_eq!((r.moved, r.new, r.missing), (0, 1, 1));
    let e = app.design_of("deckel-v2.svg").await;
    send(
        &app,
        "POST",
        &format!("/api/collections/{cid}/items"),
        json!({ "design_ids": [e] }),
    )
    .await;
    send(
        &app,
        "PUT",
        &format!("/api/designs/{e}/favorite"),
        json!({}),
    )
    .await;

    // Missing view lists it; the renamed file is the best candidate (name, folder, type).
    let missing = app.get_json("/api/files/missing").await;
    assert_eq!(missing[0]["file_id"].as_i64(), Some(fid));
    let cands = app.get_json(&format!("/api/files/{fid}/candidates")).await;
    assert_eq!(cands[0]["rel_path"], "deckel-v2.svg");
    let reasons = cands[0]["reasons"].as_array().unwrap();
    assert!(reasons.contains(&json!("name")) && reasons.contains(&json!("folder")));
    // Free search.
    let found = app
        .get_json(&format!("/api/files/{fid}/candidates?q=sonst"))
        .await;
    assert_eq!(found.as_array().unwrap().len(), 1);

    let chosen = cands[0]["file_id"].as_i64().unwrap();
    send(
        &app,
        "POST",
        &format!("/api/files/{fid}/relink"),
        json!({ "file_id": chosen }),
    )
    .await;
    assert_eq!(app.design_of("deckel-v2.svg").await, d);
    assert_eq!(
        app.count(&format!("SELECT COUNT(*) FROM design WHERE id = {e}"))
            .await,
        0
    );
    let detail = app.get_json(&format!("/api/designs/{d}")).await;
    assert_eq!(detail["favorite"], true);
    assert_eq!(detail["collections"][0]["name"], "Box");
    assert_eq!(detail["tags"], json!(["holz"]));
    assert_eq!(
        app.count("SELECT COUNT(*) FROM file WHERE status = 'missing'")
            .await,
        0
    );
    let r = app.scan(lib).await;
    assert_eq!((r.new, r.missing), (0, 0));
    assert_eq!(app.design_of("deckel-v2.svg").await, d);
}

/// End to end with the real watcher: inotify pairs renames inside the watched tree.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_watcher_applies_folder_rename_without_hashing() {
    let app = TestApp::with_config(|c| {
        c.watch_debounce_ms = 200;
        c.rescan_interval_secs = 0;
    })
    .await;
    let root = app.lib_dir("lib");
    for i in 0..50 {
        write(
            &root.join(format!("alt/teil{i}.svg")),
            format!("<svg>{i}</svg>").as_bytes(),
        );
    }
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app.hash_all().await;
    let fid = app.file_id("alt/teil7.svg").await;
    // Marks the startup scan: it sets last_scan_at again when it is done.
    sqlx::query("UPDATE library SET last_scan_at = 0 WHERE id = ?")
        .bind(lib)
        .execute(&app.state.db)
        .await
        .unwrap();
    kramuri::indexer::spawn(app.state.clone());
    // Wait for the startup scan to finish and the watcher to cover the library: a rename
    // while that scan walks the folder is seen by the scan as new files plus missing
    // ones, which are then hashed (correct, but not what this test checks).
    let wait_until = |secs: u64| std::time::Instant::now() + std::time::Duration::from_secs(secs);
    let deadline = wait_until(20);
    let mut settled = false;
    while std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let last: i64 = sqlx::query_scalar("SELECT last_scan_at FROM library WHERE id = ?")
            .bind(lib)
            .fetch_one(&app.state.db)
            .await
            .unwrap();
        let p = app.state.indexer.progress(lib);
        if last > 0 && !p.running && !p.walking && !p.queued && app.state.indexer.is_watched(lib) {
            settled = true;
            break;
        }
    }
    assert!(settled, "startup scan and watcher did not settle");
    let hashed = app.state.indexer.hashed_count();

    std::fs::rename(root.join("alt"), root.join("neu")).unwrap();
    let deadline = wait_until(10);
    let mut moved = false;
    while std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let rel: String = sqlx::query_scalar("SELECT rel_path FROM file WHERE id = ?")
            .bind(fid)
            .fetch_one(&app.state.db)
            .await
            .unwrap();
        if rel == "neu/teil7.svg" {
            moved = true;
            break;
        }
    }
    assert!(moved, "watcher rename was not applied");
    tokio::time::sleep(std::time::Duration::from_millis(800)).await;
    assert_eq!(
        app.state.indexer.hashed_count(),
        hashed,
        "rename via watcher must not hash"
    );
    assert_eq!(
        app.count("SELECT COUNT(*) FROM file WHERE status = 'missing'")
            .await,
        0
    );
}
