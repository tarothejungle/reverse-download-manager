//! Bridge between the egui main thread and the async world (engine +
//! integration servers).
//!
//! Design: one background thread owns a tokio runtime. It hosts the same
//! wiring as the headless `rdm-server` binary (engine, RPC, integration
//! HTTP, single-instance files) plus a sampler that converts engine state
//! into `Update` snapshots (rows with per-item speed/ETA) for the GUI
//! thread. Commands flow the other way through an unbounded tokio channel;
//! updates scroll back through a plain mpsc (the GUI polls it per frame).

use crate::language::tr;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;

use rdm_core::{DownloadEngine, DownloadStatus, NewDownload};
use rdm_server::config::{self, IntegrationSettings};
use rdm_server::http_int::{serve as serve_http, IntegrationApi, IntegrationConfig};
use rdm_server::lock;
use rdm_server::rpc::{self, RpcServerApi, INTEGRATION_DISABLED};
use rdm_server::torrent_review::{TorrentReviewInbox, TorrentReviewSender};

/// One download row for the list view.
#[derive(Clone, Debug)]
pub struct Row {
    pub id: u64,
    pub name: String,
    pub folder: String,
    pub url: String,
    pub status: DownloadStatus,
    pub last_error: Option<String>,
    pub threads: Option<u32>,
    pub downloaded: u64,
    pub total: Option<u64>,
    /// Speed in bytes/second (EMA of 400 ms samples; 0.0 when idle).
    pub speed_bps: f64,
    /// Smoothed estimate based on `speed_bps`.
    pub eta: Option<Duration>,
    /// Unix time in milliseconds, set by the engine once the file is done.
    pub completed_at_ms: Option<i64>,
}

impl Row {
    pub fn percent(&self) -> Option<f64> {
        if self.status == DownloadStatus::Completed {
            return Some(100.0);
        }
        self.total.and_then(|t| {
            if t > 0 {
                Some((self.downloaded.min(t) as f64 / t as f64) * 100.0)
            } else {
                None
            }
        })
    }
}

/// What the background thread tells the GUI.
pub enum Update {
    VideoReview(String),
    Added(u64),
    Conflict {
        request: NewDownload,
        path: String,
    },
    Rows(Vec<Row>),
    Queue(rdm_core::QueueSnapshot),
    BrowserIntegration {
        request: u64,
        result: Result<crate::browser::Outcome, String>,
    },
    VideoProbe {
        request: u64,
        result: Result<rdm_core::video_metadata::VideoMetadata, String>,
    },
    FileOpenResult {
        id: u64,
        result: Result<(), String>,
    },
    /// Transient message surfaced as an inline label (add failures, etc.).
    Notice(String),
}

/// What the GUI tells the background thread.
pub enum Command {
    AddResolved(NewDownload, rdm_core::ConflictPolicy),
    Add(NewDownload),
    AddVideo(NewDownload, String),
    Start(u64),
    Pause(u64),
    StartQueue,
    PauseQueue,
    ConfigureQueue(u32, u32),
    ReorderQueue(Vec<u64>),
    SetConnections(u64, Option<u32>),
    Remove(u64, bool),
    OpenFile(u64),
    OpenFolder(PathBuf),
    BrowserIntegration {
        request: u64,
        operation: crate::browser::Operation,
    },
    VideoProbe {
        request: u64,
        url: String,
    },
    /// Persist settings (message carries the new file contents). The
    /// integration HTTP server is restarted to apply port/key/auth.
    ApplySettings(Box<IntegrationSettings>),
    ExitApp,
}

pub struct Bridge {
    cmd_tx: tokio::sync::mpsc::UnboundedSender<Command>,
    updates: mpsc::Receiver<Update>,
    /// Set by the bridge when something external (RPC `exit`) shut the
    /// instance down; the GUI window closes on the next frame.
    pub closed: Arc<AtomicBool>,
    /// Live integration port for the status bar (negative → disabled /
    /// unknown, matching `getIntegrationPort` semantics).
    pub integration_port: Arc<AtomicI32>,
    pub default_folder: PathBuf,
    pub torrent_reviews: TorrentReviewInbox,
    /// Kept alive so the background thread stays ordered (not joined);
    /// cleanup runs when the thread observes the dropped channel.
    #[allow(dead_code)]
    background: Option<std::thread::JoinHandle<()>>,
}

impl Bridge {
    /// Fire-and-forget command send (GUI side).
    pub fn send(&self, command: Command) {
        let _ = self.send_checked(command);
    }

    pub fn send_checked(&self, command: Command) -> Result<(), String> {
        if matches!(command, Command::ExitApp) {
            self.torrent_reviews.close();
        }
        self.cmd_tx
            .send(command)
            .map_err(|_| tr("RDM sudah berhenti. Buka aplikasi kembali.", "RDM has stopped. Reopen the app.").into())
    }

    /// Drains queued notices/rows; called each frame.
    #[must_use]
    pub fn poll(&self) -> Option<Update> {
        self.updates.try_recv().ok()
    }

