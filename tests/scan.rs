mod common;

use common::{TestApp, set_mtime, write};
use kramuri::indexer::scan::{ScanOptions, scan_library};
use kramuri::library::grouping::Strategy;

#[tokio::test]
async fn new_files_are_inventoried_and_grouped_by_stem() {
    let app = TestApp::new().await;
    let root = app.lib_dir("laser");
    write(&root.join("tiere/Fuchs.SVG"), b"<svg/>");
    write(&root.join("tiere/fuchs.lbrn2"), b"lb");
    write(&root.join("tiere/fuchs.jpg"), b"jpg");
    write(&root.join("tiere/hase.svg"), b"<svg/>");
    write(&root.join(".hidden/secret.svg"), b"<svg/>");
    write(&root.join(".DS_Store"), b"x");
    let lib = app.add_library("laser", &root, Strategy::Stem).await;

    let report = app.scan(lib).await;
    assert_eq!(report.new, 4);
    assert_eq!(
        app.designs().await,
        vec![
            (
                "Fuchs".into(),
                vec![
                    "laser:tiere/Fuchs.SVG".into(),
                    "laser:tiere/fuchs.jpg".into(),
                    "laser:tiere/fuchs.lbrn2".into()
                ]
            ),
            ("hase".into(), vec!["laser:tiere/hase.svg".into()]),
        ]
    );
    // LightBurn has no handler but the right category.
    let cat: String =
        sqlx::query_scalar("SELECT category FROM file WHERE rel_path = 'tiere/fuchs.lbrn2'")
            .fetch_one(&app.state.db)
            .await
            .unwrap();
    assert_eq!(cat, "vector");
    let phase: String = sqlx::query_scalar("SELECT init_phase FROM library WHERE id = ?")
        .bind(lib)
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    assert_eq!(phase, "hashing");
}

#[tokio::test]
async fn changed_files_are_rehashed_only_when_size_or_mtime_change() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    let f = root.join("a.svg");
    write(&f, b"<svg/>");
    set_mtime(&f, 1_000_000);
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app.hash_all().await;
    assert_eq!(app.state.indexer.hashed_count(), 1);

    // Unchanged: no rehash.
    let r = app.scan(lib).await;
    assert_eq!(r.changed, 0);
    app.hash_all().await;
    assert_eq!(app.state.indexer.hashed_count(), 1);

    // Changed content and mtime: rehash, same file row and design.
    let id_before = app.file_id("a.svg").await;
    write(&f, b"<svg width='2'/>");
    set_mtime(&f, 1_000_100);
    let r = app.scan(lib).await;
    assert_eq!(r.changed, 1);
    app.hash_all().await;
    assert_eq!(app.state.indexer.hashed_count(), 2);
    assert_eq!(app.file_id("a.svg").await, id_before);
    let size: i64 = sqlx::query_scalar("SELECT size FROM file WHERE id = ?")
        .bind(id_before)
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    assert_eq!(size, 16);
}

#[tokio::test]
async fn moved_file_keeps_design_and_tags() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("alt/fuchs.svg"), b"<svg>fuchs</svg>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app.hash_all().await;
    let design = app.design_of("alt/fuchs.svg").await;
    let file = app.file_id("alt/fuchs.svg").await;
    app.add_tag(design, "holz").await;

    std::fs::create_dir_all(root.join("neu")).unwrap();
    std::fs::rename(root.join("alt/fuchs.svg"), root.join("neu/Fuchs-final.svg")).unwrap();
    let r = app.scan(lib).await;
    assert_eq!((r.moved, r.new, r.missing), (1, 0, 1));
    assert_eq!(app.file_id("neu/Fuchs-final.svg").await, file);
    assert_eq!(app.design_of("neu/Fuchs-final.svg").await, design);
    assert_eq!(app.tags(design).await, vec!["holz"]);
    assert_eq!(app.file_status("neu/Fuchs-final.svg").await, "present");
}

