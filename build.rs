use std::process::Command;

fn main() {
    // rust-embed needs the folder to exist at compile time, even before the frontend is built.
    std::fs::create_dir_all("web/dist").expect("create web/dist");

    let commit = std::env::var("KRAMURI_GIT_COMMIT")
        .ok()
        .filter(|c| !c.is_empty())
        .or_else(|| {
            Command::new("git")
                .args(["rev-parse", "--short=10", "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        })
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=KRAMURI_GIT_COMMIT={commit}");
    println!("cargo:rerun-if-env-changed=KRAMURI_GIT_COMMIT");
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/refs/heads");

    // Program icon of kramuri.exe. Checked via the target (not `cfg(windows)`, which is the
    // build host): the Windows package is cross-built from Linux with mingw's windres.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=packaging/icons/kramuri.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("packaging/icons/kramuri.ico");
        res.compile().expect("embedding the Windows icon");
    }
}
