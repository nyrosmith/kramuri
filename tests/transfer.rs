mod common;

use std::io::Write;

use axum::body::Body;
use axum::http::{Request, header};
use common::{TestApp, body_bytes, body_json, write};
use kramuri::library::grouping::Strategy;
use zip::write::SimpleFileOptions;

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

async fn upload(app: &TestApp, fields: &[(&str, Option<&str>, &[u8])]) -> (u16, serde_json::Value) {
    let resp = app
        .request(
            Request::post("/api/upload")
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

fn zip_bytes(entries: &[(&str, &[u8])], options: SimpleFileOptions) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in entries {
        w.start_file(*name, options).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn managed(app: &TestApp) -> std::path::PathBuf {
    app.cfg.managed_dir()
}

#[tokio::test]
async fn upload_single_and_multiple_files() {
    let app = TestApp::new().await;
    let (st, r) = upload(&app, &[("files", Some("fuchs.svg"), b"<svg/>")]).await;
    assert_eq!(st, 200, "{r}");
    let d = r["design_ids"][0].as_i64().unwrap();
    let p = managed(&app).join(format!("{d}/fuchs.svg"));
    assert_eq!(std::fs::read(&p).unwrap(), b"<svg/>");
    let detail = app.get_json(&format!("/api/designs/{d}")).await;
    assert_eq!(detail["name"], "fuchs");
    assert_eq!(
        detail["files"][0]["hash"],
        blake3::hash(b"<svg/>").to_hex().to_string()
    );
    assert_eq!(detail["files"][0]["preview_status"], "pending");

    // Several files → one design, custom name; collisions get a suffix.
    let (st, r) = upload(
        &app,
        &[
            ("name", None, b"Schachtel"),
            ("files", Some("teil.svg"), b"<svg>1</svg>"),
            ("files", Some("teil.svg"), b"<svg>2</svg>"),
        ],
    )
    .await;
    assert_eq!(st, 200);
    let d2 = r["design_ids"][0].as_i64().unwrap();
    let detail = app.get_json(&format!("/api/designs/{d2}")).await;
    assert_eq!(detail["name"], "Schachtel");
    let names: Vec<&str> = detail["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["teil (2).svg", "teil.svg"]);
}

#[tokio::test]
async fn upload_to_existing_design_across_libraries() {
    let app = TestApp::new().await;
    let root = app.lib_dir("nas");
    write(&root.join("fuchs.svg"), b"<svg/>");
    let lib = app.add_library("nas", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let d = app.design_of("fuchs.svg").await;
    let (st, _) = upload(
        &app,
        &[
            ("design_id", None, d.to_string().as_bytes()),
            ("files", Some("foto.jpg"), b"jpg"),
        ],
    )
    .await;
    assert_eq!(st, 200);
    let detail = app.get_json(&format!("/api/designs/{d}")).await;
    let kinds: Vec<&str> = detail["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["library_kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds.len(), 2);
    assert!(kinds.contains(&"managed") && kinds.contains(&"external"));
    // Survives a rescan of both libraries.
    app.scan(lib).await;
    let managed_lib: i64 = sqlx::query_scalar("SELECT id FROM library WHERE kind = 'managed'")
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    app.scan(managed_lib).await;
    assert_eq!(
        app.get_json(&format!("/api/designs/{d}")).await["files"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 1);
}

#[tokio::test]
async fn upload_file_names_cannot_escape() {
    let app = TestApp::new().await;
    let (st, r) = upload(&app, &[("files", Some("../../../evil.svg"), b"<svg/>")]).await;
    assert_eq!(st, 200);
    let d = r["design_ids"][0].as_i64().unwrap();
    assert!(managed(&app).join(format!("{d}/evil.svg")).exists());
    assert!(!app.dir.path().join("evil.svg").exists());
    assert_eq!(upload(&app, &[("files", Some(".."), b"x")]).await.0, 400);
}

#[tokio::test]
async fn upload_size_is_limited() {
    let app = TestApp::with_config(|c| c.upload_max_size = 1000).await;
    let big = vec![b'x'; 5000];
    let (st, _) = upload(&app, &[("files", Some("big.stl"), &big)]).await;
    assert_eq!(st, 413);
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 0);
    let tmp: Vec<_> = std::fs::read_dir(app.cfg.tmp_dir()).unwrap().collect();
    assert!(tmp.is_empty(), "temp files left behind");
}

#[tokio::test]
async fn zip_import_keeps_structure() {
    let app = TestApp::new().await;
    let z = zip_bytes(
        &[
            ("box/deckel.svg", b"<svg/>"),
            ("box/boden.svg", b"<svg>b</svg>"),
            ("anleitung.txt", b"text"),
            ("__MACOSX/._deckel.svg", b"junk"),
            (".DS_Store", b"junk"),
        ],
        SimpleFileOptions::default(),
    );
    let (st, r) = upload(&app, &[("files", Some("Schachtel.zip"), &z)]).await;
    assert_eq!(st, 200, "{r}");
    let d = r["design_ids"][0].as_i64().unwrap();
    let detail = app.get_json(&format!("/api/designs/{d}")).await;
    assert_eq!(detail["name"], "Schachtel");
    let mut paths: Vec<&str> = detail["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["rel_path"].as_str().unwrap())
        .collect();
    paths.sort();
    let expected: Vec<String> = ["anleitung.txt", "box/boden.svg", "box/deckel.svg"]
        .iter()
        .map(|p| format!("{d}/{p}"))
        .collect();
    assert_eq!(paths, expected);
}

#[tokio::test]
async fn zip_slip_is_rejected() {
    let app = TestApp::new().await;
    for bad in [
        "../evil.svg",
        "a/../../evil.svg",
        "/abs/evil.svg",
        "..\\..\\evil.svg",
    ] {
        let z = zip_bytes(
            &[("ok.svg", b"<svg/>"), (bad, b"<svg/>")],
            SimpleFileOptions::default(),
        );
        let (st, r) = upload(&app, &[("files", Some("slip.zip"), &z)]).await;
        assert_eq!(st, 400, "{bad}: {r}");
    }
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 0);
    assert!(!app.dir.path().join("evil.svg").exists());
    assert!(!app.cfg.data_dir.join("evil.svg").exists());
    // Staging folders are cleaned up.
    assert_eq!(std::fs::read_dir(app.cfg.tmp_dir()).unwrap().count(), 0);
}

#[tokio::test]
async fn zip_bombs_are_rejected() {
    // High compression ratio.
    let app = TestApp::new().await;
    let zeros = vec![0u8; 20 * 1024 * 1024];
    let z = zip_bytes(&[("bomb.stl", &zeros)], SimpleFileOptions::default());
    assert!(z.len() < 200_000);
    let (st, r) = upload(&app, &[("files", Some("bomb.zip"), &z)]).await;
    assert_eq!(st, 400, "{r}");
    assert!(r["message"].as_str().unwrap().contains("ratio"));

    // Total size limit.
    let app = TestApp::with_config(|c| c.zip_max_total_size = 1000).await;
    let data: Vec<u8> = (0..4000u32).map(|i| (i * 7919 % 251) as u8).collect();
    let z = zip_bytes(
        &[("a.bin", &data)],
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    );
    let (st, r) = upload(&app, &[("files", Some("big.zip"), &z)]).await;
    assert_eq!(st, 400, "{r}");

    // Entry count limit.
    let app = TestApp::with_config(|c| c.zip_max_entries = 3).await;
    let entries: Vec<(String, Vec<u8>)> =
        (0..5).map(|i| (format!("f{i}.txt"), vec![b'a'])).collect();
    let refs: Vec<(&str, &[u8])> = entries
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    let z = zip_bytes(&refs, SimpleFileOptions::default());
    assert_eq!(
        upload(&app, &[("files", Some("many.zip"), &z)]).await.0,
        400
    );
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 0);
}

#[tokio::test]
async fn zip_symlinks_are_rejected() {
    let app = TestApp::new().await;
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    w.start_file("ok.svg", SimpleFileOptions::default())
        .unwrap();
    w.write_all(b"<svg/>").unwrap();
    w.add_symlink("link", "/etc/passwd", SimpleFileOptions::default())
        .unwrap();
    let z = w.finish().unwrap().into_inner();
    let (st, r) = upload(&app, &[("files", Some("link.zip"), &z)]).await;
    assert_eq!(st, 400, "{r}");
    assert!(r["message"].as_str().unwrap().contains("symbolic"));
}

#[tokio::test]
async fn downloads_are_attachments_and_svg_is_never_inline() {
    let app = TestApp::new().await;
    let (_, r) = upload(
        &app,
        &[(
            "files",
            Some("Schlüssel <x>.svg"),
            b"<svg onload=\"alert(1)\"/>",
        )],
    )
    .await;
    let d = r["design_ids"][0].as_i64().unwrap();
    let fid: i64 = sqlx::query_scalar("SELECT id FROM file WHERE design_id = ?")
        .bind(d)
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    let resp = app.get(&format!("/api/files/{fid}/download")).await;
    assert_eq!(resp.status(), 200);
    let h = resp.headers();
    assert_eq!(h[header::CONTENT_TYPE], "image/svg+xml");
    let cd = h[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(cd.starts_with("attachment;"), "{cd}");
    assert!(
        cd.contains("filename*=UTF-8''Schl%C3%BCssel%20x.svg"),
        "{cd}"
    );
    assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert!(
        h[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("sandbox")
    );
    // Inline viewing is refused for SVG.
    let resp = app.get(&format!("/api/files/{fid}/view")).await;
    assert_eq!(resp.status(), 400);

    // Design ZIP with manifest.
    let resp = app.get(&format!("/api/designs/{d}/download")).await;
    assert_eq!(resp.status(), 200);
    assert!(
        resp.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment;")
    );
    let bytes = body_bytes(resp).await;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let names: Vec<String> = z.file_names().map(str::to_string).collect();
    assert!(names.contains(&"Schlüssel x.svg".to_string()), "{names:?}");
    let m: serde_json::Value =
        serde_json::from_reader(z.by_name("kramuri-manifest.json").unwrap()).unwrap();
    assert_eq!(m["version"], 1);

    // Manifest export.
    let resp = app.get(&format!("/api/designs/{d}/manifest")).await;
    assert!(
        resp.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains(".kramuri.json")
    );
    let m = body_json(resp).await;
    assert_eq!(m["files"][0]["path"], "Schlüssel x.svg");
    assert!(
        m["files"][0]["hash"]
            .as_str()
            .unwrap()
            .starts_with("blake3:")
    );
}

#[tokio::test]
async fn api_paths_cannot_traverse() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("a.svg"), b"<svg/>");
    write(&app.dir.path().join("secret.txt"), b"secret");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;

    for uri in [
        "/api/files/..%2F..%2Fsecret.txt/download",
        "/api/files/../../secret.txt/download",
        "/api/files/1%20OR%201=1/download",
    ] {
        let st = app.get(uri).await.status().as_u16();
        assert!(st == 400 || st == 404, "{uri}: {st}");
    }
    // A manipulated database path is still checked against the library root.
    let fid = app.file_id("a.svg").await;
    sqlx::query("UPDATE file SET rel_path = '../secret.txt' WHERE id = ?")
        .bind(fid)
        .execute(&app.state.db)
        .await
        .unwrap();
    assert_eq!(
        app.get(&format!("/api/files/{fid}/download"))
            .await
            .status(),
        404
    );
    // Symlinks pointing outside the library are refused as well.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(app.dir.path().join("secret.txt"), root.join("link.svg"))
            .unwrap();
        sqlx::query("UPDATE file SET rel_path = 'link.svg' WHERE id = ?")
            .bind(fid)
            .execute(&app.state.db)
            .await
            .unwrap();
        assert_eq!(
            app.get(&format!("/api/files/{fid}/download"))
                .await
                .status(),
            404
        );
    }
}

#[tokio::test]
async fn deleting_files_and_designs() {
    let app = TestApp::new().await;
    let (_, r) = upload(
        &app,
        &[
            ("files", Some("a.svg"), b"<svg/>"),
            ("files", Some("b.svg"), b"<svg>b</svg>"),
        ],
    )
    .await;
    let d = r["design_ids"][0].as_i64().unwrap();
    let files: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM file WHERE design_id = ? ORDER BY rel_path")
            .bind(d)
            .fetch_all(&app.state.db)
            .await
            .unwrap();
    let del = |uri: String| Request::delete(uri).body(Body::empty()).unwrap();
    assert_eq!(
        app.request(del(format!("/api/files/{}", files[0])))
            .await
            .status(),
        200
    );
    assert!(!managed(&app).join(format!("{d}/a.svg")).exists());
    assert_eq!(
        app.request(del(format!("/api/designs/{d}"))).await.status(),
        204
    );
    assert!(!managed(&app).join(d.to_string()).exists());
    assert_eq!(app.count("SELECT COUNT(*) FROM design").await, 0);

    // Files in external libraries are never deleted.
    let root = app.lib_dir("lib");
    write(&root.join("x.svg"), b"<svg/>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let x = app.design_of("x.svg").await;
    let fx = app.file_id("x.svg").await;
    assert_eq!(
        app.request(del(format!("/api/files/{fx}"))).await.status(),
        403
    );
    assert_eq!(
        app.request(del(format!("/api/designs/{x}"))).await.status(),
        409
    );
    assert!(root.join("x.svg").exists());
}

#[tokio::test]
async fn photo_upload_becomes_cover() {
    let app = TestApp::new().await;
    let root = app.lib_dir("lib");
    write(&root.join("box.FCStd"), b"PK");
    write(&root.join("box.svg"), b"<svg/>");
    let lib = app.add_library("lib", &root, Strategy::Stem).await;
    app.scan(lib).await;
    let d = app.design_of("box.svg").await;
    // A manual cover exists already; the photo replaces it.
    let svg = app.file_id("box.svg").await;
    sqlx::query("UPDATE design SET cover_file_id = ? WHERE id = ?")
        .bind(svg)
        .bind(d)
        .execute(&app.state.db)
        .await
        .unwrap();
    let jpg = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/synthetic/raster/photo.jpg"),
    )
    .unwrap();
    let (st, r) = upload(
        &app,
        &[
            ("design_id", None, d.to_string().as_bytes()),
            ("as_cover", None, b"true"),
            ("files", Some("fertig.jpg"), &jpg),
        ],
    )
    .await;
    assert_eq!(st, 200, "{r}");
    while kramuri::preview::queue::process_next(&app.state, false)
        .await
        .unwrap()
    {}
    let detail = app.get_json(&format!("/api/designs/{d}")).await;
    let photo = detail["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "fertig.jpg")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    assert_eq!(detail["manual_cover_file_id"].as_i64(), Some(photo));
    assert_eq!(detail["cover_file_id"].as_i64(), Some(photo));
    let grid = app.get_json("/api/designs").await;
    assert_eq!(grid["items"][0]["cover_file_id"].as_i64(), Some(photo));
}

#[tokio::test]
async fn pdf_can_be_viewed_inline() {
    let app = TestApp::new().await;
    let (_, r) = upload(
        &app,
        &[("files", Some("Anleitung.pdf"), b"%PDF-1.4\n%%EOF")],
    )
    .await;
    let d = r["design_ids"][0].as_i64().unwrap();
    let fid: i64 = sqlx::query_scalar("SELECT id FROM file WHERE design_id = ?")
        .bind(d)
        .fetch_one(&app.state.db)
        .await
        .unwrap();
    let resp = app.get(&format!("/api/files/{fid}/view")).await;
    assert_eq!(resp.status(), 200);
    let h = resp.headers();
    assert_eq!(h[header::CONTENT_TYPE], "application/pdf");
    let cd = h[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(cd.starts_with("inline;"), "{cd}");
    assert_eq!(h[header::CONTENT_SECURITY_POLICY], "default-src 'none'");
    assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
}