#[tokio::test]
async fn ambiguous_move_between_duplicates_creates_new_file() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    // Same mtime everywhere: only size + mtime twins are hashed during the scan, and
    // writes that straddle a second boundary made this test flaky.
    write(&root.join("a/x.svg"), b"<svg>same</svg>");
    write(&root.join("b/y.svg"), b"<svg>same</svg>");
    set_mtime(&root.join("a/x.svg"), 1_700_000_000);
    set_mtime(&root.join("b/y.svg"), 1_700_000_000);
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app.hash_all().await;

    std::fs::remove_file(root.join("a/x.svg")).unwrap();
    std::fs::remove_file(root.join("b/y.svg")).unwrap();
    write(&root.join("c/z.svg"), b"<svg>same</svg>");
    set_mtime(&root.join("c/z.svg"), 1_700_000_000);
    let r = app.scan(lib).await;
    assert_eq!((r.moved, r.new, r.missing), (0, 1, 2));
    assert_eq!(app.file_status("a/x.svg").await, "missing");
    assert_eq!(app.file_status("b/y.svg").await, "missing");
    // The hash computed for the move check is kept.
    let hash: Option<String> =
        sqlx::query_scalar("SELECT hash FROM file WHERE rel_path = 'c/z.svg'")
            .fetch_one(&app.state.db)
            .await
            .unwrap();
    assert!(hash.is_some());
}

#[tokio::test]
async fn deleted_file_becomes_missing_and_design_survives() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("a.svg"), b"<svg/>");
    write(&root.join("keep.svg"), b"<svg>k</svg>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let design = app.design_of("a.svg").await;
    app.add_tag(design, "wichtig").await;

    std::fs::remove_file(root.join("a.svg")).unwrap();
    let r = app.scan(lib).await;
    assert_eq!(r.missing, 1);
    assert_eq!(app.file_status("a.svg").await, "missing");
    assert_eq!(app.tags(design).await, vec!["wichtig"]);

    // Coming back restores it.
    write(&root.join("a.svg"), b"<svg/>");
    let r = app.scan(lib).await;
    assert_eq!(r.restored, 1);
    assert_eq!(app.file_status("a.svg").await, "present");
    assert_eq!(app.design_of("a.svg").await, design);
}

#[tokio::test]
async fn offline_library_marks_nothing_missing() {
    let app = TestApp::new().await;
    let root = app.lib_dir("nas");
    write(&root.join("a.svg"), b"<svg/>");
    write(&root.join("sub/b.stl"), b"solid x\nendsolid x\n");
    let lib = app.add_library("nas", &root, Strategy::Stem).await;
    app.scan(lib).await;

    // Root gone entirely.
    std::fs::rename(&root, app.dir.path().join("nas-away")).unwrap();
    let r = app.scan(lib).await;
    assert!(r.offline);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM file WHERE status = 'missing'")
            .await,
        0
    );
    let status: String = sqlx::query_scalar("SELECT status FROM library WHERE id = ?")
        .bind(lib)
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    assert_eq!(status, "offline");

    // Empty mount point (NAS not mounted) is offline as well.
    std::fs::create_dir_all(&root).unwrap();
    let r = app.scan(lib).await;
    assert!(r.offline);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM file WHERE status = 'missing'")
            .await,
        0
    );

    // Back online.
    std::fs::remove_dir(&root).unwrap();
    std::fs::rename(app.dir.path().join("nas-away"), &root).unwrap();
    let r = app.scan(lib).await;
    assert!(!r.offline);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM file WHERE status = 'present'")
            .await,
        2
    );
}

#[tokio::test]
async fn missing_files_expire_after_retention() {
    let app = TestApp::with_config(|c| c.missing_retention_days = 30).await;
    let root = app.lib_dir("lib");
    write(&root.join("gone.svg"), b"<svg/>");
    write(&root.join("stays.svg"), b"<svg>s</svg>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let design = app.design_of("gone.svg").await;
    app.add_tag(design, "x").await;
    std::fs::remove_file(root.join("gone.svg")).unwrap();
    app.scan(lib).await;

    // Within the retention period nothing is removed.
    let r = app.scan(lib).await;
    assert_eq!(r.expired, 0);
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 2);

    // Pretend the file went missing 31 days ago.
    sqlx::query(
        "UPDATE file SET missing_since = missing_since - 31 * 86400 WHERE rel_path = 'gone.svg'",
    )
    .execute(&app.state.db)
    .await
    .unwrap();
    let r = app.scan(lib).await;
    assert_eq!(r.expired, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM file").await, 1);
    // Design without files is gone, including its tags.
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 1);
    assert_eq!(app.count("SELECT COUNT(*) FROM design_tag").await, 0);
}

