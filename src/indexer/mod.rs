//! Background indexing runtime: scan requests, the worker loop (hashing and previews),
//! periodic rescans and the filesystem watcher.

pub mod hash;
pub mod rename;
pub mod scan;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use serde::Serialize;
use tokio::sync::{Notify, mpsc};

use crate::library;
use crate::state::AppState;

#[derive(Debug, Clone, Default, Serialize)]
pub struct InventoryProgress {
    /// Processing the files found (done of total).
    pub running: bool,
    pub done: usize,
    pub total: usize,
    /// Going through the folder (before the total is known), files found so far.
    pub walking: bool,
    pub found: usize,
    /// Waiting in the scan queue.
    pub queued: bool,
}

pub struct Indexer {
    /// Serializes scans and index-wide changes (one at a time keeps I/O and memory low on
    /// small hardware). Take it with [`Indexer::lock_scans`], which logs waits.
    scan_lock: tokio::sync::Mutex<()>,
    /// What holds `scan_lock` and since when (for the log when others have to wait).
    holder: Mutex<Option<(String, std::time::Instant)>>,
    /// Running scan: library, cancellation flag, files found while walking.
    running_scan: Mutex<Option<RunningScan>>,
    /// Libraries waiting for a scan (UI: "waiting for …"). In memory only.
    queued: Mutex<std::collections::HashSet<i64>>,
    wake: Notify,
    scan_tx: mpsc::UnboundedSender<i64>,
    scan_rx: Mutex<Option<mpsc::UnboundedReceiver<i64>>>,
    progress: Mutex<HashMap<i64, InventoryProgress>>,
    /// Design ids currently visible in the UI; their previews are processed first.
    visible: Mutex<Vec<i64>>,
    hashed: AtomicU64,
    watcher: Mutex<Option<WatchState>>,
}

#[derive(Clone)]
pub struct RunningScan {
    pub lib_id: i64,
    pub cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub found: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

/// Held scan lock; clears the holder description when dropped.
pub struct ScanGuard<'a> {
    _guard: tokio::sync::MutexGuard<'a, ()>,
    holder: &'a Mutex<Option<(String, std::time::Instant)>>,
}

impl Drop for ScanGuard<'_> {
    fn drop(&mut self) {
        *self.holder.lock().unwrap() = None;
    }
}

struct WatchState {
    watcher: notify::RecommendedWatcher,
    roots: HashMap<i64, PathBuf>,
}

impl Default for Indexer {
    fn default() -> Self {
        Self::new()
    }
}

impl Indexer {
    pub fn new() -> Self {
        let (scan_tx, scan_rx) = mpsc::unbounded_channel();
        Self {
            scan_lock: tokio::sync::Mutex::new(()),
            holder: Mutex::new(None),
            running_scan: Mutex::new(None),
            queued: Mutex::new(Default::default()),
            wake: Notify::new(),
            scan_tx,
            scan_rx: Mutex::new(Some(scan_rx)),
            progress: Mutex::new(HashMap::new()),
            visible: Mutex::new(Vec::new()),
            hashed: AtomicU64::new(0),
            watcher: Mutex::new(None),
        }
    }

