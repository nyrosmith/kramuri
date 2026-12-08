//! One handler job: metadata, search text and preview of a single file. Jobs run in a
//! child process by default so that a timeout can actually stop them (a runaway SVG
//! render cannot be interrupted inside a thread) and so that decoding peaks do not stay
//! in the server's heap.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::handlers::{self, PreviewData};

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "reason", rename_all = "lowercase")]
pub enum JobPreview {
    /// WebP written (child: to the output file; in-process: carried in `JobResult::webp`).
    Ready,
    /// No preview, with a stable reason code (`client`, `no_preview`, `no_thumbnail`, `no_handler`).
    None(String),
    Failed(String),
}

#[derive(Debug, Serialize, Deserialize)]
pub struct JobResult {
    pub metadata: serde_json::Value,
    pub search_text: String,
    pub preview: JobPreview,
    #[serde(skip)]
    pub webp: Option<Vec<u8>>,
}

impl JobResult {
    pub fn failed(reason: String) -> Self {
        Self {
            metadata: serde_json::json!({}),
            search_text: String::new(),
            preview: JobPreview::Failed(reason),
            webp: None,
        }
    }
}

/// Runs the handler for a file (blocking).
pub fn run(file_type: &str, path: &Path, preview_size: u32, delay_ms: u64) -> JobResult {
    if delay_ms > 0 {
        std::thread::sleep(Duration::from_millis(delay_ms));
    }
    let Some(handler) = handlers::handler_for(file_type) else {
        return JobResult {
            metadata: serde_json::json!({}),
            search_text: String::new(),
            preview: JobPreview::None("no_handler".into()),
            webp: None,
        };
    };
    let out = handler.process(path);
    let (preview, webp) = match out.preview {
        // Images (photos) are shown as they are; every other thumbnail is cropped to its content.
        PreviewData::Image(bytes) => match super::to_webp(
            &bytes,
            preview_size,
            !matches!(file_type, "png" | "jpeg" | "webp"),
        ) {
            Ok(w) => (JobPreview::Ready, Some(w)),
            Err(e) => (JobPreview::Failed(format!("{e:#}")), None),
        },
        PreviewData::None(reason) => (JobPreview::None(reason), None),
        PreviewData::Error(e) => (JobPreview::Failed(e), None),
    };
    JobResult {
        metadata: out.metadata,
        search_text: out.search_text,
        preview,
        webp,
    }
}

pub const CHILD_ARG: &str = "__handle";

/// Entry point of the child process: `kramuri __handle <type> <input> <output.webp> <size>`.
/// Prints the result as JSON on stdout.
pub fn child_main(args: &[String]) -> i32 {
    let [file_type, input, output, size] = args else {
        eprintln!("usage: kramuri {CHILD_ARG} <type> <input> <output> <size>");
        return 2;
    };
    let size = size.parse().unwrap_or(512);
    let delay = std::env::var("KRAMURI_JOB_DELAY_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut result = run(file_type, Path::new(input), size, delay);
    if let Some(webp) = result.webp.take()
        && let Err(e) = std::fs::write(output, webp)
    {
        result.preview = JobPreview::Failed(format!("writing preview: {e}"));
    }
    match serde_json::to_string(&result) {
        Ok(json) => {
            println!("{json}");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Runs a job with the configured timeout, in a child process or in-process.
pub async fn run_with_timeout(cfg: &Config, file_type: &str, path: PathBuf) -> JobResult {
    let timeout = cfg.job_timeout();
    if cfg.job_subprocess {
        match run_child(cfg, file_type, &path, timeout).await {
            Ok(r) => r,
            Err(e) => JobResult::failed(format!("{e:#}")),
        }
    } else {
        let ft = file_type.to_string();
        let (size, delay) = (cfg.preview_size, cfg.job_test_delay_ms);
        let task = tokio::task::spawn_blocking(move || run(&ft, &path, size, delay));
        match tokio::time::timeout(timeout, task).await {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => JobResult::failed(format!("handler crashed: {e}")),
            // The thread keeps running in the background; only the subprocess mode can stop it.
            Err(_) => JobResult::failed(format!("timeout after {}s", timeout.as_secs())),
        }
    }
}

async fn run_child(
    cfg: &Config,
    file_type: &str,
    path: &Path,
    timeout: Duration,
) -> Result<JobResult> {
    let exe = match &cfg.job_worker_exe {
        Some(p) => p.clone(),
        None => std::env::current_exe().context("locating own executable")?,
    };
    let out = cfg
        .tmp_dir()
        .join(format!("job-{}.webp", rand::random::<u64>()));
    let mut cmd = tokio::process::Command::new(exe);
    cmd.arg(CHILD_ARG)
        .arg(file_type)
        .arg(path)
        .arg(&out)
        .arg(cfg.preview_size.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    // No console window flashing up for every job on Windows.
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    if cfg.job_test_delay_ms > 0 {
        cmd.env("KRAMURI_JOB_DELAY_MS", cfg.job_test_delay_ms.to_string());
    }
    let child = cmd.spawn().context("starting handler process")?;
    let output = match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(o) => o?,
        Err(_) => {
            // Dropping the future kills the child (kill_on_drop).
            let _ = std::fs::remove_file(&out);
            return Ok(JobResult::failed(format!(
                "timeout after {}s",
                timeout.as_secs()
            )));
        }
    };
    let result = if output.status.success() {
        let mut r: JobResult =
            serde_json::from_slice(&output.stdout).context("invalid handler output")?;
        if matches!(r.preview, JobPreview::Ready) {
            r.webp = Some(std::fs::read(&out).context("reading preview")?);
        }
        r
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        JobResult::failed(format!(
            "handler process failed ({}): {}",
            output.status,
            stderr.lines().last().unwrap_or("")
        ))
    };
    let _ = std::fs::remove_file(&out);
    Ok(result)
}
