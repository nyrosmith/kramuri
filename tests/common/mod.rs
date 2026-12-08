#![allow(dead_code)]

use std::path::{Path, PathBuf};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response};
use http_body_util::BodyExt;
use kramuri::config::Config;
use kramuri::indexer::scan::{self, ScanOptions, ScanReport};
use kramuri::library::{self, grouping::Strategy};
use kramuri::state::AppState;
use tower::ServiceExt;

pub struct TestApp {
    pub state: AppState,
    pub router: Router,
    pub dir: tempfile::TempDir,
    pub cfg: Config,
}

impl TestApp {
    pub async fn new() -> Self {
        Self::with_config(|_| {}).await
    }

    pub async fn with_config(f: impl FnOnce(&mut Config)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = Config {
            data_dir: dir.path().join("data"),
            job_subprocess: false,
            ..Config::default()
        };
        f(&mut cfg);
        let state = kramuri::init(cfg.clone()).await.unwrap();
        let router = kramuri::api::router(state.clone());
        Self {
            state,
            router,
            dir,
            cfg,
        }
    }

    /// Simulates a process restart on the same data directory.
    pub async fn restart(&mut self) {
        self.state.db.close().await;
        self.state = kramuri::init(self.cfg.clone()).await.unwrap();
        self.router = kramuri::api::router(self.state.clone());
    }

    pub async fn add_library(&self, name: &str, root: &Path, grouping: Strategy) -> i64 {
        library::create(
            &self.state.db,
            library::NewLibrary {
                name: name.into(),
                root_path: root.display().to_string(),
                grouping,
                ignore_patterns: library::DEFAULT_IGNORES
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
            },
        )
        .await
        .unwrap()
        .id
    }

    pub async fn scan(&self, lib: i64) -> ScanReport {
        scan::scan_library(&self.state, lib, &ScanOptions::default())
            .await
            .unwrap()
    }

    pub async fn hash_all(&self) {
        while kramuri::indexer::hash::hash_batch(&self.state, 100)
            .await
            .unwrap()
            > 0
        {}
    }

    /// All designs as (name, sorted "lib:rel_path" list), sorted by name.
    pub async fn designs(&self) -> Vec<(String, Vec<String>)> {
        let rows: Vec<(i64, String)> =
            sqlx::query_as("SELECT id, name FROM design ORDER BY name, id")
                .fetch_all(&self.state.db)
                .await
                .unwrap();
        let mut out = Vec::new();
        for (id, name) in rows {
            let files: Vec<String> = sqlx::query_scalar(
                "SELECT l.name || ':' || f.rel_path FROM file f JOIN library l ON l.id = f.library_id
                 WHERE f.design_id = ? ORDER BY 1",
            )
            .bind(id)
            .fetch_all(&self.state.db)
            .await
            .unwrap();
            out.push((name, files));
        }
        out
    }

    pub async fn design_of(&self, rel_path: &str) -> i64 {
        sqlx::query_scalar("SELECT design_id FROM file WHERE rel_path = ?")
            .bind(rel_path)
            .fetch_one(&self.state.db)
            .await
            .unwrap()
    }

    pub async fn design_of_in(&self, library: i64, rel_path: &str) -> i64 {
        sqlx::query_scalar("SELECT design_id FROM file WHERE library_id = ? AND rel_path = ?")
            .bind(library)
            .bind(rel_path)
            .fetch_one(&self.state.db)
            .await
            .unwrap()
    }

    pub async fn file_id(&self, rel_path: &str) -> i64 {
        sqlx::query_scalar("SELECT id FROM file WHERE rel_path = ?")
            .bind(rel_path)
            .fetch_one(&self.state.db)
            .await
            .unwrap()
    }

    pub async fn file_status(&self, rel_path: &str) -> String {
        sqlx::query_scalar("SELECT status FROM file WHERE rel_path = ?")
            .bind(rel_path)
            .fetch_one(&self.state.db)
            .await
            .unwrap()
    }

    pub async fn add_tag(&self, design: i64, tag: &str) {
        sqlx::query("INSERT OR IGNORE INTO tag (name) VALUES (?)")
            .bind(tag)
            .execute(&self.state.db)
            .await
            .unwrap();
        sqlx::query(
            "INSERT OR IGNORE INTO design_tag (design_id, tag_id) SELECT ?, id FROM tag WHERE name = ?",
        )
        .bind(design)
        .bind(tag)
        .execute(&self.state.db)
        .await
        .unwrap();
    }

    pub async fn tags(&self, design: i64) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT t.name FROM design_tag dt JOIN tag t ON t.id = dt.tag_id WHERE dt.design_id = ? ORDER BY 1",
        )
        .bind(design)
        .fetch_all(&self.state.db)
        .await
        .unwrap()
    }

    pub async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&self.state.db)
            .await
            .unwrap()
    }

    /// A fresh directory for an external library.
    pub fn lib_dir(&self, name: &str) -> PathBuf {
        let p = self.dir.path().join(name);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    /// Sends a request like the web UI does: with CSRF cookie and header (unless the test
    /// set its own cookie).
    pub async fn request(&self, mut req: Request<Body>) -> Response<Body> {
        if !req.headers().contains_key("cookie") {
            let h = req.headers_mut();
            h.insert("cookie", "kramuri_csrf=testtoken".parse().unwrap());
            h.insert("x-csrf-token", "testtoken".parse().unwrap());
        }
        self.raw_request(req).await
    }

    pub async fn raw_request(&self, req: Request<Body>) -> Response<Body> {
        self.router.clone().oneshot(req).await.unwrap()
    }

    pub async fn get(&self, uri: &str) -> Response<Body> {
        self.request(Request::get(uri).body(Body::empty()).unwrap())
            .await
    }

    pub async fn get_json(&self, uri: &str) -> serde_json::Value {
        let resp = self.get(uri).await;
        assert!(resp.status().is_success(), "GET {uri}: {}", resp.status());
        body_json(resp).await
    }
}

pub async fn body_bytes(resp: Response<Body>) -> Vec<u8> {
    resp.into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}

pub async fn body_json(resp: Response<Body>) -> serde_json::Value {
    serde_json::from_slice(&body_bytes(resp).await).unwrap()
}

pub fn write(path: &Path, content: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, content).unwrap();
}

/// Sets a file's mtime to a fixed value so that change detection is deterministic.
pub fn set_mtime(path: &Path, secs: i64) {
    let f = std::fs::File::options().write(true).open(path).unwrap();
    f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs as u64))
        .unwrap();
}