    #[cfg(test)]
    pub(crate) fn test_channel(
        default_folder: PathBuf,
    ) -> (
        Self,
        tokio::sync::mpsc::UnboundedReceiver<Command>,
        mpsc::Sender<Update>,
    ) {
        let (cmd_tx, commands) = tokio::sync::mpsc::unbounded_channel();
        let (updates_tx, updates) = mpsc::channel();
        (
            Self {
                cmd_tx,
                updates,
                closed: Arc::new(AtomicBool::new(false)),
                integration_port: Arc::new(AtomicI32::new(INTEGRATION_DISABLED)),
                default_folder,
                torrent_reviews: TorrentReviewInbox::new().1,
                background: None,
            },
            commands,
            updates_tx,
        )
    }
}

/// Spawns the background thread. The single-instance lock must already be
/// held by the caller. `gui_requested_exit` is the app-level shutdown flag
/// the window-close handler flips before calling `shutdown()`.
pub fn spawn(config_dir: PathBuf, engine: DownloadEngine, settings: IntegrationSettings, ctx: eframe::egui::Context) -> Bridge {
    spawn_with_browser(config_dir, engine, settings, ctx, crate::browser::run)
}

fn spawn_with_browser<R, F>(
    config_dir: PathBuf,
    engine: DownloadEngine,
    settings: IntegrationSettings,
    ctx: eframe::egui::Context,
    run_browser: R,
) -> Bridge
where
    R: Fn(crate::browser::Operation) -> F + Send + 'static,
    F: std::future::Future<Output = Result<crate::browser::Outcome, String>> + Send + 'static,
{
    let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel::<Command>();
    let (tx, rx) = mpsc::channel::<Update>();
    let closed = Arc::new(AtomicBool::new(false));
    let integration_port = Arc::new(AtomicI32::new(rpc::INTEGRATION_UNKNOWN));
    let (review_sender, torrent_reviews) = TorrentReviewInbox::new();

    let default_folder = settings
        .download_dir
        .as_deref()
        .filter(|d| !d.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| config_dir.join("Downloads"));
    std::fs::create_dir_all(&default_folder).ok();
    let default_folder_for_rpc = default_folder.clone();

    // Clones for the thread (the Arc probes stay with the Bridge handle so
    // the GUI can observe `closed` and the port live).
    let closed_for_thread = closed.clone();
    let port_for_thread = integration_port.clone();

    let background = std::thread::Builder::new()
        .name("rdm-background".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .build()
                .expect("tokio runtime");
            rt.block_on(run_background(
                config_dir,
                engine,
                settings,
                default_folder_for_rpc,
                cmd_rx,
                tx,
                closed_for_thread,
                port_for_thread,
                review_sender,
                ctx,
                run_browser,
            ));
        })
        .expect("spawn background thread");

    Bridge {
        cmd_tx,
        updates: rx,
        closed,
        integration_port,
        default_folder,
        torrent_reviews,
        background: Some(background),
    }
}