#[tokio::test]
async fn design_without_present_files_survives_until_all_expire() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("f.svg"), b"<svg/>");
    write(&root.join("f.png"), b"png");
    // Keeps the root non-empty (an empty root counts as unmounted).
    write(&root.join("other.txt"), b"x");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    std::fs::remove_file(root.join("f.svg")).unwrap();
    app.scan(lib).await;
    std::fs::remove_file(root.join("f.png")).unwrap();
    app.scan(lib).await;
    sqlx::query(
        "UPDATE file SET missing_since = missing_since - 31 * 86400 WHERE rel_path = 'f.svg'",
    )
    .execute(&app.state.db)
    .await
    .unwrap();
    app.scan(lib).await;
    // One file expired, the other is still within its period: design remains.
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 2);
    sqlx::query(
        "UPDATE file SET missing_since = missing_since - 31 * 86400 WHERE status = 'missing'",
    )
    .execute(&app.state.db)
    .await
    .unwrap();
    app.scan(lib).await;
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 1);
}

#[tokio::test]
async fn removing_a_library_keeps_designs_with_files_elsewhere() {
    let app = TestApp::new().await;
    let a = app.lib_dir("a");
    let b = app.lib_dir("b");
    write(&a.join("fuchs.svg"), b"<svg/>");
    write(&a.join("only-a.svg"), b"<svg>a</svg>");
    write(&b.join("fuchs.stl"), b"solid\nendsolid\n");
    let la = app.add_library("a", &a, Strategy::Stem).await;
    let lb = app.add_library("b", &b, Strategy::Stem).await;
    app.scan(la).await;
    app.scan(lb).await;
    let d_svg = app.design_of("fuchs.svg").await;
    let d_stl = app.design_of("fuchs.stl").await;
    kramuri::design::merge(&app.state, &[d_svg, d_stl], d_svg)
        .await
        .unwrap();
    app.add_tag(d_svg, "fuchs").await;
    let only_a = app.design_of("only-a.svg").await;
    app.add_tag(only_a, "weg").await;

    let impact = app
        .get_json(&format!("/api/libraries/{la}/removal-impact"))
        .await;
    assert_eq!(impact["designs_deleted"], 1);
    assert_eq!(impact["designs_kept"], 1);

    let resp = app
        .request(
            axum::http::Request::delete(format!("/api/libraries/{la}"))
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await;
    assert!(resp.status().is_success());
    assert_eq!(
        app.designs().await,
        vec![("fuchs".into(), vec!["b:fuchs.stl".into()])]
    );
    assert_eq!(app.tags(d_svg).await, vec!["fuchs"]);
    assert_eq!(
        app.count(
            "SELECT COUNT(*) FROM tag t JOIN design_tag dt ON dt.tag_id = t.id WHERE t.name = 'weg'"
        )
        .await,
        0
    );
    // Files on disk are untouched.
    assert!(a.join("fuchs.svg").exists());
}

#[tokio::test]
async fn interrupted_initialization_resumes() {
    let mut app = TestApp::new().await;
    let root = app.lib_dir("lib");
    for i in 0..30 {
        write(
            &root.join(format!("d{}/f{i}.svg", i % 3)),
            format!("<svg>{i}</svg>").as_bytes(),
        );
    }
    let lib = app.add_library("lib", &root, Strategy::Stem).await;

    // Inventory stops after 10 new files.
    let r = scan_library(
        &app.state,
        lib,
        &ScanOptions {
            stop_after: Some(10),
        },
    )
    .await
    .unwrap();
    assert!(r.interrupted);
    assert_eq!(app.count("SELECT COUNT(*) FROM file").await, 10);
    let phase: String = sqlx::query_scalar("SELECT init_phase FROM library WHERE id = ?")
        .bind(lib)
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    assert_eq!(phase, "inventory");

    // "Restart": inventory continues with the remaining files.
    app.restart().await;
    let r = app.scan(lib).await;
    assert_eq!(r.new, 20);
    assert_eq!(app.count("SELECT COUNT(*) FROM file").await, 30);

    // Hash a part, restart again, only the rest is hashed.
    kramuri::indexer::hash::hash_batch(&app.state, 12)
        .await
        .unwrap();
    app.restart().await;
    app.hash_all().await;
    assert_eq!(app.state.indexer.hashed_count(), 18);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM file WHERE hash IS NULL")
            .await,
        0
    );
    let phase: String = sqlx::query_scalar("SELECT init_phase FROM library WHERE id = ?")
        .bind(lib)
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    assert_eq!(phase, "processing");
}

