//! Creates the migration test database for the current release:
//! `cargo run --example gen_migration_db -- tests/migrations/v0.1.0`
//! writes `<prefix>.db` (filled with representative user data) and `<prefix>.json` (the
//! expected snapshot). Commit both; they must never change afterwards.

use std::path::PathBuf;

use kramuri::config::Config;
use kramuri::indexer::scan::{ScanOptions, scan_library};
use kramuri::library::{self, grouping::Strategy};

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let prefix = std::env::args()
        .nth(1)
        .expect("usage: gen_migration_db <prefix>");
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/synthetic");
    let work = tempfile::tempdir()?;
    let lib_dir = work.path().join("werkstatt");
    let copy = |from: &str, to: &str| {
        let t = lib_dir.join(to);
        std::fs::create_dir_all(t.parent().unwrap()).unwrap();
        std::fs::copy(fixtures.join(from), t).unwrap();
    };
    copy("svg/fuchs.svg", "laser/fuchs.svg");
    copy("lightburn/no-thumbnail.lbrn2", "laser/fuchs.lbrn2");
    copy("raster/photo.jpg", "laser/fuchs.jpg");
    copy("svg/external-refs.svg", "laser/stern.svg");
    copy("freecad/with-thumbnail.FCStd", "cad/box.FCStd");
    copy("stl/cube-binary.stl", "cad/box.stl");
    copy("gcode/prusaslicer.gcode", "druck/box.gcode");
    copy("3mf/with-thumbnail.3mf", "druck/anhaenger.3mf");
    copy("step/bracket.step", "projekt/halter.step");
    copy("stl/cube-ascii.stl", "projekt/halter.stl");

    let cfg = Config {
        data_dir: work.path().join("data"),
        job_subprocess: false,
        ..Config::default()
    };
    let app = kramuri::init(cfg).await?;
    let lib = library::create(
        &app.db,
        library::NewLibrary {
            name: "Werkstatt".into(),
            root_path: lib_dir.display().to_string(),
            grouping: Strategy::Stem,
            ignore_patterns: vec![".*".into(), "*.bak".into()],
        },
    )
    .await?;
    sqlx::query("INSERT INTO library_folder_grouping (library_id, folder, grouping) VALUES (?, 'projekt', 'folder')")
        .bind(lib.id)
        .execute(&app.db)
        .await?;
    scan_library(&app, lib.id, &ScanOptions::default()).await?;
    while kramuri::indexer::hash::hash_batch(&app, 100).await? > 0 {}
    while kramuri::preview::queue::process_next(&app, false).await? {}

    let id = |rel: &'static str| {
        let db = app.db.clone();
        async move {
            sqlx::query_scalar::<_, i64>("SELECT design_id FROM file WHERE rel_path = ?")
                .bind(rel)
                .fetch_one(&db)
                .await
                .unwrap()
        }
    };
    let fuchs = id("laser/fuchs.svg").await;
    let stern = id("laser/stern.svg").await;
    let box_cad = id("cad/box.FCStd").await;
    let box_gcode = id("druck/box.gcode").await;
    let anh = id("druck/anhaenger.3mf").await;

    // Manual assignment across folders + metadata.
    kramuri::design::merge(&app, &[box_cad, box_gcode], box_cad).await?;
    sqlx::query("UPDATE design SET name = 'Werkzeugbox', name_manual = 1, description = 'Box mit Deckel', source = 'https://example.org/box', license = 'CC-BY-4.0' WHERE id = ?")
        .bind(box_cad)
        .execute(&app.db)
        .await?;
    let cover: i64 = sqlx::query_scalar("SELECT id FROM file WHERE rel_path = 'druck/box.gcode'")
        .fetch_one(&app.db)
        .await?;
    sqlx::query("UPDATE design SET cover_file_id = ? WHERE id = ?")
        .bind(cover)
        .bind(box_cad)
        .execute(&app.db)
        .await?;
    kramuri::tags::apply(
        &app,
        &[fuchs, stern],
        &["holz".into(), "weihnachten".into()],
        &[],
    )
    .await?;
    kramuri::tags::apply(
        &app,
        &[box_cad],
        &["werkstatt".into(), "material:sperrholz".into()],
        &[],
    )
    .await?;
    for d in [fuchs, box_cad] {
        sqlx::query("INSERT INTO favorite (user_id, design_id, created_at) VALUES (1, ?, 0)")
            .bind(d)
            .execute(&app.db)
            .await?;
    }
    sqlx::query("INSERT INTO collection (id, user_id, name, description, cover_design_id, created_at, updated_at) VALUES (1, 1, 'Weihnachtsmarkt', 'Stand 2026', ?, 0, 0)")
        .bind(stern)
        .execute(&app.db)
        .await?;
    for (pos, d) in [stern, fuchs, anh].iter().enumerate() {
        sqlx::query("INSERT INTO collection_item (collection_id, design_id, position, added_at) VALUES (1, ?, ?, 0)")
            .bind(d)
            .bind(pos as i64)
            .execute(&app.db)
            .await?;
    }
    for (k, v) in [
        ("theme", "\"dark\""),
        ("lang", "\"de\""),
        ("custom_css", "\"body { }\""),
    ] {
        sqlx::query("INSERT INTO user_setting (user_id, key, value) VALUES (1, ?, ?)")
            .bind(k)
            .bind(v)
            .execute(&app.db)
            .await?;
    }

    let snapshot = kramuri::snapshot::take(&app.db).await?;
    let db_path = format!("{prefix}.db");
    let _ = std::fs::remove_file(&db_path);
    sqlx::query("VACUUM INTO ?")
        .bind(&db_path)
        .execute(&app.db)
        .await?;
    std::fs::write(
        format!("{prefix}.json"),
        serde_json::to_string_pretty(&snapshot)?,
    )?;
    println!("wrote {db_path} ({} designs)", snapshot.designs.len());
    Ok(())
}