async fn run_background<R, F>(
    config_dir: PathBuf,
    engine: DownloadEngine,
    settings: IntegrationSettings,
    default_folder: PathBuf,
    mut cmd_rx: tokio::sync::mpsc::UnboundedReceiver<Command>,
    tx: mpsc::Sender<Update>,
    closed: Arc<AtomicBool>,
    integration_port: Arc<AtomicI32>,
    torrent_reviews: TorrentReviewSender,
    ctx: eframe::egui::Context,
    run_browser: R,
) where
    R: Fn(crate::browser::Operation) -> F + Send + 'static,
    F: std::future::Future<Output = Result<crate::browser::Outcome, String>> + Send + 'static,
{
    let shutdown = CancellationToken::new();
    // Subscribe before publishing either ingress endpoint. Restored rows are
    // already loaded; only new ItemAdded events should open progress windows.
    let mut engine_events = engine.subscribe();
    let api = Arc::new(RpcServerApi {
        engine: engine.clone(),
        default_folder: default_folder.clone(),
        integration_port: integration_port.clone(),
        exit: shutdown.clone(),
        config_dir: config_dir.clone(),
        torrent_reviews: Some(torrent_reviews.clone()),
    });

    // RPC (single instance) on an ephemeral loopback port, documented in
    // the app.port file. Failure is fatal but must not panic the window.
    let mut rpc_task = None;
    if let Ok(rpc_listener) = rpc::bind().await {
        if let Ok(port) = rpc_listener.local_addr().map(|a| a.port()) {
            lock::write_port(&config_dir, port).ok();
            rpc_task = Some(tokio::spawn(rpc::serve(api.clone(), rpc_listener, shutdown.clone())));
        }
    }

    // Propagate RPC `exit` to the window ("closed" flips; the GUI checks it
    // every frame and issues ViewportCommand::Close).
    {
        let closed = closed.clone();
        let shutdown_exit = shutdown.clone();
        tokio::spawn(async move {
            shutdown_exit.cancelled().await;
            closed.store(true, Ordering::SeqCst);
        });
    }

    let mut integration = IntegrationHandle::new(engine.clone(), default_folder.clone(), torrent_reviews.clone());
    if let Some(notice) = integration
        .restart(&settings, integration_port.clone())
        .await
    {
        let _ = tx.send(Update::Notice(notice));
    }

    // Sampler: engine state → rows, 400 ms cadence.
    let sampler_stop = shutdown.clone();
    let sampler_engine = engine.clone();
    let sampler_tx = tx.clone();
    let sampler = tokio::spawn(sampler_loop(sampler_engine, sampler_tx, sampler_stop));
    let mut browser_jobs = tokio::task::JoinSet::new();
    let mut browser_request = None;
    let mut video_jobs = tokio::task::JoinSet::new();
    let mut video_request = None;

    // Command loop.
    loop {
        tokio::select! {
            _ = shutdown.cancelled() => break,
            event = engine_events.recv() => {
                if let Ok(rdm_core::EngineEvent::VideoReview(url)) = event {
                    let _ = tx.send(Update::VideoReview(url));
                    #[cfg(all(windows, not(test)))]
                    crate::tray::wake_window(false);
                    ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
                } else if let Ok(rdm_core::EngineEvent::ItemAdded { id }) = event {
                    if tx.send(Update::Added(id)).is_ok() {
                        ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
                    }
                }
            },
            result = browser_jobs.join_next(), if browser_request.is_some() => {
                let request = browser_request.take().unwrap();
                let result = match result {
                    Some(Ok(result)) => result,
                    _ => Err(tr("Pemeriksaan integrasi terhenti. Coba cek browser lagi.", "Integration check interrupted. Check browsers again.").into()),
                };
                let _ = tx.send(Update::BrowserIntegration { request, result });
            },
            result = video_jobs.join_next(), if video_request.is_some() => {
                let request = video_request.take().unwrap();
                let result = match result {
                    Some(Ok(result)) => result,
                    _ => Err(tr("Pemeriksaan video terhenti. Coba lagi.", "Video check interrupted. Try again.").into()),
                };
                let _ = tx.send(Update::VideoProbe { request, result });
                ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
            },
            command = cmd_rx.recv() => match command {
                Some(Command::ExitApp) | None => break,
                Some(cmd) => {
                    if let Command::VideoProbe { request, url } = cmd {
                        if video_request.is_some() {
                            let _ = tx.send(Update::VideoProbe { request,
                                result: Err(tr("Pemeriksaan video masih berjalan. Tunggu sampai selesai.", "A video check is already in progress. Wait for it to finish.").into()) });
                        } else if let Ok(executable) = std::env::current_exe() {
                            if let Some(dir) = executable.parent() {
                                let executable = rdm_core::video_probe::bundled_executable(dir);
                                video_request = Some(request);
                                video_jobs.spawn(async move { rdm_core::video_probe::probe(&executable, &url).await });
                            } else {
                                let _ = tx.send(Update::VideoProbe { request, result: Err(tr("Lokasi aplikasi tidak tersedia.", "Application path unavailable.").into()) });
                            }
                        } else {
                            let _ = tx.send(Update::VideoProbe { request, result: Err(tr("Lokasi aplikasi tidak tersedia.", "Application path unavailable.").into()) });
                        }
                        continue;
                    }
                    if let Command::BrowserIntegration { request, operation } = cmd {
                        if browser_request.is_some() {
                            let _ = tx.send(Update::BrowserIntegration { request,
                                result: Err(tr("Proses integrasi masih berjalan. Tunggu sampai selesai.", "Integration is in progress. Wait for it to finish.").into()) });
                        } else {
                            browser_request = Some(request);
                            browser_jobs.spawn(run_browser(operation));
                        }
                        continue;
                    }
                    if let Command::Add(new) = cmd {
                        match engine.add(new.clone()).await {
                            Ok(_) => {},
                            Err(rdm_core::AddError::FileExists(path)) => { let _ = tx.send(Update::Conflict { request: new, path }); },
                            Err(e) => { let _ = tx.send(Update::Notice(tr_format!("Gagal menambah unduhan: {e}", "Could not add download: {e}"))); },
                        }
                        continue;
                    }
                    if let Some(update) =
                        apply(cmd, &engine, &mut integration, &integration_port, &config_dir).await
                    {
                        let _ = tx.send(update);
                    }
                }
            },
        }
    }

    torrent_reviews.close();
    shutdown.cancel();
    browser_jobs.shutdown().await;
    video_jobs.shutdown().await;
    let _ = sampler.await;
    integration.stop().await;
    if let Some(task) = rpc_task { let _ = task.await; }
    engine.shutdown().await;
    lock::remove_port(&config_dir);
    // Trailing rows update so the final frame shows terminal states.
    let _ = tx.send(Update::Rows(emit_rows(&engine).await));
}