#[tokio::test]
async fn duplicates_are_all_indexed() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("a/fuchs.svg"), b"<svg>dup</svg>");
    write(&root.join("b/kopie.svg"), b"<svg>dup</svg>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    app.hash_all().await;
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 2);
    assert_eq!(app.count("SELECT COUNT(DISTINCT hash) FROM file").await, 1);
}

#[tokio::test]
async fn removal_does_not_wait_for_a_running_scan() {
    let app = TestApp::new().await;
    let root = app.lib_dir("nas");
    write(&root.join("a.svg"), b"<svg/>");
    let lib = app.add_library("nas", &root, Strategy::Stem).await;
    app.scan(lib).await;

    // A long scan (e.g. of a network share) holds the lock.
    let guard = app.state.indexer.lock_scans("slow scan").await;
    let start = std::time::Instant::now();
    let resp = app
        .request(
            axum::http::Request::delete(format!("/api/libraries/{lib}"))
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(resp.status(), 202);
    assert!(start.elapsed() < std::time::Duration::from_secs(10));
    let l = app.get_json(&format!("/api/libraries/{lib}")).await;
    assert_eq!(l["removing"], true);

    // Once the scan is done, the removal finishes in the background.
    drop(guard);
    for _ in 0..100 {
        if app
            .count("SELECT COUNT(*) FROM library WHERE kind = 'external'")
            .await
            == 0
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(
        app.count("SELECT COUNT(*) FROM library WHERE kind = 'external'")
            .await,
        0
    );
    assert_eq!(
        app.count("SELECT COUNT(*) FROM instance_setting WHERE key LIKE 'removing_library.%'")
            .await,
        0
    );
    // Scans requested for it meanwhile are no-ops.
    assert!(
        kramuri::indexer::scan::scan_library(&app.state, lib, &Default::default())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn cancelling_stops_the_scan_of_that_library_only() {
    let app = TestApp::new().await;
    let scan = app.state.indexer.scan_started(7);
    assert!(!app.state.indexer.cancel_scan(8));
    assert!(app.state.indexer.cancel_scan(7));
    assert!(scan.cancel.load(std::sync::atomic::Ordering::Relaxed));
    app.state.indexer.scan_finished();
    assert!(!app.state.indexer.cancel_scan(7));
}

#[tokio::test]
async fn reachability_check_follows_an_unmounted_share() {
    let app = TestApp::new().await;
    let root = app.lib_dir("nas");
    write(&root.join("a.svg"), b"<svg/>");
    let lib = app.add_library("nas", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let status = |app: &TestApp| {
        let db = app.state.db.clone();
        async move {
            sqlx::query_scalar::<_, String>("SELECT status FROM library WHERE id = ?")
                .bind(lib)
                .fetch_one(&db)
                .await
                .unwrap()
        }
    };
    assert_eq!(status(&app).await, "online");

    // Unmounted: the folder is gone (or empty), no scan involved.
    let away = root.with_extension("away");
    std::fs::rename(&root, &away).unwrap();
    assert_eq!(
        kramuri::indexer::check_reachability(&app.state)
            .await
            .unwrap(),
        vec![lib]
    );
    assert_eq!(status(&app).await, "offline");
    // Files stay present: nothing was scanned.
    assert_eq!(app.file_status("a.svg").await, "present");

    std::fs::rename(&away, &root).unwrap();
    assert_eq!(
        kramuri::indexer::check_reachability(&app.state)
            .await
            .unwrap(),
        vec![lib]
    );
    assert_eq!(status(&app).await, "online");
    assert!(
        kramuri::indexer::check_reachability(&app.state)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn system_junk_and_newly_ignored_files_leave_the_index() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("box/box.svg"), b"<svg/>");
    write(&root.join("box/(1).DS_Store"), b"junk");
    write(&root.join("old/old.svg"), b"<svg/>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    assert_eq!(
        app.count("SELECT COUNT(*) FROM file").await,
        2,
        "junk is never indexed"
    );

    // A pattern added later removes the files instead of marking them missing.
    sqlx::query("UPDATE library SET ignore_patterns = ? WHERE id = ?")
        .bind(r#"[".*", "old"]"#)
        .bind(lib)
        .execute(&app.state.db)
        .await
        .unwrap();
    app.scan(lib).await;
    assert_eq!(app.count("SELECT COUNT(*) FROM file").await, 1);
    assert_eq!(
        app.count("SELECT COUNT(*) FROM file WHERE status = 'missing'")
            .await,
        0
    );
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 1);
}