    /// Takes the scan lock for `purpose`. Waiting is logged with what holds the lock, so
    /// a hanging request can be traced to e.g. a slow scan of a network share.
    pub async fn lock_scans(&self, purpose: impl Into<String>) -> ScanGuard<'_> {
        let purpose = purpose.into();
        let guard = match self.scan_lock.try_lock() {
            Ok(g) => g,
            Err(_) => {
                let holder = self
                    .holder
                    .lock()
                    .unwrap()
                    .as_ref()
                    .map(|(h, since)| format!("{h} (for {}s)", since.elapsed().as_secs()))
                    .unwrap_or_else(|| "?".into());
                tracing::info!("{purpose}: waiting for {holder}");
                let start = std::time::Instant::now();
                let g = self.scan_lock.lock().await;
                tracing::info!("{purpose}: waited {:.1}s", start.elapsed().as_secs_f64());
                g
            }
        };
        *self.holder.lock().unwrap() = Some((purpose, std::time::Instant::now()));
        ScanGuard {
            _guard: guard,
            holder: &self.holder,
        }
    }

    /// What holds the scan lock and for how many seconds (diagnostics).
    pub fn lock_holder(&self) -> Option<(String, u64)> {
        self.holder
            .lock()
            .unwrap()
            .as_ref()
            .map(|(h, since)| (h.clone(), since.elapsed().as_secs()))
    }

    /// Registers the running scan of a library; [`Indexer::cancel_scan`] sets its flag.
    pub fn scan_started(&self, lib_id: i64) -> RunningScan {
        self.queued.lock().unwrap().remove(&lib_id);
        let scan = RunningScan {
            lib_id,
            cancel: Default::default(),
            found: Default::default(),
        };
        *self.running_scan.lock().unwrap() = Some(scan.clone());
        scan
    }

    /// Library whose scan is running.
    pub fn running_scan_id(&self) -> Option<i64> {
        self.running_scan.lock().unwrap().as_ref().map(|s| s.lib_id)
    }

    pub fn dequeue(&self, lib_id: i64) {
        self.queued.lock().unwrap().remove(&lib_id);
    }

    pub fn scan_finished(&self) {
        *self.running_scan.lock().unwrap() = None;
    }

    /// Asks a running scan of the library to stop at the next file.
    pub fn cancel_scan(&self, lib_id: i64) -> bool {
        match &*self.running_scan.lock().unwrap() {
            Some(s) if s.lib_id == lib_id => {
                s.cancel.store(true, Ordering::Relaxed);
                true
            }
            _ => false,
        }
    }

    /// Queues a scan of a library (handled by the background scan loop).
    pub fn request_scan(&self, lib_id: i64) {
        self.queued.lock().unwrap().insert(lib_id);
        let _ = self.scan_tx.send(lib_id);
    }

    pub fn wake(&self) {
        self.wake.notify_one();
    }

    pub fn set_progress(&self, lib_id: i64, done: usize, total: usize) {
        self.progress.lock().unwrap().insert(
            lib_id,
            InventoryProgress {
                running: true,
                done,
                total,
                ..Default::default()
            },
        );
    }

    pub fn finish_progress(&self, lib_id: i64) {
        self.progress.lock().unwrap().remove(&lib_id);
    }

    pub fn progress(&self, lib_id: i64) -> InventoryProgress {
        let mut p = self
            .progress
            .lock()
            .unwrap()
            .get(&lib_id)
            .cloned()
            .unwrap_or_default();
        if let Some(s) = &*self.running_scan.lock().unwrap()
            && s.lib_id == lib_id
            && !p.running
        {
            p.walking = true;
            p.found = s.found.load(Ordering::Relaxed);
        }
        p.queued = !p.running && !p.walking && self.queued.lock().unwrap().contains(&lib_id);
        p
    }

    pub fn set_visible(&self, ids: Vec<i64>) {
        *self.visible.lock().unwrap() = ids;
        self.wake();
    }

    pub fn visible(&self) -> Vec<i64> {
        self.visible.lock().unwrap().clone()
    }

    /// Whether the filesystem watcher covers this library (diagnostics, tests).
    pub fn is_watched(&self, lib_id: i64) -> bool {
        self.watcher
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|w| w.roots.contains_key(&lib_id))
    }

    pub fn count_hashed(&self) {
        self.hashed.fetch_add(1, Ordering::Relaxed);
    }

    /// Number of files hashed since start (used by tests to verify resumption).
    pub fn hashed_count(&self) -> u64 {
        self.hashed.load(Ordering::Relaxed)
    }
}

