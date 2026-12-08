//! Every database under tests/migrations/ (one per release, with its expected snapshot)
//! is migrated with the current version; all user data must survive. Skipped while the
//! directory contains no databases.

use std::path::PathBuf;

use kramuri::snapshot::{self, Snapshot};

#[tokio::test]
async fn old_databases_migrate_without_data_loss() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/migrations");
    let mut dbs: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "db"))
        .collect();
    dbs.sort();
    if dbs.is_empty() {
        eprintln!("no migration databases, skipping");
        return;
    }
    for db_file in dbs {
        let expected: Snapshot =
            serde_json::from_str(&std::fs::read_to_string(db_file.with_extension("json")).unwrap())
                .unwrap();
        // Work on a copy: the committed file must stay untouched.
        let tmp = tempfile::tempdir().unwrap();
        let copy = tmp.path().join("kramuri.db");
        std::fs::copy(&db_file, &copy).unwrap();
        let db = kramuri::db::open(&copy).await.unwrap();
        let actual = snapshot::take(&db).await.unwrap();
        assert_eq!(
            actual,
            expected,
            "user data changed when migrating {}",
            db_file.display()
        );
        // A full app start on the migrated database works as well.
        let cfg = kramuri::config::Config {
            data_dir: tmp.path().to_path_buf(),
            ..Default::default()
        };
        db.close().await;
        let app = kramuri::init(cfg).await.unwrap();
        // The search index was rebuilt by the migration (folder paths are searchable).
        let r = kramuri::search::engine::search(
            &app,
            kramuri::search::query::parse("druck"),
            0,
            50,
            kramuri::search::query::Lang::De,
        )
        .await
        .unwrap();
        assert!(r.total > 0, "folder search after migration");
        if db_file.file_name().is_some_and(|n| n == "v0.1.0.db") {
            // Later migrations: edited names are fixed, derived names follow renames; all
            // existing tag assignments are manual.
            let auto: Vec<(String, bool)> =
                sqlx::query_as("SELECT name, name_is_auto != 0 FROM design ORDER BY name")
                    .fetch_all(&app.db)
                    .await
                    .unwrap();
            assert!(
                auto.contains(&("Werkzeugbox".to_string(), false)),
                "{auto:?}"
            );
            assert!(auto.contains(&("fuchs".to_string(), true)), "{auto:?}");
            assert!(auto.contains(&("projekt".to_string(), true)), "{auto:?}");
            // Custom titles: every design with files knows its default name.
            let unknown: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM design d WHERE default_name IS NULL
                 AND EXISTS (SELECT 1 FROM file f WHERE f.design_id = d.id)",
            )
            .fetch_one(&app.db)
            .await
            .unwrap();
            assert_eq!(unknown, 0);
            let non_manual: i64 =
                sqlx::query_scalar("SELECT COUNT(*) FROM design_tag WHERE source != 'manual'")
                    .fetch_one(&app.db)
                    .await
                    .unwrap();
            assert_eq!(non_manual, 0);
        }
    }
}