/// Applies one command and returns its GUI feedback, if any.
async fn apply(
    cmd: Command,
    engine: &DownloadEngine,
    integration: &mut IntegrationHandle,
    integration_port: &Arc<AtomicI32>,
    config_dir: &std::path::Path,
) -> Option<Update> {
    let notice = match cmd {
        Command::AddVideo(new, format) => Some(match engine.add_video(new, format, rdm_core::ConflictPolicy::Numbered).await {
            Ok(id) => tr_format!("Video ditambahkan dengan ID {id}.", "Added video with ID {id}."),
            Err(e) => tr_format!("Gagal menambah video: {e}", "Could not add video: {e}"),
        }),
        Command::AddResolved(new, policy) => engine
            .add_with_policy(new, policy)
            .await
            .err()
            .map(|e| tr_format!("Gagal menyelesaikan konflik: {e}", "Could not resolve conflict: {e}")),
        Command::Add(new) => match engine.add(new).await {
            Ok(_id) => None,
            Err(e) => Some(tr_format!("Gagal menambah unduhan: {e}", "Could not add download: {e}")),
        },
        Command::Start(id) => engine
            .start(id)
            .await
            .err()
            .map(|e| tr_format!("mulai #{id}: {e}", "Start #{id}: {e}")),
        Command::Pause(id) => engine
            .pause_checked(id)
            .await
            .err()
            .map(|e| tr_format!("Jeda #{id}: {e}", "Pause #{id}: {e}")),
        Command::StartQueue => engine
            .start_queue()
            .await
            .err()
            .map(|e| tr_format!("Mulai antrean: {e}", "Start queue: {e}")),
        Command::PauseQueue => {
            engine.pause_queue().await;
            None
        }
        Command::ConfigureQueue(active, threads) => engine
            .configure_queue(active, threads)
            .await
            .err()
            .map(|e| tr_format!("Antrean: {e}", "Queue: {e}")),
        Command::ReorderQueue(order) => engine
            .reorder_queue(order)
            .await
            .err()
            .map(|e| tr_format!("Urutan antrean: {e}", "Queue order: {e}")),
        Command::SetConnections(id, threads) => engine
            .set_connections(id, threads)
            .await
            .err()
            .map(|e| tr_format!("Koneksi #{id}: {e}", "Connections #{id}: {e}")),
        Command::Remove(id, delete_file) => engine
            .remove(id, delete_file)
            .await
            .err()
            .map(|e| tr_format!("hapus #{id}: {e}", "Remove #{id}: {e}")),
        Command::ApplySettings(settings) => {
            if let Err(e) = config::save_settings(config_dir, &settings) {
                return Some(Update::Notice(tr_format!("simpan pengaturan: {e}", "Save settings: {e}")));
            }
            let notice = integration
                .restart(&settings, integration_port.clone())
                .await;
            notice.or_else(|| Some(tr("Pengaturan disimpan. Perubahan folder bawaan berlaku setelah aplikasi dibuka ulang.", "Settings saved. Reopen RDM to use the new default folder.").into()))
        }
        Command::OpenFile(id) => {
            let result = match completed_file(engine, id).await {
                Ok(path) => tokio::task::spawn_blocking(move || open_file(&path))
                    .await
                    .unwrap_or_else(|_| Err(tr("Pembukaan file terhenti. Coba buka file lagi.", "Opening the file was interrupted. Try again.").into())),
                Err(error) => Err(error),
            };
            return Some(Update::FileOpenResult { id, result });
        }
        Command::OpenFolder(path) => {
            #[cfg(windows)]
            if let Err(e) = std::process::Command::new("explorer.exe").arg(path).spawn() {
                return Some(Update::Notice(tr_format!("Tidak bisa membuka folder: {e}", "Could not open folder: {e}")));
            }
            None
        }
        Command::BrowserIntegration { .. } | Command::VideoProbe { .. } | Command::ExitApp => None,
    };
    notice.map(Update::Notice)
}

async fn completed_file(engine: &DownloadEngine, id: u64) -> Result<PathBuf, String> {
    let item = engine.item(id).await.ok_or(tr("Unduhan sudah tidak ada di daftar.", "The download is no longer in the list."))?;
    if item.status != DownloadStatus::Completed {
        return Err(tr("File belum selesai diunduh. Tunggu status Selesai sebelum membukanya.", "Wait for the download to finish before opening the file.").into());
    }
    let mut parts = std::path::Path::new(&item.name).components();
    if !matches!(parts.next(), Some(std::path::Component::Normal(_))) || parts.next().is_some() {
        return Err(tr("Nama file tersimpan tidak valid. Periksa lokasi lewat Detail.", "Invalid saved file name. Check the path in Details.").into());
    }
    let path = std::path::absolute(item.folder.join(&item.name))
        .map_err(|_| tr("Lokasi file tidak dapat dibaca. Periksa lokasi lewat Detail.", "Cannot read the file path. Check the path in Details."))?;
    if !path.is_file() {
        return Err(tr("File tidak ditemukan atau bukan berkas. Periksa lokasi lewat Buka folder.", "File missing or invalid. Select Open folder to check its location.").into());
    }
    Ok(path)
}

