use std::net::SocketAddr;

use anyhow::{Context, Result, bail};
use kramuri::config::Config;
use tracing_subscriber::{EnvFilter, Layer};

const HELP: &str = "\
Kramuri – self-hosted manager for maker files

Usage: kramuri [options]
       kramuri backup <target.db> [options]

Options:
  --port <port>        Port of the web UI (default 8080; if it is busy the next free
                       port is used unless the port was set explicitly)
  --bind <addr:port>   Address and port, e.g. 0.0.0.0:8080 for access from the network
  --data-dir <path>    Data directory (database, previews, uploads, themes)
  --preview-dir <path> Preview cache in another place, e.g. on a NAS
  --upload-dir <path>  Uploads in another place, e.g. on a NAS
  --config <file>      Configuration file (TOML)
  --no-browser         Do not open the browser after start
  -V, --version        Show the version
  -h, --help           Show this help

All settings can also be given as environment variables (KRAMURI_PORT, KRAMURI_BIND,
KRAMURI_DATA_DIR, …) or in kramuri.toml in the data directory or next to the program.";

/// Command line options, translated into the environment overrides the config uses.
fn parse_options(args: &[String]) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .with_context(|| format!("{name} needs a value (see --help)"))
        };
        match a.as_str() {
            "--port" => out.push(("KRAMURI_PORT".into(), value("--port")?)),
            "--bind" => out.push(("KRAMURI_BIND".into(), value("--bind")?)),
            "--data-dir" => out.push(("KRAMURI_DATA_DIR".into(), value("--data-dir")?)),
            "--preview-dir" => out.push(("KRAMURI_PREVIEW_DIR".into(), value("--preview-dir")?)),
            "--upload-dir" => out.push(("KRAMURI_UPLOAD_DIR".into(), value("--upload-dir")?)),
            "--config" => out.push(("KRAMURI_CONFIG".into(), value("--config")?)),
            "--no-browser" => out.push(("KRAMURI_OPEN_BROWSER".into(), "false".into())),
            other => bail!("unknown option {other:?} (see --help)"),
        }
    }
    Ok(out)
}

fn load_config(cli: Vec<(String, String)>) -> Result<Config> {
    let mut env: Vec<(String, String)> = std::env::vars().collect();
    // Command line wins over the environment.
    env.retain(|(k, _)| !cli.iter().any(|(c, _)| c == k));
    env.extend(cli);
    Config::load_from(&env)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        // Handler child process (see preview::job): no runtime, no config, just the job.
        Some(kramuri::preview::job::CHILD_ARG) => {
            std::process::exit(kramuri::preview::job::child_main(&args[2..]));
        }
        Some("backup") => {
            let Some(target) = args.get(2) else {
                eprintln!("usage: kramuri backup <target.db> [--data-dir <path>]");
                std::process::exit(2);
            };
            let cfg = load_config(parse_options(&args[3..])?)?;
            return tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(backup(cfg, target));
        }
        Some("--version" | "-V") => {
            println!(
                "kramuri {} ({})",
                kramuri::state::VERSION,
                kramuri::state::GIT_COMMIT
            );
            return Ok(());
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            return Ok(());
        }
        _ => {}
    }
    let cfg = match parse_options(&args[1..]).and_then(load_config) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e:#}");
            pause_on_windows();
            std::process::exit(2);
        }
    };
    let result = tokio::runtime::Builder::new_multi_thread()
        // Few worker threads: the reference hardware is a Raspberry Pi 4.
        .worker_threads(2)
        .enable_all()
        .build()?
        .block_on(serve(cfg));
    if let Err(e) = &result {
        eprintln!("error: {e:#}");
        pause_on_windows();
    }
    result
}

/// A double-clicked program's console closes immediately; keep errors readable.
fn pause_on_windows() {
    if cfg!(windows) {
        eprintln!("\nPress Enter to close.");
        let _ = std::io::stdin().read_line(&mut String::new());
    }
}

/// Binds the configured address. A busy default port falls back to the next free ones.
async fn listen(cfg: &Config) -> Result<tokio::net::TcpListener> {
    let addr: SocketAddr = tokio::net::lookup_host(&cfg.bind)
        .await
        .with_context(|| format!("invalid address {:?}", cfg.bind))?
        .next()
        .with_context(|| format!("invalid address {:?}", cfg.bind))?;
    let tries = if cfg.bind_explicit { 1 } else { 20 };
    for i in 0..tries {
        let candidate = SocketAddr::new(addr.ip(), addr.port().saturating_add(i));
        match tokio::net::TcpListener::bind(candidate).await {
            Ok(l) => return Ok(l),
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && i + 1 < tries => {
                tracing::warn!(
                    "port {} is in use, trying {}",
                    candidate.port(),
                    candidate.port() + 1
                );
            }
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                bail!(
                    "port {} is already in use by another program. Start with another port, e.g. `kramuri --port {}`",
                    candidate.port(),
                    candidate.port() + 10
                );
            }
            Err(e) => return Err(e).with_context(|| format!("cannot listen on {candidate}")),
        }
    }
    unreachable!()
}