/// Removes a library whose removal was requested ([`library::mark_removal`]); waits for
/// the scan lock. Failures keep the request, it is retried at the next start.
pub async fn remove_library(app: AppState, lib_id: i64) -> anyhow::Result<()> {
    let lib = match library::get(&app.db, lib_id).await {
        Ok(l) => l,
        // Removed, but the process ended before the request was cleared.
        Err(sqlx::Error::RowNotFound) => {
            library::mark_removal(&app.db, lib_id, false).await?;
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };
    let start = std::time::Instant::now();
    let result = async {
        let _scan = app
            .indexer
            .lock_scans(format!("remove library {}", lib.name))
            .await;
        scan::remove_library(&app, &lib).await
    }
    .await;
    match &result {
        Ok(()) => {
            library::mark_removal(&app.db, lib_id, false).await?;
            tracing::info!(
                "library {} removed in {:.1}s",
                lib.name,
                start.elapsed().as_secs_f64()
            );
            refresh_watches(&app).await;
        }
        Err(e) => tracing::error!("removing library {} failed: {e:#}", lib.name),
    }
    result
}

/// Starts all background tasks. Not called in tests, which drive the steps directly.
pub fn spawn(app: AppState) {
    // Removals interrupted by a restart.
    let resume = app.clone();
    tokio::spawn(async move {
        match library::pending_removals(&resume.db).await {
            Ok(ids) => {
                for id in ids {
                    let _ = remove_library(resume.clone(), id).await;
                }
            }
            Err(e) => tracing::error!("listing pending removals: {e}"),
        }
    });
    let rx = app.indexer.scan_rx.lock().unwrap().take();
    if let Some(rx) = rx {
        tokio::spawn(scan_loop(app.clone(), rx));
    }
    tokio::spawn(worker_loop(app.clone()));
    tokio::spawn(periodic_loop(app.clone()));
    tokio::spawn(reachability_loop(app.clone()));
    tokio::spawn(watch_loop(app));
}

async fn scan_loop(app: AppState, mut rx: mpsc::UnboundedReceiver<i64>) {
    while let Some(first) = rx.recv().await {
        // Coalesce queued requests.
        let mut ids = vec![first];
        while let Ok(id) = rx.try_recv() {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        for id in ids {
            // Failures are logged by the scan itself; a library removed meanwhile is gone.
            if let Err(e) = scan::scan_library(&app, id, &scan::ScanOptions::default()).await
                && !e.is::<scan::Cancelled>()
                && !matches!(
                    e.downcast_ref::<sqlx::Error>(),
                    Some(sqlx::Error::RowNotFound)
                )
            {
                tracing::debug!("scan of library {id}: {e:#}");
            }
        }
        // Libraries that came back online need their watch re-established.
        refresh_watches(&app).await;
    }
}

/// Does one unit of background work. Returns whether there was anything to do.
pub async fn work_once(app: &AppState) -> anyhow::Result<bool> {
    // 1. Previews for designs visible in the UI.
    if crate::preview::queue::process_next(app, true).await? {
        return Ok(true);
    }
    // 2. Hashing.
    if hash::hash_batch(app, 16).await? > 0 {
        return Ok(true);
    }
    // 3. Remaining previews and metadata.
    if crate::preview::queue::process_next(app, false).await? {
        return Ok(true);
    }
    hash::advance_phases(app).await?;
    Ok(false)
}

async fn worker_loop(app: AppState) {
    loop {
        match work_once(&app).await {
            Ok(true) => continue,
            Ok(false) => {}
            Err(e) => tracing::error!("background worker: {e:#}"),
        }
        let _ = tokio::time::timeout(Duration::from_secs(30), app.indexer.wake.notified()).await;
    }
}

async fn periodic_loop(app: AppState) {
    // Startup: continue interrupted initializations and pick up changes made while down.
    request_all(&app).await;
    let interval = app.cfg.rescan_interval_secs;
    if interval == 0 {
        return;
    }
    let mut tick = tokio::time::interval(Duration::from_secs(interval));
    tick.tick().await;
    loop {
        tick.tick().await;
        request_all(&app).await;
    }
}

/// Seconds between the light reachability checks (between them, a scan may also notice).
const REACHABILITY_SECS: u64 = 120;

/// Live online/offline state without scanning: is the root still readable (an unmounted
/// NAS or a pulled cable shows within minutes, not only at the next hourly rescan)? A
/// library that comes back is scanned to pick up what changed meanwhile.
async fn reachability_loop(app: AppState) {
    let mut tick = tokio::time::interval(Duration::from_secs(REACHABILITY_SECS));
    tick.tick().await;
    loop {
        tick.tick().await;
        if let Err(e) = check_reachability(&app).await {
            tracing::error!("reachability check: {e:#}");
        }
    }
}

/// One pass of the reachability check; returns the libraries whose state changed.
pub async fn check_reachability(app: &AppState) -> anyhow::Result<Vec<i64>> {
    let mut changed = Vec::new();
    for lib in library::list(&app.db)
        .await?
        .iter()
        .filter(|l| !l.is_managed())
    {
        // A scan running for it decides itself.
        if app.indexer.running_scan_id() == Some(lib.id) {
            continue;
        }
        let online = library::check_online(&app.db, lib).await;
        if online == lib.is_online() {
            continue;
        }
        let status = if online { "online" } else { "offline" };
        library::set_status(&app.db, lib.id, status).await?;
        changed.push(lib.id);
        if online {
            tracing::info!("library {} is reachable again", lib.name);
            app.indexer.request_scan(lib.id);
        } else {
            tracing::warn!("library {} ({}) is not reachable", lib.name, lib.root_path);
        }
    }
    Ok(changed)
}

async fn request_all(app: &AppState) {
    match library::list(&app.db).await {
        Ok(libs) => {
            for lib in libs {
                app.indexer.request_scan(lib.id);
            }
        }
        Err(e) => tracing::error!("listing libraries: {e}"),
    }
}

/// Filesystem watcher for external libraries. Events are debounced per library and turned
/// into (cheap, stat-only) rescans. Watchers are unreliable on bind mounts and network
/// shares, hence the additional periodic rescan.
async fn watch_loop(app: AppState) {
    let (tx, mut rx) = mpsc::unbounded_channel::<WatchMsg>();
    let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(ev) = res {
            for msg in watch_messages(ev) {
                let _ = tx.send(msg);
            }
        }
    });
    match watcher {
        Ok(w) => {
            *app.indexer.watcher.lock().unwrap() = Some(WatchState {
                watcher: w,
                roots: HashMap::new(),
            });
        }
        Err(e) => {
            tracing::warn!("filesystem watcher unavailable, relying on periodic rescans: {e}");
            return;
        }
    }
    refresh_watches(&app).await;

    let debounce = Duration::from_millis(app.cfg.watch_debounce_ms);
    let mut pending: HashSet<i64> = HashSet::new();
    loop {
        let next = if pending.is_empty() {
            rx.recv().await
        } else {
            match tokio::time::timeout(debounce, rx.recv()).await {
                Ok(p) => p,
                Err(_) => {
                    for id in pending.drain() {
                        app.indexer.request_scan(id);
                    }
                    continue;
                }
            }
        };
        let Some(msg) = next else { return };
        let paths = match msg {
            WatchMsg::Changed(p) => vec![p],
            WatchMsg::Renamed(from, to) => {
                // Direct rewrite of the index rows, no hashing; the rescan below then
                // finds everything consistent.
                if let Err(e) = rename::apply_rename(&app, &from, &to).await {
                    tracing::warn!("rename {} → {}: {e:#}", from.display(), to.display());
                }
                vec![from, to]
            }
        };
        let roots = app
            .indexer
            .watcher
            .lock()
            .unwrap()
            .as_ref()
            .map(|w| w.roots.clone())
            .unwrap_or_default();
        for (id, root) in roots {
            if paths.iter().any(|p| p.starts_with(&root)) {
                pending.insert(id);
            }
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum WatchMsg {
    Changed(PathBuf),
    /// Rename with both paths known (inotify pairs them when both lie in the watched tree).
    Renamed(PathBuf, PathBuf),
}

/// Translates a watcher event. Access events (our own reads while hashing/rendering)
/// are ignored.
pub fn watch_messages(ev: notify::Event) -> Vec<WatchMsg> {
    use notify::EventKind;
    use notify::event::{ModifyKind, RenameMode};
    match ev.kind {
        EventKind::Access(_) => Vec::new(),
        EventKind::Modify(ModifyKind::Name(RenameMode::Both)) if ev.paths.len() == 2 => {
            let mut it = ev.paths.into_iter();
            vec![WatchMsg::Renamed(it.next().unwrap(), it.next().unwrap())]
        }
        _ => ev.paths.into_iter().map(WatchMsg::Changed).collect(),
    }
}

/// Syncs watched paths with the current external libraries (after create/edit/remove).
pub async fn refresh_watches(app: &AppState) {
    let libs = match library::list(&app.db).await {
        Ok(l) => l,
        Err(_) => return,
    };
    let wanted: HashMap<i64, PathBuf> = libs
        .into_iter()
        .filter(|l| !l.is_managed())
        .map(|l| (l.id, l.root()))
        .collect();
    let mut guard = app.indexer.watcher.lock().unwrap();
    let Some(state) = guard.as_mut() else { return };
    let current = state.roots.clone();
    for (id, root) in &current {
        if wanted.get(id) != Some(root) {
            let _ = state.watcher.unwatch(root);
            state.roots.remove(id);
        }
    }
    for (id, root) in wanted {
        if state.roots.contains_key(&id) {
            continue;
        }
        match state.watcher.watch(&root, RecursiveMode::Recursive) {
            Ok(()) => {
                state.roots.insert(id, root);
            }
            Err(e) => tracing::warn!("cannot watch {}: {e}", root.display()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{AccessKind, CreateKind, ModifyKind, RenameMode};
    use notify::{Event, EventKind};

    #[test]
    fn watcher_events_are_translated() {
        let rename = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path("/lib/a.svg".into())
            .add_path("/lib/b.svg".into());
        assert_eq!(
            watch_messages(rename),
            vec![WatchMsg::Renamed("/lib/a.svg".into(), "/lib/b.svg".into())]
        );
        // Unpaired halves are ordinary changes (the rescan resolves them).
        let from = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::From)))
            .add_path("/lib/a.svg".into());
        assert_eq!(
            watch_messages(from),
            vec![WatchMsg::Changed("/lib/a.svg".into())]
        );
        let create = Event::new(EventKind::Create(CreateKind::File)).add_path("/lib/c.svg".into());
        assert_eq!(
            watch_messages(create),
            vec![WatchMsg::Changed("/lib/c.svg".into())]
        );
        let read = Event::new(EventKind::Access(AccessKind::Read)).add_path("/lib/c.svg".into());
        assert!(watch_messages(read).is_empty());
    }
}