#[cfg(windows)]
pub(crate) fn open_file(path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let mut file: Vec<u16> = path.as_os_str().encode_wide().collect();
    if file.contains(&0) {
        return Err(tr("Lokasi file tidak valid.", "Invalid file path.").into());
    }
    file.push(0);
    let verb = [b'o' as u16, b'p' as u16, b'e' as u16, b'n' as u16, 0];
    // All UTF-16 buffers outlive the call; the path is not a shell command.
    let result = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(),
            std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL)
    } as isize;
    if result <= 32 {
        Err(tr_format!("Windows tidak bisa membuka file (kode {result}). Periksa aplikasi bawaan atau gunakan Buka folder.", "Windows could not open the file (code {result}). Check the default app or select Open folder."))
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
pub(crate) fn open_file(_path: &std::path::Path) -> Result<(), String> {
    Err(tr("Buka file tersedia pada Windows. Gunakan lokasi file di Detail.", "Open file requires Windows. Find the path in Details.").into())
}

/// Snapshot all engine items (row without speed data).
async fn emit_rows(engine: &DownloadEngine) -> Vec<Row> {
    let mut rows = Vec::new();
    for it in engine.items().await {
        let downloaded = engine.progress(it.id).map(|p| p.downloaded).unwrap_or(0);
        rows.push(Row {
            id: it.id,
            name: it.name.clone(),
            folder: it.folder.display().to_string(),
            url: it.url.clone(),
            status: it.status,
            last_error: it.last_error.clone(),
            threads: it.threads,
            downloaded,
            total: it.size,
            speed_bps: 0.0,
            eta: None,
            completed_at_ms: it.completed_at_ms.map(|ms| ms as i64),
        });
    }
    rows
}

/// The integration HTTP server handle: start / stop / restart.
struct IntegrationHandle {
    engine: DownloadEngine,
    fallback: PathBuf,
    stop: Option<CancellationToken>,
    task: Option<tokio::task::JoinHandle<std::io::Result<()>>>,
    torrent_reviews: TorrentReviewSender,
}

impl IntegrationHandle {
    fn new(engine: DownloadEngine, fallback: PathBuf, torrent_reviews: TorrentReviewSender) -> Self {
        IntegrationHandle {
            engine,
            fallback,
            stop: None,
            task: None,
            torrent_reviews,
        }
    }

    async fn restart(
        &mut self,
        settings: &IntegrationSettings,
        integration_port: Arc<AtomicI32>,
    ) -> Option<String> {
        self.stop().await;
        if settings.api_enabled {
            match config::bind_integration(settings.port).await {
                Ok(listener) => {
                    let port = listener
                        .local_addr()
                        .map(|a| a.port())
                        .unwrap_or(settings.port);
                    integration_port.store(port as i32, Ordering::SeqCst);
                    let http_api = Arc::new(IntegrationApi {
                        engine: self.engine.clone(),
                        default_folder: self.fallback.clone(),
                        torrent_reviews: Some(self.torrent_reviews.clone()),
                        cfg: IntegrationConfig {
                            port,
                            api_key: settings.api_key.clone(),
                            auth_enforced: settings.api_auth_enabled,
                        },
                    });
                    let stop_token = CancellationToken::new();
                    self.stop = Some(stop_token.clone());
                    self.task = Some(tokio::spawn(serve_http(http_api, listener, stop_token)));
                }
                Err(e) => {
                    integration_port.store(INTEGRATION_DISABLED, Ordering::SeqCst);
                    return Some(tr_format!("API integrasi gagal aktif di port {}: {e}. Periksa port di pengaturan RDM.", "Could not start the integration API on port {}: {e}. Check the port in RDM settings.",
                        settings.port
                    ));
                }
            }
        } else {
            integration_port.store(INTEGRATION_DISABLED, Ordering::SeqCst);
        }
        None
    }

    async fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.cancel();
        }
        if let Some(task) = self.task.take() { let _ = task.await; }
    }
}