fn open_browser(url: &str) {
    #[cfg(windows)]
    let result = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(e) = result {
        tracing::warn!("could not open the browser: {e}");
    }
}

/// Console plus daily log files in `<data>/logs` (14 days). The returned guard flushes
/// the file writer on exit.
fn init_logging(cfg: &Config) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    let filter =
        || EnvFilter::try_from_env("KRAMURI_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    let console = tracing_subscriber::fmt::layer().with_filter(filter());
    let file = std::fs::create_dir_all(cfg.log_dir())
        .map_err(anyhow::Error::from)
        .and_then(|_| {
            tracing_appender::rolling::Builder::new()
                .rotation(tracing_appender::rolling::Rotation::DAILY)
                .filename_prefix("kramuri")
                .filename_suffix("log")
                .max_log_files(14)
                .build(cfg.log_dir())
                .map_err(anyhow::Error::from)
        });
    match file {
        Ok(appender) => {
            let (writer, guard) = tracing_appender::non_blocking(appender);
            let file_layer = tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(writer)
                .with_filter(filter());
            tracing_subscriber::registry()
                .with(console)
                .with(file_layer)
                .init();
            Some(guard)
        }
        Err(e) => {
            tracing_subscriber::registry().with(console).init();
            tracing::warn!("no log file in {}: {e:#}", cfg.log_dir().display());
            None
        }
    }
}

/// Panics (also in background tasks, which would otherwise only print to the console)
/// go to the log with location and backtrace.
fn log_panics() {
    std::panic::set_hook(Box::new(|info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        let thread = std::thread::current();
        tracing::error!(
            "panic in thread {}: {info}\n{backtrace}",
            thread.name().unwrap_or("?")
        );
    }));
}

/// Windows console "QuickEdit": a click into the window starts a selection that blocks
/// all console output, and with it the server as soon as it logs. Turned off.
#[cfg(windows)]
fn disable_quick_edit() {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(n: u32) -> *mut c_void;
        fn GetConsoleMode(h: *mut c_void, mode: *mut u32) -> i32;
        fn SetConsoleMode(h: *mut c_void, mode: u32) -> i32;
    }
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const ENABLE_QUICK_EDIT_MODE: u32 = 0x0040;
    const ENABLE_EXTENDED_FLAGS: u32 = 0x0080;
    // SAFETY: plain Win32 calls on the process's own console input handle.
    unsafe {
        let h = GetStdHandle(STD_INPUT_HANDLE);
        let mut mode = 0u32;
        if !h.is_null() && GetConsoleMode(h, &mut mode) != 0 {
            SetConsoleMode(h, (mode & !ENABLE_QUICK_EDIT_MODE) | ENABLE_EXTENDED_FLAGS);
        }
    }
}

#[cfg(not(windows))]
fn disable_quick_edit() {}

async fn serve(cfg: Config) -> Result<()> {
    let _log_guard = init_logging(&cfg);
    log_panics();
    disable_quick_edit();

    let open = cfg.open_browser;
    let listener = listen(&cfg).await?;
    let local = listener.local_addr()?;
    let state = kramuri::init(cfg).await?;
    kramuri::indexer::spawn(state.clone());
    tokio::spawn(kramuri::backup::scheduler(state.clone()));
    tokio::spawn(kramuri::update::scheduler(state.clone()));
    let app = kramuri::api::router(state.clone());

    let host = if local.ip().is_unspecified() || local.ip().is_loopback() {
        "localhost".to_string()
    } else {
        local.ip().to_string()
    };
    let url = format!("http://{host}:{}", local.port());
    tracing::info!(
        "kramuri {} ({}) listening on {local}",
        kramuri::state::VERSION,
        kramuri::state::GIT_COMMIT
    );
    println!("\n  Kramuri läuft auf {url}  (Beenden: Strg+C)\n");
    if open {
        open_browser(&url);
    }
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal(state.clone()))
    .await?;
    if let Some(exe) = state.update.restart_exe() {
        restart(&exe)?;
    }
    Ok(())
}

/// Starts the updated program with the same options once the old one has released the
/// port. It gets a console of its own; this one closes when the old program exits.
fn restart(exe: &std::path::Path) -> Result<()> {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(std::env::args().skip(1)).arg("--no-browser");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        cmd.creation_flags(CREATE_NEW_CONSOLE);
    }
    cmd.spawn()
        .with_context(|| format!("starting the updated program {}", exe.display()))?;
    tracing::info!("started the updated program");
    Ok(())
}

/// Consistent online backup of the database (safe while the server runs).
async fn backup(cfg: Config, target: &str) -> Result<()> {
    anyhow::ensure!(
        !std::path::Path::new(target).exists(),
        "{target} already exists"
    );
    let db = kramuri::db::open(&cfg.db_path()).await?;
    sqlx::query("VACUUM INTO ?")
        .bind(target)
        .execute(&db)
        .await?;
    println!("database backed up to {target}");
    Ok(())
}

async fn shutdown_signal(state: kramuri::state::AppState) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = term => {},
        _ = state.update.shutdown.notified() => {},
    }
    tracing::info!("shutting down");
}