/// Sample loop: every 400 ms ship a snapshot with per-item speed/ETA.
async fn sampler_loop(engine: DownloadEngine, tx: mpsc::Sender<Update>, stop: CancellationToken) {
    let mut last: HashMap<u64, (u64, Instant)> = HashMap::new();
    let mut ema: HashMap<u64, f64> = HashMap::new();
    let mut tick = tokio::time::interval(Duration::from_millis(400));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = stop.cancelled() => return,
            _ = tick.tick() => {}
        }
        let items = engine.items().await;
        if tx.send(Update::Queue(engine.queue().await)).is_err() {
            return;
        }
        let mut rows = Vec::with_capacity(items.len());
        for it in items {
            let (downloaded, total) = match engine.progress(it.id) {
                Some(p) => {
                    if it.status == DownloadStatus::Completed {
                        (it.size.unwrap_or(p.downloaded), it.size)
                    } else {
                        (p.downloaded, it.size)
                    }
                }
                None => (0, it.size),
            };
            let now = Instant::now();
            let speed = if it.status == DownloadStatus::Downloading {
                match last.insert(it.id, (downloaded, now)) {
                    Some((prev_bytes, prev_at)) => {
                        let dt = now.duration_since(prev_at).as_secs_f64();
                        if downloaded < prev_bytes {
                            // restart / reset: drop the old sample
                            0.0
                        } else if dt > 0.05 {
                            (downloaded - prev_bytes) as f64 / dt
                        } else {
                            *ema.get(&it.id).unwrap_or(&0.0)
                        }
                    }
                    None => 0.0,
                }
            } else {
                last.remove(&it.id);
                0.0
            };
            // Exponential moving average keeps the number calm.
            let entry = ema.entry(it.id).or_insert(0.0);
            *entry = if speed > 0.0 {
                0.7 * *entry + 0.3 * speed
            } else if it.status != DownloadStatus::Downloading {
                0.0
            } else {
                *entry
            };
            let effective = *entry;
            let eta = match total {
                Some(t) if t > downloaded && effective > 1.0 => {
                    Some(Duration::from_secs_f64((t - downloaded) as f64 / effective))
                }
                Some(t) if downloaded >= t && t > 0 => Some(Duration::ZERO),
                _ => None,
            };
            rows.push(Row {
                id: it.id,
                name: it.name.clone(),
                folder: it.folder.display().to_string(),
                url: it.url.clone(),
                status: it.status,
                last_error: it.last_error.clone(),
                threads: it.threads,
                downloaded,
                total,
                speed_bps: effective,
                eta,
                completed_at_ms: it.completed_at_ms.map(|ms| ms as i64),
            });
        }
        if tx.send(Update::Rows(rows)).is_err() {
            return; // GUI closed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(label: &str) -> (PathBuf, DownloadEngine) {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("rdm-gui-{}-{stamp}-{label}", std::process::id()));
        let engine = DownloadEngine::new(
            dir.join("download_db"),
            rdm_core::EngineConfig {
                max_retries: 0,
                part_max_tries: 1,
                ..rdm_core::EngineConfig::default()
            },
        )
        .unwrap();
        (dir, engine)
    }

    fn settings() -> IntegrationSettings {
        IntegrationSettings {
            api_enabled: false,
            port: 15152,
            api_auth_enabled: true,
            api_key: None,
            download_dir: None,
        }
    }

    async fn wait_update(bridge: &Bridge, matches: impl Fn(&Update) -> bool) -> Update {
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                while let Some(update) = bridge.poll() {
                    if matches(&update) {
                        return update;
                    }
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("bridge did not publish the expected update")
    }

    async fn close(mut bridge: Bridge, dir: PathBuf) {
        bridge.send(Command::ExitApp);
        let background = bridge.background.take().unwrap();
        tokio::task::spawn_blocking(move || background.join())
            .await
            .unwrap()
            .unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn video_review_native_message_reaches_gui_without_adding_download() {
        let (dir, engine) = fixture("video-review");
        let bridge = spawn(dir.clone(), engine.clone(), settings(), Default::default());
        let dispatcher = rdm_server::native::AppRpcDispatcher {
            config_dir: dir.clone(), default_folder: dir.join("Downloads"),
        };
        let url = "https://example.test/watch?v=1";
        let frame = serde_json::json!({"id":"F_1", "content": {
            "action":"add", "isError":false, "payload": serde_json::json!({
                "items":[{"type":"videoReview", "link":url, "headers":{}}], "options":{"silentStart":true}
            }).to_string()
        }});
        let reply = rdm_server::native::handle_bytes(&dispatcher, frame.to_string().as_bytes()).await.unwrap();
        let reply: serde_json::Value = serde_json::from_slice(&reply).unwrap();
        assert_ne!(reply["content"]["isError"], true, "{reply}");
        wait_update(&bridge, |update| matches!(update, Update::VideoReview(link) if link == url)).await;
        assert!(engine.items().await.is_empty());
        close(bridge, dir).await;
    }

    #[tokio::test]
    async fn video_probe_missing_component_does_not_block_engine_commands() {
        let (dir, engine) = fixture("video-probe");
        let bridge = spawn(dir.clone(), engine.clone(), settings(), Default::default());
        bridge.send(Command::VideoProbe { request: 7, url: "file:///private".into() });
        let update = wait_update(&bridge, |update| matches!(update, Update::VideoProbe { request: 7, .. })).await;
        let Update::VideoProbe { result: Err(error), .. } = update else { panic!("invalid URL was accepted") };
        assert!(error.contains("HTTP(S)"));
        bridge.send(Command::ConfigureQueue(2, 3));
        wait_update(&bridge, |update| matches!(update, Update::Queue(queue)
            if queue.settings.max_active == 2 && queue.settings.default_threads == 3)).await;
        close(bridge, dir).await;
    }

    #[tokio::test]
    async fn open_file_command_rejects_missing_and_incomplete_items_without_launching() {
        let (dir, engine) = fixture("open-incomplete");
        let id = engine.add(NewDownload {
            url: "https://example.test/not-fetched".into(),
            folder: dir.join("Downloads"), name: Some("fixture.txt".into()),
            headers: Default::default(), kind: rdm_core::DownloadKind::Http, start: false,
        }).await.unwrap();
        let bridge = spawn(dir.clone(), engine.clone(), settings(), Default::default());
        for (target, message) in [(id, "belum selesai"), (id + 1, "tidak ada")] {
            bridge.send(Command::OpenFile(target));
            wait_update(&bridge, |update| matches!(update,
                Update::FileOpenResult { id, result: Err(text) } if *id == target && text.contains(message)
            )).await;
        }
        assert_eq!(engine.item(id).await.unwrap().status, DownloadStatus::Paused);
        close(bridge, dir).await;
    }

    #[tokio::test]
    async fn completed_file_uses_current_engine_identity_and_rejects_invalid_destinations() {
        let (dir, engine) = fixture("open-authoritative");
        let folder = dir.join("Downloads");
        let name = "laporan-é-中文 fixture.txt";
        let id = engine.add(NewDownload {
            url: "https://example.test/not-fetched".into(), folder: folder.clone(),
            name: Some(name.into()), headers: Default::default(),
            kind: rdm_core::DownloadKind::Http, start: false,
        }).await.unwrap();
        let mut item = engine.item(id).await.unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        let expected = folder.join(&item.name);
        std::fs::write(&expected, b"harmless local fixture; never launched").unwrap();
        for status in [DownloadStatus::Paused, DownloadStatus::Queued, DownloadStatus::Downloading, DownloadStatus::Error, DownloadStatus::Completed] {
            item.status = status;
            engine.db().save_item(&item).unwrap();
            let current = DownloadEngine::new(dir.join("download_db"), Default::default()).unwrap();
            if status == DownloadStatus::Completed {
                assert_eq!(completed_file(&current, id).await.unwrap(), std::path::absolute(&expected).unwrap());
                current.remove(id, false).await.unwrap();
                assert!(completed_file(&current, id).await.unwrap_err().contains("tidak ada"));
                assert!(expected.is_file());
            } else {
                assert!(completed_file(&current, id).await.unwrap_err().contains("belum selesai"));
            }
        }
        for invalid in ["", ".", "..", "../fixture.txt", "nested/fixture.txt", "C:\\outside.txt"] {
            item.name = invalid.into();
            engine.db().save_item(&item).unwrap();
            let current = DownloadEngine::new(dir.join("download_db"), Default::default()).unwrap();
            assert!(completed_file(&current, id).await.unwrap_err().contains("tidak valid"), "{invalid}");
        }
        for target in ["missing.txt", "directory.txt"] {
            item.name = target.into();
            if target == "directory.txt" { std::fs::create_dir(folder.join(target)).unwrap(); }
            engine.db().save_item(&item).unwrap();
            let current = DownloadEngine::new(dir.join("download_db"), Default::default()).unwrap();
            assert!(completed_file(&current, id).await.unwrap_err().contains("bukan berkas"));
        }
        assert_eq!(std::fs::read(&expected).unwrap(), b"harmless local fixture; never launched");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn add_conflict_publishes_exact_engine_destination() {
        let (dir, engine) = fixture("conflict-path");
        let folder = dir.join("Downloads");
        std::fs::create_dir_all(&folder).unwrap();
        let target = folder.join("bad-name.bin");
        std::fs::write(&target, b"preserve").unwrap();
        let bridge = spawn(dir.clone(), engine.clone(), settings(), Default::default());
        bridge.send(Command::Add(NewDownload {
            url: "https://example.test/source".into(),
            folder,
            name: Some("bad:name.bin".into()),
            headers: Default::default(),
            kind: rdm_core::DownloadKind::Http,
            start: false,
        }));
        let update = wait_update(&bridge, |u| matches!(u, Update::Conflict { .. })).await;
        let Update::Conflict { request, path } = update else {
            unreachable!()
        };
        assert_eq!(path, target.display().to_string());
        assert_eq!(request.name.as_deref(), Some("bad:name.bin"));
        assert_eq!(std::fs::read(target).unwrap(), b"preserve");
        assert!(engine.items().await.is_empty());
        close(bridge, dir).await;
    }

    #[tokio::test]
    async fn connection_commands_publish_saved_rows_and_report_failed_writes() {
        let (dir, engine) = fixture("connections");
        let id = engine
            .add(NewDownload {
                url: "http://127.0.0.1:1/file".into(),
                folder: dir.join("Downloads"),
                name: Some("file.bin".into()),
                headers: Default::default(),
                kind: rdm_core::DownloadKind::Http,
                start: false,
            })
            .await
            .unwrap();
        let bridge = spawn(dir.clone(), engine.clone(), settings(), Default::default());
        bridge.send(Command::SetConnections(id, Some(3)));
        wait_update(&bridge, |update| {
            matches!(update, Update::Rows(rows)
            if rows.iter().any(|row| row.id == id && row.threads == Some(3)))
        })
        .await;
        assert_eq!(engine.db().load_item(id).unwrap().unwrap().threads, Some(3));
        let tmp = engine
            .db()
            .root()
            .join("list")
            .join(format!("{id}.json.tmp"));
        std::fs::create_dir(&tmp).unwrap();
        bridge.send(Command::SetConnections(id, Some(4)));
        wait_update(
            &bridge,
            |update| matches!(update, Update::Notice(text) if text.contains("Koneksi")),
        )
        .await;
        assert_eq!(engine.item(id).await.unwrap().threads, Some(3));
        assert_eq!(engine.db().load_item(id).unwrap().unwrap().threads, Some(3));
        std::fs::remove_dir(tmp).unwrap();
        bridge.send(Command::SetConnections(id, None));
        wait_update(&bridge, |update| {
            matches!(update, Update::Rows(rows)
            if rows.iter().any(|row| row.id == id && row.threads.is_none()))
        })
        .await;
        assert_eq!(engine.db().load_item(id).unwrap().unwrap().threads, None);
        close(bridge, dir).await;
    }

    #[tokio::test]
    async fn queue_commands_publish_persistent_errors_until_a_successful_repair() {
        let (dir, engine) = fixture("queue-error");
        engine.configure_queue(1, 1).await.unwrap();
        engine.pause_queue().await;
        let id = engine
            .add(NewDownload {
                url: "http://127.0.0.1:1/file".into(),
                folder: dir.join("Downloads"),
                name: Some("file.bin".into()),
                headers: Default::default(),
                kind: rdm_core::DownloadKind::Http,
                start: true,
            })
            .await
            .unwrap();
        let tmp = engine.db().root().join("queue.json.tmp");
        std::fs::create_dir(&tmp).unwrap();
        let bridge = spawn(dir.clone(), engine.clone(), settings(), Default::default());
        bridge.send(Command::StartQueue);
        let update = wait_update(
            &bridge,
            |update| matches!(update, Update::Queue(queue) if queue.last_error.is_some()),
        )
        .await;
        if let Update::Queue(queue) = update {
            assert!(!queue.running);
            assert!(queue.active.is_empty());
            assert_eq!(queue.settings.order, vec![id]);
        }
        bridge.send(Command::StartQueue);
        wait_update(
            &bridge,
            |update| matches!(update, Update::Notice(text) if text.contains("Mulai antrean")),
        )
        .await;
        std::fs::remove_dir(tmp).unwrap();
        bridge.send(Command::StartQueue);
        wait_update(&bridge, |update| {
            matches!(update, Update::Queue(queue)
            if queue.last_error.is_none() && queue.settings.order.is_empty())
        })
        .await;
        assert_eq!(engine.item(id).await.unwrap().status, DownloadStatus::Error);
        close(bridge, dir).await;
    }

    #[cfg(windows)]
    fn helper_bridge(
        helper: &crate::browser::process_tests::Fixture,
        dir: PathBuf,
        engine: DownloadEngine,
    ) -> Bridge {
        let install = helper.dir.clone();
        spawn_with_browser(dir, engine, settings(), Default::default(), move |operation| {
            let install = install.clone();
            async move { crate::browser::run_at(operation, &install, Duration::from_secs(30)).await }
        })
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn real_helper_does_not_block_engine_commands_or_allow_parallel_operations() {
        use crate::browser::{process_tests::Fixture, Operation, Outcome};

        let helper = Fixture::waiting("bridge-nonblocking");
        let (dir, engine) = fixture("browser-nonblocking");
        let bridge = helper_bridge(&helper, dir.clone(), engine.clone());
        bridge.send(Command::BrowserIntegration {
            request: 41,
            operation: Operation::Detect,
        });
        let process = helper.started().await;
        bridge.send(Command::BrowserIntegration {
            request: 42,
            operation: Operation::OpenStore(crate::browser::Browser::Brave),
        });
        let update = wait_update(&bridge, |update| {
            matches!(
                update,
                Update::BrowserIntegration {
                    request: 42,
                    result: Err(_)
                }
            )
        })
        .await;
        let Update::BrowserIntegration {
            result: Err(error), ..
        } = update
        else {
            unreachable!()
        };
        assert!(error.contains("masih berjalan"), "{error}");

        bridge.send(Command::ConfigureQueue(2, 3));
        wait_update(&bridge, |update| {
            matches!(update, Update::Queue(queue)
            if queue.settings.max_active == 2 && queue.settings.default_threads == 3)
        })
        .await;
        bridge.send(Command::Add(NewDownload {
            url: "http://127.0.0.1:1/file".into(),
            folder: dir.join("Downloads"),
            name: Some("while-helper-waits.bin".into()),
            headers: Default::default(),
            kind: rdm_core::DownloadKind::Http,
            start: false,
        }));
        wait_update(&bridge, |update| {
            matches!(update, Update::Rows(rows)
            if rows.iter().any(|row| row.name == "while-helper-waits.bin"))
        })
        .await;
        assert!(process.alive());
        assert_eq!(helper.starts(), 1);
        assert_eq!(engine.items().await.len(), 1);
        helper.release();
        wait_update(&bridge, |update| {
            matches!(
                update,
                Update::BrowserIntegration {
                    request: 41,
                    result: Ok(Outcome::Detected(_))
                }
            )
        })
        .await;
        process.stopped().await;
        bridge.send(Command::BrowserIntegration {
            request: 43,
            operation: Operation::Detect,
        });
        wait_update(&bridge, |update| {
            matches!(
                update,
                Update::BrowserIntegration {
                    request: 43,
                    result: Ok(Outcome::Detected(_))
                }
            )
        })
        .await;
        assert_eq!(helper.starts(), 2);
        close(bridge, dir).await;
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn command_rpc_and_channel_shutdown_cancel_the_real_helper_without_late_results() {
        use crate::browser::{process_tests::Fixture, Operation};

        for shutdown in ["command", "rpc", "channel"] {
            let helper = Fixture::waiting(shutdown);
            let (dir, engine) = fixture(shutdown);
            let mut bridge = Some(helper_bridge(&helper, dir.clone(), engine));
            bridge.as_ref().unwrap().send(Command::BrowserIntegration {
                request: 51,
                operation: Operation::Detect,
            });
            let process = helper.started().await;
            assert!(lock::read_port(&dir).unwrap().is_some());
            let background = bridge.as_mut().unwrap().background.take().unwrap();
            match shutdown {
                "command" => bridge.as_ref().unwrap().send(Command::ExitApp),
                "rpc" => {
                    let mut client = rpc::RpcClient::connect(&dir).await.unwrap();
                    assert_eq!(
                        client
                            .call("exit", serde_json::json!({}))
                            .await
                            .unwrap()
                            .unwrap(),
                        true
                    );
                }
                "channel" => {
                    bridge.take();
                }
                _ => unreachable!(),
            }
            process.stopped().await;
            tokio::time::timeout(
                Duration::from_secs(5),
                tokio::task::spawn_blocking(move || background.join()),
            )
            .await
            .expect("bridge shutdown waited for the helper timeout")
            .unwrap()
            .unwrap();
            assert!(
                lock::read_port(&dir).unwrap().is_none(),
                "{shutdown} left a stale RPC port"
            );
            if let Some(bridge) = bridge {
                assert!(bridge
                    .send_checked(Command::BrowserIntegration {
                        request: 52,
                        operation: Operation::Detect
                    })
                    .is_err());
                while let Some(update) = bridge.poll() {
                    assert!(
                        !matches!(update, Update::BrowserIntegration { .. }),
                        "{shutdown} published a late helper result"
                    );
                }
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}
