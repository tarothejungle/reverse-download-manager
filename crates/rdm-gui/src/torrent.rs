//! Isolated torrent worker. Startup reads records without opening network sessions.

use crate::language::tr;
use anyhow::{bail, Context, Result};
use rdm_torrent::{journal, ManagedTorrentHandle, TorrentBackend, TorrentStatsState};
use rdm_torrent::transfer::TransferPolicy;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::SystemTime};
use std::{path::{Path, PathBuf}, sync::{mpsc, Arc}, time::Duration};

pub enum Command {
    Inspect(String, bool),
    Add {
        folder: PathBuf,
        files: Vec<usize>,
        consent: bool,
        policy: TransferPolicy,
    },
    Start(u64, bool, Vec<std::net::SocketAddr>),
    Pause(u64),
    VerifyOffline(u64),
    OpenFile(u64, PathBuf),
    Configure { id: u64, policy: TransferPolicy, consent: bool },
    PrepareExit,
    Exit,
}

#[derive(Clone)]
pub struct FileRow {
    pub name: String,
    pub size: u64,
}
#[derive(Clone)]
pub struct PeerCounts {
    pub live: u32,
    pub connecting: u32,
    pub seen: u32,
    pub seeders: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Saved,
    Initializing,
    VerifyingOffline,
    OfflineIncomplete,
    Paused,
    Downloading,
    Seeding,
    Completed,
    Error,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Saved => tr("Tersimpan, belum terhubung", "Saved, offline"),
            Self::Initializing => tr("Memeriksa data", "Checking data"),
            Self::VerifyingOffline => tr("Memverifikasi offline", "Verifying offline"),
            Self::OfflineIncomplete => tr("Data belum lengkap", "Incomplete"),
            Self::Paused => tr("Dijeda", "Paused"),
            Self::Downloading => tr("Mengunduh", "Downloading"),
            Self::Seeding => "Seeding",
            Self::Completed => tr("Selesai", "Completed"),
            Self::Error => tr("Gagal", "Failed"),
        }
    }

    pub fn matches_filter(self, filter: usize) -> bool {
        match filter {
            1 => matches!(self, Self::Initializing | Self::VerifyingOffline | Self::Downloading | Self::Seeding),
            2 => matches!(self, Self::Saved | Self::Paused | Self::OfflineIncomplete),
            3 => matches!(self, Self::Completed | Self::Seeding),
            4 => self == Self::Error,
            // The Torrent category lists every torrent, whatever its state.
            5 => true,
            _ => true,
        }
    }
}
#[derive(Clone)]
pub struct Row {
    pub uploaded: u64,
    pub download_speed: String,
    pub download_bps: f64,
    pub upload_speed: String,
    pub id: u64,
    pub name: String,
    pub folder: PathBuf,
    pub status: Status,
    pub state: String,
    pub progress: u64,
    pub total: u64,
    pub peers: Option<PeerCounts>,
    pub policy: TransferPolicy,
    pub editable: bool,
    pub can_pause: bool,
    pub completed_files: Arc<[PathBuf]>,
}

impl Row {
    pub fn matches_filter(&self, filter: usize, query: &str) -> bool {
        self.status.matches_filter(filter) && self.name.to_lowercase().contains(&query.to_lowercase())
    }

    pub fn percent(&self) -> Option<f32> {
        if matches!(self.status, Status::Saved | Status::Initializing | Status::VerifyingOffline | Status::Error) || self.total == 0 {
            return None;
        }
        Some(100.0 * self.progress.min(self.total) as f32 / self.total as f32)
    }
}
pub enum Update {
    Metadata(Vec<FileRow>),
    Rows(Vec<Row>),
    Error(String),
    Added,
    Applied,
    Configured(u64, TransferPolicy),
    ExitReady,
    ExitFailed(String),
}

pub struct Worker {
    pub commands: tokio::sync::mpsc::UnboundedSender<Command>,
    pub updates: mpsc::Receiver<Update>,
    thread: Option<std::thread::JoinHandle<()>>,
    stop: tokio_util::sync::CancellationToken,
    cancellable: std::sync::Arc<std::sync::Mutex<tokio_util::sync::CancellationToken>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: u32,
    folder: PathBuf,
}
struct Job {
    id: u64,
    record: Record,
    directory: PathBuf,
    backend: Option<TorrentBackend>,
    handle: Option<ManagedTorrentHandle>,
    error: Option<String>,
    policy: TransferPolicy,
    uploaded: u64,
    peers: Vec<std::net::SocketAddr>,
    summary: Option<rdm_torrent::resume::DisplaySummary>,
    released: Option<Released>,
}

struct Released {
    progress: u64,
    completed_files: Option<Arc<[PathBuf]>>,
    offline_modified: Option<BTreeMap<PathBuf, SystemTime>>,
}

impl Job {
    async fn save_and_release(&mut self) -> Result<()> {
        let Some((backend, handle)) = self.backend.as_ref().zip(self.handle.as_ref()) else {
            return Ok(());
        };
        let checkpoint = backend.capture_checkpoint(handle).await?;
        let stats = backend.stats(handle)?;
        let completed_files = if stats.finished {
            Some(checkpoint.selected_payload_paths()?.into())
        } else {
            None
        };
        journal::publish(&self.directory, &checkpoint)?;
        backend.stop().await;
        self.handle = None;
        self.backend = None;
        self.peers.clear();
        self.uploaded = stats.uploaded_bytes;
        self.released = Some(Released { progress: stats.progress_bytes, completed_files, offline_modified: None });
        self.error = None;
        Ok(())
    }

    fn with_completed_file(&self, relative: &Path, open: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
        let released = self.released.as_ref().context(tr("File torrent belum selesai diverifikasi dan dilepas", "Torrent files are still being verified or released"))?;
        if self.backend.is_some() || self.handle.is_some()
            || !released.completed_files.as_ref().is_some_and(|files| files.iter().any(|path| path == relative))
        {
            bail!(tr("File torrent belum selesai diverifikasi dan dilepas, atau tidak termasuk pilihan unduhan", "File still being verified or released, or outside the download selection"));
        }
        let (checkpoint, _) = current_checkpoint(&self.directory)?;
        checkpoint.with_verified_payload_file(&self.record.folder, relative, |path| {
            if let Some(expected) = released.offline_modified.as_ref().and_then(|files| files.get(relative)) {
                if std::fs::metadata(path)?.modified()? != *expected {
                    bail!(tr("File berubah setelah verifikasi offline. Verifikasi ulang sebelum membuka file", "File changed after offline verification. Verify it again before opening"));
                }
            }
            open(path)
        })
    }
}

impl Worker {
    #[cfg(test)]
    pub fn test_channel() -> (Self, tokio::sync::mpsc::UnboundedReceiver<Command>, mpsc::Sender<Update>) {
        let (commands, receiver) = tokio::sync::mpsc::unbounded_channel();
        let (sender, updates) = mpsc::channel();
        (Self { commands, updates, thread: None, stop: Default::default(), cancellable: Default::default() }, receiver, sender)
    }

    pub fn spawn(root: PathBuf) -> Self {
        let (commands, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let (sender, updates) = mpsc::channel();
        let stop = tokio_util::sync::CancellationToken::new();
        let worker_stop = stop.clone();
        let cancellable = std::sync::Arc::new(std::sync::Mutex::new(stop.child_token()));
        let worker_cancellable = cancellable.clone();
        let thread = std::thread::spawn(move || {
            let runtime = match tokio::runtime::Runtime::new() {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = sender.send(Update::Error(error.to_string()));
                    return;
                }
            };
            runtime.block_on(async move {
                let mut jobs = Vec::new();
                if let Err(error) = load_jobs(&root, &mut jobs) { let _ = sender.send(Update::Error(tr_format!("Daftar torrent gagal dibaca: {error}", "Could not read the torrent list: {error}"))); }
                let mut pending = None;
                let mut exit_prepared = false;
                let mut tick = tokio::time::interval(Duration::from_millis(400));
                loop {
                    tokio::select! {
                        biased;
                        _ = worker_stop.cancelled() => break,
                        _ = tick.tick() => {
                            release_completed(&mut jobs).await;
                            let _ = sender.send(Update::Rows(rows(&jobs)));
                        },
                        command = receiver.recv() => {
                            let Some(command) = command else { break };
                            if matches!(command, Command::Exit) { break }
                            if matches!(command, Command::PrepareExit) {
                                let result = prepare_exit(&jobs).await;
                                exit_prepared = result.is_ok();
                                let _ = sender.send(match result {
                                    Ok(()) => Update::ExitReady,
                                    Err(error) => Update::ExitFailed(format!("{error:#}")),
                                });
                                continue;
                            }
                            let operation_stop = if matches!(command, Command::Inspect(..) | Command::VerifyOffline(_)) {
                                worker_cancellable.lock().unwrap().clone()
                            } else { worker_stop.clone() };
                            let result = apply(command, &root, &mut jobs, &mut pending, &sender, &operation_stop).await;
                            // Release UI command admission only after the matching current-state snapshot.
                            let _ = sender.send(Update::Rows(rows(&jobs)));
                            match result {
                                Err(error) => { let _ = sender.send(Update::Error(format!("{error:#}"))); }
                                Ok(()) => { let _ = sender.send(Update::Applied); }
                            }
                        }
                    }
                }
                for job in &mut jobs {
                    if exit_prepared { break; }
                    if let Some(backend) = &job.backend {
                        if let Err(error) = backend.shutdown().await {
                            // Initial checkpoint stays recoverable even if the final update fails.
                            eprintln!("rdm-torrent: checkpoint shutdown gagal: {error}");
                            backend.stop().await;
                        }
                    }
                }
            });
        });
        Self {
            commands,
            updates,
            thread: Some(thread),
            stop,
            cancellable,
        }
    }

    pub fn begin_cancellable(&self) {
        *self.cancellable.lock().unwrap() = self.stop.child_token();
    }

    pub fn cancel_operation(&self) {
        self.cancellable.lock().unwrap().cancel();
    }
}

async fn prepare_exit(jobs: &[Job]) -> Result<()> {
    // Save every job before stopping any session, so a failed save can be retried.
    for job in jobs {
        if let (Some(backend), Some(handle)) = (&job.backend, &job.handle) {
            backend.save_checkpoint(handle, &job.directory).await
                .with_context(|| tr_format!("Checkpoint torrent {} gagal", "Could not save checkpoint for torrent {}", job.id))?;
        }
    }
    for job in jobs {
        if let Some(backend) = &job.backend { backend.stop().await; }
    }
    Ok(())
}

async fn release_completed(jobs: &mut [Job]) {
    for job in jobs {
        let Some((backend, handle)) = job.backend.as_ref().zip(job.handle.as_ref()) else { continue };
        if job.policy.seed_after_complete { continue; }
        let Ok(stats) = backend.stats(handle) else { continue };
        if !stats.finished || !matches!(stats.state, TorrentStatsState::Paused) { continue; }
        if let Err(error) = job.save_and_release().await {
            job.error = Some(tr_format!("Checkpoint selesai gagal: {error:#}", "Could not save completion checkpoint: {error:#}"));
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.cancel();
        let _ = self.commands.send(Command::Exit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn load_jobs(root: &std::path::Path, jobs: &mut Vec<Job>) -> Result<()> {
    if !root.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let Some(id) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u64>().ok())
        else {
            continue;
        };
        if jobs.len() >= 64 {
            bail!(tr("Batas 64 torrent tercapai", "Limit of 64 torrents reached"))
        }
        let path = entry.path().join("record.json");
        let record = (|| -> Result<Record> {
            use std::io::Read;
            let mut bytes = Vec::new();
            std::fs::File::open(&path)?
                .take(32769)
                .read_to_end(&mut bytes)?;
            if bytes.len() > 32768 {
                bail!(tr("Catatan folder terlalu besar", "Folder record too large"))
            }
            let record: Record = serde_json::from_slice(&bytes)?;
            if record.version != 1 || !record.folder.is_absolute() {
                bail!(tr("Catatan folder tidak valid", "Invalid folder record"))
            }
            Ok(record)
        })();
        match record {
            Ok(record) => {
                let (policy, uploaded, summary, error) = match current_checkpoint(&entry.path()) {
                    Ok((checkpoint, summary)) => (checkpoint.transfer_policy(), checkpoint.uploaded_bytes(), Some(summary), None),
                    Err(error) => (TransferPolicy::default(), 0, None, Some(format!("{error:#}"))),
                };
                jobs.push(Job {
                    id, record, directory: entry.path(), backend: None, handle: None,
                    policy, uploaded, error, summary, peers: Vec::new(), released: None,
                });
            }
            Err(error) => eprintln!("rdm-torrent: catatan {id} ditolak: {error}"),
        }
    }
    Ok(())
}

fn current_checkpoint(directory: &std::path::Path) -> Result<(rdm_torrent::resume::TorrentCheckpoint, rdm_torrent::resume::DisplaySummary)> {
    let (_, checkpoint, rejected) = journal::recover(directory)?;
    if !rejected.is_empty() {
        bail!(tr("Checkpoint terbaru rusak; pemulihan generasi lama memerlukan pemeriksaan manual", "Latest checkpoint damaged. Check earlier versions manually before restoring"));
    }
    // Policy-only publication must not turn invalid metainfo or selection into a saved row.
    let summary = checkpoint.display_summary().context(tr("Metainfo atau seleksi checkpoint tidak valid", "Invalid checkpoint metadata or selection"))?;
    Ok((checkpoint, summary))
}

fn rows(jobs: &[Job]) -> Vec<Row> {
    jobs.iter()
        .map(|job| {
            let stats = job.backend.as_ref().zip(job.handle.as_ref())
                .and_then(|(backend, handle)| backend.stats(handle).ok());
            let status = if job.error.is_some() || stats.as_ref().is_some_and(|stats| stats.error.is_some()) {
                Status::Error
            } else {
                stats.as_ref().map_or_else(|| match &job.released {
                    Some(released) if released.completed_files.is_some() => Status::Completed,
                    Some(released) if released.offline_modified.is_some() => Status::OfflineIncomplete,
                    Some(_) => Status::Paused,
                    None => Status::Saved,
                }, |stats| match stats.state {
                    TorrentStatsState::Error => Status::Error,
                    TorrentStatsState::Initializing { .. } => Status::Initializing,
                    TorrentStatsState::Live if stats.finished && job.policy.seed_after_complete => Status::Seeding,
                    TorrentStatsState::Live | TorrentStatsState::Paused if stats.finished => Status::Initializing,
                    TorrentStatsState::Live => Status::Downloading,
                    TorrentStatsState::Paused => Status::Paused,
                })
            };
            Row {
                id: job.id,
                name: job.summary.as_ref().and_then(|summary| summary.name.clone()).unwrap_or_else(|| format!("Torrent {}", job.id)),
                folder: job.record.folder.clone(),
                status,
                state: job
                    .error
                    .clone()
                    .or_else(|| stats.as_ref().and_then(|stats| stats.error.clone()))
                    .unwrap_or_else(|| {
                        stats
                            .as_ref()
                            .map(|stats| if status == Status::Seeding {
                                "Seeding".into()
                            } else if stats.finished && !job.policy.seed_after_complete {
                                "Menyiapkan file selesai".into()
                            } else if stats.finished && stats.live.is_some() {
                                tr("Selesai, menunggu Pause", "Completed, waiting for pause").into()
                            } else { format!("{:?}", stats.state) })
                            .unwrap_or_else(|| status.label().into())
                    }),
                progress: stats.as_ref().map_or_else(|| job.released.as_ref().map_or(0, |released| released.progress), |stats| stats.progress_bytes),
                total: stats.as_ref().map_or_else(|| job.summary.as_ref().map_or(0, |summary| summary.selected_bytes), |stats| stats.total_bytes),
                uploaded: stats.as_ref().map_or(job.uploaded, |stats| stats.uploaded_bytes),
                download_speed: stats
                    .as_ref()
                    .and_then(|stats| stats.live.as_ref())
                    .map_or_else(|| "0 B/s".into(), |live| live.download_speed.to_string()),
                download_bps: stats
                    .as_ref()
                    .and_then(|stats| stats.live.as_ref())
                    .map_or(0.0, |live| live.download_speed.mbps * 1024.0 * 1024.0),
                upload_speed: stats
                    .as_ref()
                    .and_then(|stats| stats.live.as_ref())
                    .map_or_else(|| "0 B/s".into(), |live| live.upload_speed.to_string()),
                peers: stats.as_ref().and_then(|stats| stats.live.as_ref()).map(|live| {
                    let peers = &live.snapshot.peer_stats;
                    PeerCounts { live: peers.live, connecting: peers.connecting, seen: peers.seen, seeders: peers.live_seeders }
                }),
                policy: job.policy,
                editable: stats.as_ref().is_none_or(|stats| matches!(stats.state, TorrentStatsState::Paused)),
                can_pause: job.handle.is_some(),
                completed_files: job.released.as_ref().filter(|_| status == Status::Completed)
                    .and_then(|released| released.completed_files.clone()).unwrap_or_default(),
            }
        })
        .collect()
}

async fn apply(
    command: Command,
    root: &std::path::Path,
    jobs: &mut Vec<Job>,
    pending: &mut Option<Vec<u8>>,
    sender: &mpsc::Sender<Update>,
    stop: &tokio_util::sync::CancellationToken,
) -> Result<()> {
    match command {
        Command::Inspect(source, consent) => {
            *pending = None;
            if !consent {
                bail!(tr("Persetujuan diperlukan sebelum inspeksi torrent", "Grant permission before checking a torrent"))
            }
            let backend = TorrentBackend::open(root.to_owned(), true).await?;
            let inspection = async {
                let metadata = if source.starts_with("magnet:") {
                    backend.inspect_magnet(&source, true).await?
                } else if source.starts_with("https://") {
                    backend.inspect_url(&source, true).await?
                } else {
                    use std::io::Read;
                    let mut bytes = Vec::new();
                    std::fs::File::open(source.trim())?
                        .take(rdm_torrent::source::MAX_METADATA_BYTES as u64 + 1)
                        .read_to_end(&mut bytes)?;
                    backend.inspect(bytes).await?
                };
                let files = metadata
                    .info
                    .iter_file_details()
                    .map(|file| FileRow {
                        name: file
                            .filename
                            .iter_components()
                            .map(|part| part.to_string())
                            .collect::<Vec<_>>()
                            .join("/"),
                        size: file.len,
                    })
                    .collect();
                *pending = Some(metadata.torrent_bytes.to_vec());
                let _ = sender.send(Update::Metadata(files));
                Ok(())
            };
            let result = tokio::select! {
                biased;
                _ = stop.cancelled() => Err(anyhow::anyhow!(tr("Inspeksi torrent dibatalkan", "Torrent check canceled"))),
                result = inspection => result,
            };
            backend.stop().await;
            result
        }
        Command::Add {
            folder,
            files,
            consent,
            policy,
        } => {
            if !consent {
                bail!(tr("Persetujuan jaringan torrent diperlukan", "BitTorrent network permission required"))
            }
            policy.validate()?;
            if jobs.len() >= 64 {
                bail!(tr("Batas 64 torrent tercapai", "Limit of 64 torrents reached"))
            }
            let bytes = pending
                .as_ref()
                .context(tr("Periksa sumber torrent terlebih dahulu", "Check the torrent source first"))?
                .clone();
            std::fs::create_dir_all(root)?;
            let maximum = std::fs::read_dir(root)?
                .filter_map(|entry| entry.ok())
                .filter_map(|entry| {
                    entry
                        .file_name()
                        .to_str()
                        .and_then(|name| name.parse::<u64>().ok())
                })
                .max()
                .unwrap_or(0);
            let id = maximum.checked_add(1).context(tr("ID torrent habis", "No more torrent IDs available"))?;
            let directory = root.join(id.to_string());
            std::fs::create_dir(&directory)?;
            let backend = TorrentBackend::open(folder.clone(), true).await?;
            let result = async {
                let handle = backend.add_with_policy(bytes, folder.clone(), files, policy).await?;
                handle.wait_until_initialized().await?;
                backend.set_checkpoint_directory(&handle, directory.clone())?;
                backend.save_checkpoint(&handle, &directory).await?;
                let record = Record { version: 1, folder };
                use std::io::Write;
                let mut file = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(directory.join("record.json"))?;
                file.write_all(&serde_json::to_vec(&record)?)?;
                file.sync_all()?;
                Ok((handle, record))
            }
            .await;
            match result {
                Ok((handle, record)) => {
                    let summary = Some(rdm_torrent::resume::DisplaySummary {
                        name: handle.name(), selected_bytes: handle.stats().total_bytes,
                    });
                    jobs.push(Job {
                        id,
                        record,
                        directory,
                        backend: Some(backend),
                        handle: Some(handle),
                        error: None,
                        policy,
                        uploaded: 0,
                        peers: Vec::new(),
                        summary,
                        released: None,
                    });
                    *pending = None;
                    let _ = sender.send(Update::Added);
                    Ok(())
                }
                Err(error) => {
                    backend.stop().await;
                    Err(error)
                }
            }
        }
        Command::Start(id, consent, peers) => {
            if !consent {
                bail!(tr("Setujui koneksi peer sebelum melanjutkan", "Allow peer connections before resuming"))
            }
            rdm_torrent::validate_peers(&peers)?;
            let index = jobs
                .iter()
                .position(|job| job.id == id)
                .context(tr("Torrent tidak ditemukan", "Torrent missing"))?;
            let job = &mut jobs[index];
            if job.backend.is_some() && !peers.is_empty() && peers != job.peers {
                let backend = job.backend.as_ref().unwrap();
                let handle = job.handle.as_ref().context(tr("Handle torrent tidak tersedia", "Torrent handle unavailable"))?;
                if !matches!(handle.stats().state, TorrentStatsState::Paused) {
                    bail!(tr("Torrent harus paused sebelum Start dengan peer baru", "Pause the torrent before starting with new peers"));
                }
                // 9.1.0 exposes no peer setter: publish before releasing the retained session.
                let checkpoint = backend.capture_checkpoint(handle).await?;
                journal::publish(&job.directory, &checkpoint)?;
                backend.stop().await;
                job.handle = None;
                job.backend = None;
                job.uploaded = checkpoint.uploaded_bytes();
                job.peers.clear();
            }
            if job.backend.is_none() {
                let (checkpoint, _) = current_checkpoint(&job.directory)?;
                let mut verifying = rows(jobs);
                verifying[index].status = Status::Initializing;
                verifying[index].state = Status::Initializing.label().into();
                verifying[index].completed_files = Default::default();
                let _ = sender.send(Update::Rows(verifying));
                let job = &mut jobs[index];
                let policy = checkpoint.transfer_policy();
                let backend = TorrentBackend::open(job.record.folder.clone(), true).await?;
                let handle = match backend
                    .restore_with_peers_paused(checkpoint, job.record.folder.clone(), peers.clone(), true)
                    .await
                {
                    Ok(handle) => handle,
                    Err(error) => {
                        backend.stop().await;
                        return Err(error);
                    }
                };
                if let Err(error) = backend.set_checkpoint_directory(&handle, job.directory.clone())
                {
                    backend.stop().await;
                    return Err(error);
                }
                job.backend = Some(backend);
                job.handle = Some(handle);
                job.policy = policy;
                job.peers = peers;
            }
            let job = &mut jobs[index];
            job.backend
                .as_ref()
                .unwrap()
                .start_with_seeding_consent(job.handle.as_ref().unwrap(), consent)
                .await?;
            job.released = None;
            job.error = None;
            Ok(())
        }
        Command::Pause(id) => {
            let job = jobs
                .iter_mut()
                .find(|job| job.id == id)
                .context(tr("Torrent tidak ditemukan", "Torrent missing"))?;
            job.save_and_release().await
        }
        Command::VerifyOffline(id) => {
            let index = jobs.iter().position(|job| job.id == id).context(tr("Torrent tidak ditemukan", "Torrent missing"))?;
            let job = &mut jobs[index];
            if job.backend.is_some() || job.handle.is_some() {
                bail!(tr("Pause dan simpan dahulu sebelum memverifikasi offline", "Pause and save before verifying offline"));
            }
            job.released = None;
            job.error = None;
            let directory = job.directory.clone();
            let folder = job.record.folder.clone();
            let mut verifying = rows(jobs);
            verifying[index].status = Status::VerifyingOffline;
            verifying[index].state = Status::VerifyingOffline.label().into();
            let _ = sender.send(Update::Rows(verifying));
            let cancel = stop.clone();
            let result = tokio::task::spawn_blocking(move || {
                if cancel.is_cancelled() {
                    return Ok(None);
                }
                let (checkpoint, _) = current_checkpoint(&directory)?;
                checkpoint.verify_offline(&folder, || cancel.is_cancelled())
            }).await.context(tr("Worker verifikasi offline berhenti", "Offline verification stopped"))?;
            let job = &mut jobs[index];
            if !stop.is_cancelled() {
                match result {
                    Ok(Some(verified)) => {
                        let completed_files = verified.completed_files.as_ref().map(|files| {
                            files.iter().map(|(path, _)| path.clone()).collect::<Arc<_>>()
                        });
                        job.released = Some(Released {
                            progress: verified.verified_bytes,
                            completed_files,
                            offline_modified: Some(verified.completed_files.into_iter().flatten().collect()),
                        });
                    }
                    Ok(None) => {}
                    Err(error) => {
                        job.error = Some(format!("{error:#}"));
                        return Err(error);
                    }
                }
            }
            Ok(())
        }
        Command::OpenFile(id, relative) => {
            let job = jobs.iter().find(|job| job.id == id).context(tr("Torrent tidak ditemukan", "Torrent missing"))?;
            job.with_completed_file(&relative, |path| crate::bridge::open_file(path).map_err(anyhow::Error::msg))
        }
        Command::Configure { id, policy, consent } => {
            policy.validate()?;
            if policy.seed_after_complete && !consent {
                bail!(tr("Setujui koneksi BitTorrent sebelum mengaktifkan seeding", "Allow BitTorrent connections before enabling seeding"));
            }
            let job = jobs.iter_mut().find(|job| job.id == id).context(tr("Torrent tidak ditemukan", "Torrent missing"))?;
            let checkpoint = if let (Some(backend), Some(handle)) = (&job.backend, &job.handle) {
                if !matches!(handle.stats().state, TorrentStatsState::Paused) {
                    bail!(tr("Pause dan simpan terlebih dahulu sebelum mengubah pengaturan torrent", "Pause and save before changing torrent settings"));
                }
                backend.capture_checkpoint(handle).await?
            } else {
                current_checkpoint(&job.directory)?.0
            };
            let checkpoint = checkpoint.with_transfer_policy(policy)?;
            journal::publish(&job.directory, &checkpoint)?;
            if let Some(backend) = &job.backend {
                backend.stop().await;
            }
            job.handle = None;
            job.backend = None;
            job.peers.clear();
            job.policy = policy;
            job.uploaded = checkpoint.uploaded_bytes();
            job.error = None;
            let _ = sender.send(Update::Configured(id, policy));
            Ok(())
        }
        Command::Exit | Command::PrepareExit => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> PathBuf {
        // The clock alone can repeat across parallel tests.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "rdm-torrent-worker-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        path
    }

    struct PolicyFixture {
        root: PathBuf,
        records: PathBuf,
        payload: PathBuf,
        jobs: Vec<Job>,
        pending: Option<Vec<u8>>,
        sender: mpsc::Sender<Update>,
        receiver: mpsc::Receiver<Update>,
        stop: tokio_util::sync::CancellationToken,
    }

    impl PolicyFixture {
        async fn new(policy: TransferPolicy) -> Result<Self> {
            Self::with_piece_hash(policy, b"00000000000000000000").await
        }

        async fn with_piece_hash(policy: TransferPolicy, hash: &[u8; 20]) -> Result<Self> {
            let root = fixture();
            let records = root.join("records");
            let payload = root.join("payload");
            std::fs::create_dir(&payload)?;
            let (sender, receiver) = mpsc::channel();
            let mut metadata = b"d4:infod6:lengthi1e4:name11:fixture.bin12:piece lengthi16384e6:pieces20:".to_vec();
            metadata.extend_from_slice(hash);
            metadata.extend_from_slice(b"ee");
            let mut fixture = Self {
                root, records, payload, jobs: Vec::new(),
                pending: Some(metadata),
                sender, receiver, stop: Default::default(),
            };
            fixture.apply(Command::Add {
                folder: fixture.payload.clone(), files: vec![0], consent: true, policy,
            }).await?;
            assert!(matches!(fixture.receiver.try_recv()?, Update::Added));
            Ok(fixture)
        }

        async fn apply(&mut self, command: Command) -> Result<()> {
            apply(command, &self.records, &mut self.jobs, &mut self.pending, &self.sender, &self.stop).await
        }

        fn checkpoint(&self) -> Result<(u64, rdm_torrent::resume::TorrentCheckpoint)> {
            let (generation, checkpoint, rejected) = journal::recover(&self.records.join("1"))?;
            assert!(rejected.is_empty());
            Ok((generation, checkpoint))
        }

        async fn cleanup(mut self) -> Result<()> {
            for job in &self.jobs {
                if let Some(backend) = &job.backend { backend.stop().await; }
            }
            self.jobs.clear();
            std::fs::remove_dir_all(self.root)?;
            Ok(())
        }
    }

    fn capped_policy(seed: bool) -> TransferPolicy {
        TransferPolicy {
            seed_after_complete: seed,
            download_bps: std::num::NonZeroU32::new(32768),
            upload_bps: std::num::NonZeroU32::new(65536),
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn pause_releases_payload_for_read_write() -> Result<()> {
        let mut fixture = PolicyFixture::new(TransferPolicy::default()).await?;
        fixture.apply(Command::Pause(1)).await?;
        std::fs::OpenOptions::new().read(true).write(true)
            .open(fixture.payload.join("fixture.bin"))
            .context("Paused torrent retains an exclusive write handle")?;
        assert_eq!(rows(&fixture.jobs)[0].status, Status::Paused);
        assert!(fixture.apply(Command::Start(1, false, Vec::new())).await.is_err());
        std::fs::write(fixture.payload.join("fixture.bin"), [0x42])?;
        fixture.apply(Command::Start(1, true, Vec::new())).await?;
        let row = &rows(&fixture.jobs)[0];
        assert_ne!(row.status, Status::Completed, "Externally modified data must be rechecked");
        fixture.cleanup().await
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn only_verified_released_files_can_open_before_and_after_seeding() -> Result<()> {
        let hash = b"\x86\xf7\xe4\x37\xfa\xa5\xa7\xfc\xe1\x5d\x1d\xdc\xb9\xea\xea\xea\x37\x76\x67\xb8"; // SHA-1 of 'a'.
        for seed in [false, true] {
            let mut fixture = PolicyFixture::with_piece_hash(capped_policy(seed), hash).await?;
            let relative = Path::new("fixture.bin");
            let path = fixture.payload.join(relative);
            let check_open = |job: &Job| job.with_completed_file(relative, |opened| {
                assert_eq!(opened, path);
                assert_eq!(std::fs::read(opened)?, b"a");
                Ok(())
            });
            let result: Result<()> = async {
                assert!(check_open(&fixture.jobs[0]).is_err());
                fixture.apply(Command::Pause(1)).await?;
                assert!(check_open(&fixture.jobs[0]).is_err());
                std::fs::write(&path, b"a")?;
                fixture.apply(Command::Start(1, true, Vec::new())).await?;
                assert!(matches!(fixture.receiver.try_recv()?, Update::Rows(rows) if rows[0].status == Status::Initializing && rows[0].percent().is_none()));
                let expected = if seed { Status::Seeding } else { Status::Completed };
                tokio::time::timeout(Duration::from_secs(5), async {
                    loop {
                        release_completed(&mut fixture.jobs).await;
                        if rows(&fixture.jobs)[0].status == expected { break; }
                        tokio::time::sleep(Duration::from_millis(25)).await;
                    }
                }).await?;
                if seed {
                    assert!(check_open(&fixture.jobs[0]).is_err());
                    assert!(rows(&fixture.jobs)[0].can_pause);
                    fixture.apply(Command::Pause(1)).await?;
                    assert_eq!(rows(&fixture.jobs)[0].status, Status::Completed);
                }
                assert!(!rows(&fixture.jobs)[0].can_pause);
                assert_eq!(rows(&fixture.jobs)[0].completed_files.as_ref(), [relative.to_owned()]);
                std::fs::OpenOptions::new().read(true).write(true).open(&path)?;
                check_open(&fixture.jobs[0])?;
                assert!(fixture.jobs[0].with_completed_file(Path::new("not-selected.bin"), |_| unreachable!()).is_err());
                fixture.jobs.clear();
                load_jobs(&fixture.records, &mut fixture.jobs)?;
                assert_eq!(rows(&fixture.jobs)[0].status, Status::Saved);
                assert!(check_open(&fixture.jobs[0]).is_err());
                fixture.apply(Command::VerifyOffline(1)).await?;
                let row = &rows(&fixture.jobs)[0];
                assert_eq!(row.status, Status::Completed);
                assert!(row.peers.is_none());
                check_open(&fixture.jobs[0])?;
                let payload = std::fs::OpenOptions::new().write(true).open(&path)?;
                payload.set_modified(payload.metadata()?.modified()? - Duration::from_secs(60))?;
                drop(payload);
                assert!(check_open(&fixture.jobs[0]).unwrap_err().to_string().contains("File berubah"));
                fixture.stop.cancel();
                fixture.apply(Command::VerifyOffline(1)).await?;
                assert_eq!(rows(&fixture.jobs)[0].status, Status::Saved);
                assert!(check_open(&fixture.jobs[0]).is_err());
                Ok(())
            }.await;
            fixture.cleanup().await?;
            result?;
        }
        Ok(())
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn moved_or_locked_payload_can_be_recovered_after_restart() -> Result<()> {
        use std::{fs, os::windows::fs::OpenOptionsExt};

        let hash = b"\x86\xf7\xe4\x37\xfa\xa5\xa7\xfc\xe1\x5d\x1d\xdc\xb9\xea\xea\xea\x37\x76\x67\xb8"; // SHA-1 of 'a'.
        let mut fixture = PolicyFixture::with_piece_hash(TransferPolicy::default(), hash).await?;
        let relative = Path::new("fixture.bin");
        let path = fixture.payload.join(relative);
        let moved = fixture.payload.join("moved.bin");
        let result: Result<()> = async {
            fixture.apply(Command::Pause(1)).await?;
            let generation = fixture.checkpoint()?.0;
            fs::write(&path, b"a")?;
            fs::rename(&path, &moved)?;
            fixture.jobs.clear();
            load_jobs(&fixture.records, &mut fixture.jobs)?;
            assert_eq!(rows(&fixture.jobs)[0].status, Status::Saved);
            assert!(fixture.apply(Command::Start(1, false, Vec::new())).await.is_err());
            assert!(fixture.apply(Command::VerifyOffline(1)).await.is_err());
            assert_eq!(rows(&fixture.jobs)[0].status, Status::Error);
            assert!(!path.exists());

            fs::write(&path, b"b")?;
            assert!(fixture.apply(Command::Start(1, true, Vec::new())).await.is_err());
            assert_eq!(fs::read(&path)?, b"b");
            assert_eq!(fs::read(&moved)?, b"a");
            fs::remove_file(&path)?;
            fs::rename(&moved, &path)?;

            let lock = fs::OpenOptions::new().read(true).share_mode(0).open(&path)?;
            assert!(fixture.apply(Command::VerifyOffline(1)).await.is_err());
            assert!(fixture.apply(Command::Start(1, true, Vec::new())).await.is_err());
            assert!(fixture.jobs[0].backend.is_none() && fixture.jobs[0].handle.is_none());
            assert!(rows(&fixture.jobs)[0].completed_files.is_empty());
            drop(lock);

            fixture.apply(Command::VerifyOffline(1)).await?;
            let row = &rows(&fixture.jobs)[0];
            assert_eq!(row.status, Status::Completed);
            assert!(row.peers.is_none());
            assert_eq!(fixture.checkpoint()?.0, generation);
            fixture.jobs[0].with_completed_file(relative, |opened| {
                assert_eq!(opened, path);
                assert_eq!(fs::read(opened)?, b"a");
                Ok(())
            })?;
            assert!(fixture.apply(Command::Start(1, false, Vec::new())).await.is_err());
            fixture.apply(Command::Start(1, true, Vec::new())).await?;
            fixture.apply(Command::Pause(1)).await?;
            assert_eq!(fixture.checkpoint()?.0, generation + 1);
            assert_eq!(fs::read(&path)?, b"a");
            Ok(())
        }.await;
        fixture.cleanup().await?;
        result
    }

    struct OfflineFixture {
        root: PathBuf,
        records: PathBuf,
        payload: PathBuf,
    }

    impl OfflineFixture {
        fn new(tracker: &str) -> Result<Self> {
            let root = fixture();
            let fixture = Self { records: root.join("records"), payload: root.join("payload"), root };
            let directory = fixture.records.join("1");
            std::fs::create_dir_all(&directory)?;
            let name = "Arsip-é-中文";
            let mut metadata = format!("d8:announce{}:{tracker}4:infod5:filesl", tracker.len()).into_bytes();
            let lengths = [7, 11, 13];
            for (index, length) in lengths.iter().enumerate() {
                let path = format!("file-{index}.bin");
                metadata.extend_from_slice(format!("d6:lengthi{length}e4:pathl{}:{path}ee", path.len()).as_bytes());
            }
            metadata.extend_from_slice(format!("e4:name{}:{name}12:piece lengthi16384e6:pieces20:00000000000000000000ee", name.len()).as_bytes());
            // These identities are never consulted during a metainfo-only startup.
            let files: Vec<_> = lengths.iter().enumerate().map(|(index, length)| serde_json::json!({
                "path": format!("file-{index}.bin"), "length": length,
                "identity": { "volume": 0, "index": index, "created": 0 },
            })).collect();
            let checkpoint: rdm_torrent::resume::TorrentCheckpoint = serde_json::from_value(serde_json::json!({
                "version": 1, "metadata": metadata, "selected": [2, 0],
                "receipt": { "version": 1, "files": files },
                "policy": capped_policy(true), "uploaded_bytes": 98304,
            }))?;
            assert_eq!(journal::publish(&directory, &checkpoint)?, 1);
            std::fs::write(directory.join("record.json"), serde_json::to_vec(&Record {
                version: 1, folder: fixture.payload.clone(),
            })?)?;
            Ok(fixture)
        }

        fn checkpoint(&self) -> Result<(u64, rdm_torrent::resume::TorrentCheckpoint)> {
            let (generation, checkpoint, rejected) = journal::recover(&self.records.join("1"))?;
            assert!(rejected.is_empty());
            Ok((generation, checkpoint))
        }
    }

    impl Drop for OfflineFixture {
        fn drop(&mut self) {
            if let Err(error) = std::fs::remove_dir_all(&self.root) {
                eprintln!("rdm-torrent: cleanup fixture offline gagal: {error}");
            }
        }
    }

    fn worker_snapshot(worker: &Worker) -> Result<Vec<Row>> {
        match worker.updates.recv_timeout(Duration::from_secs(3))? {
            Update::Rows(rows) => Ok(rows),
            Update::Error(error) => bail!("Snapshot startup gagal: {error}"),
            _ => bail!("Update startup bukan snapshot"),
        }
    }

    fn assert_saved_snapshot(rows: &[Row], fixture: &OfflineFixture) {
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.id, 1);
        assert_eq!(row.name, "Arsip-é-中文");
        assert_eq!(row.folder, fixture.payload);
        assert_eq!(row.status, Status::Saved);
        assert_eq!(row.total, 20);
        assert_eq!(row.progress, 0);
        assert_eq!(row.percent(), None);
        assert_eq!(row.uploaded, 98304);
        assert_eq!(row.policy, capped_policy(true));
        assert_eq!(row.download_speed, "0 B/s");
        assert_eq!(row.upload_speed, "0 B/s");
        assert!(row.editable && !row.can_pause && row.peers.is_none());
        assert!(!row.status.matches_filter(1) && !row.status.matches_filter(3));
    }

    #[tokio::test]
    async fn startup_worker_reads_selected_metainfo_without_payload_or_tracker_connections() -> Result<()> {
        let tracker = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let fixture = OfflineFixture::new(&format!("http://{}/announce", tracker.local_addr()?))?;
        let worker = Worker::spawn(fixture.records.clone());
        for _ in 0..2 { assert_saved_snapshot(&worker_snapshot(&worker)?, &fixture); }
        worker.commands.send(Command::Start(1, false, Vec::new()))?;
        let mut snapshot_before_error = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            match worker.updates.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))? {
                Update::Rows(rows) => {
                    assert_saved_snapshot(&rows, &fixture);
                    snapshot_before_error = true;
                }
                Update::Error(error) => {
                    assert!(snapshot_before_error);
                    assert!(error.contains("Setujui"));
                    break;
                }
                _ => bail!("Start tanpa consent tidak boleh berhasil"),
            }
        }
        worker.commands.send(Command::PrepareExit)?;
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            match worker.updates.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))? {
                Update::Rows(rows) => assert_saved_snapshot(&rows, &fixture),
                Update::ExitReady => break,
                _ => bail!("Shutdown offline gagal"),
            }
        }
        drop(worker);
        assert!(!fixture.payload.exists());
        assert_eq!(fixture.checkpoint()?.0, 1);
        assert!(tokio::time::timeout(Duration::from_millis(150), tracker.accept()).await.is_err());
        Ok(())
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn startup_worker_ignores_exclusively_locked_unverified_payload() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let tracker = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let fixture = OfflineFixture::new(&format!("http://{}/announce", tracker.local_addr()?))?;
        std::fs::create_dir(&fixture.payload)?;
        let mut locks = Vec::new();
        for index in 0..3 {
            let path = fixture.payload.join(format!("file-{index}.bin"));
            std::fs::write(&path, b"unverified payload")?;
            locks.push(std::fs::OpenOptions::new().read(true).share_mode(0).open(&path)?);
            assert!(std::fs::File::open(&path).is_err());
        }
        let worker = Worker::spawn(fixture.records.clone());
        for _ in 0..2 { assert_saved_snapshot(&worker_snapshot(&worker)?, &fixture); }
        drop(worker);
        assert!(tokio::time::timeout(Duration::from_millis(150), tracker.accept()).await.is_err());
        assert_eq!(fixture.checkpoint()?.0, 1);
        drop(locks);
        for index in 0..3 {
            assert_eq!(std::fs::read(fixture.payload.join(format!("file-{index}.bin")))?, b"unverified payload");
        }
        Ok(())
    }

    #[test]
    fn offline_worker_configuration_acknowledges_only_after_matching_snapshot() -> Result<()> {
        let fixture = OfflineFixture::new("http://127.0.0.1:1/announce")?;
        let worker = Worker::spawn(fixture.records.clone());
        assert_saved_snapshot(&worker_snapshot(&worker)?, &fixture);
        let policy = capped_policy(false);
        worker.commands.send(Command::Configure { id: 1, policy, consent: false })?;
        let mut configured = false;
        let mut matching_snapshot = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            match worker.updates.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))? {
                Update::Configured(id, saved) => {
                    assert_eq!(id, 1);
                    assert_eq!(saved, policy);
                    configured = true;
                    matching_snapshot = false;
                }
                Update::Rows(rows) if configured => {
                    assert_eq!(rows.len(), 1);
                    assert_eq!(rows[0].policy, policy);
                    assert_eq!(rows[0].status, Status::Saved);
                    assert_eq!(rows[0].progress, 0);
                    assert_eq!(rows[0].total, 20);
                    assert_eq!(rows[0].uploaded, 98304);
                    assert_eq!(rows[0].percent(), None);
                    assert!(rows[0].peers.is_none() && !rows[0].can_pause);
                    matching_snapshot = true;
                }
                Update::Rows(_) => {},
                Update::Applied => {
                    assert!(configured && matching_snapshot, "Acknowledgment preceded the matching snapshot");
                    break;
                }
                Update::Error(error) => bail!("Konfigurasi offline gagal: {error}"),
                _ => bail!("Update konfigurasi tidak terduga"),
            }
        }
        drop(worker);
        let (generation, checkpoint) = fixture.checkpoint()?;
        assert_eq!(generation, 2);
        assert_eq!(checkpoint.transfer_policy(), policy);
        assert_eq!(checkpoint.uploaded_bytes(), 98304);
        assert!(!fixture.payload.exists());
        Ok(())
    }

    #[tokio::test]
    async fn semantic_checkpoint_errors_cannot_publish_defaults_or_start_an_older_generation() -> Result<()> {
        for invalid in ["metainfo", "duplicate", "out-of-range"] {
            let tracker = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
            let fixture = OfflineFixture::new(&format!("http://{}/announce", tracker.local_addr()?))?;
            let old = fixture.checkpoint()?.1;
            let mut value = serde_json::to_value(&old)?;
            match invalid {
                "metainfo" => value["metadata"] = serde_json::json!(b"d4:infodee".to_vec()),
                "duplicate" => value["selected"] = serde_json::json!([0, 0]),
                "out-of-range" => value["selected"] = serde_json::json!([3]),
                _ => unreachable!(),
            }
            let checkpoint = serde_json::from_value(value)?;
            assert_eq!(journal::publish(&fixture.records.join("1"), &checkpoint)?, 2);
            let (generation, checkpoint) = fixture.checkpoint()?;
            assert_eq!(generation, 2);
            assert!(checkpoint.display_summary().is_err());
            let mut jobs = Vec::new();
            load_jobs(&fixture.records, &mut jobs)?;
            let before = rows(&jobs).remove(0);
            assert_eq!(before.status, Status::Error);
            assert_eq!(before.name, "Torrent 1");
            assert_eq!(before.total, 0);
            assert_eq!(before.percent(), None);
            assert!(jobs[0].backend.is_none() && jobs[0].handle.is_none());
            let (sender, _receiver) = mpsc::channel();
            let mut pending = None;
            let stop = tokio_util::sync::CancellationToken::new();
            for command in [Command::Configure { id: 1, policy: TransferPolicy::default(), consent: false },
                Command::Start(1, true, Vec::new())] {
                assert!(apply(command, &fixture.records, &mut jobs, &mut pending, &sender, &stop).await.is_err(), "invalid checkpoint accepted: {invalid}");
                assert!(jobs[0].backend.is_none() && jobs[0].handle.is_none());
                assert_eq!(rows(&jobs)[0].status, Status::Error);
                assert_eq!(fixture.checkpoint()?.0, 2);
                assert!(!fixture.payload.exists());
            }
            assert_eq!(rdm_torrent::resume::TorrentCheckpoint::load(&fixture.records.join("1/checkpoint-00000000000000000001.json"))?.display_summary()?.selected_bytes, 20);
            assert!(tokio::time::timeout(Duration::from_millis(150), tracker.accept()).await.is_err());
        }
        Ok(())
    }

    #[tokio::test]
    async fn start_after_released_pause_connects_new_manual_peer() -> Result<()> {
        let policy = capped_policy(false);
        let mut fixture = PolicyFixture::new(policy).await?;
        let result = async {
            fixture.apply(Command::Start(1, true, Vec::new())).await?;
            fixture.apply(Command::Pause(1)).await?;
            let generation = fixture.checkpoint()?.0;
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
            fixture.apply(Command::Start(1, true, vec![listener.local_addr()?])).await?;
            tokio::time::timeout(Duration::from_secs(3), async {
                use tokio::io::AsyncReadExt;
                let (mut stream, address) = listener.accept().await?;
                assert!(address.ip().is_loopback());
                let mut handshake = [0; 68];
                stream.read_exact(&mut handshake).await?;
                assert_eq!(&handshake[..20], b"\x13BitTorrent protocol");
                Ok::<_, anyhow::Error>(())
            }).await.context("Peer baru diabaikan pada Start setelah Pause")??;
            assert_eq!(fixture.checkpoint()?.0, generation);
            assert_eq!(fixture.checkpoint()?.1.transfer_policy(), policy);
            assert_eq!(rows(&fixture.jobs)[0].policy, policy);
            fixture.apply(Command::Pause(1)).await?;
            let generation = fixture.checkpoint()?.0;
            fixture.apply(Command::Start(1, true, vec![listener.local_addr()?])).await?;
            assert_eq!(fixture.checkpoint()?.0, generation, "Unchanged peers must not consume a journal generation");
            fixture.apply(Command::Pause(1)).await?;
            Ok(())
        }.await;
        fixture.cleanup().await?;
        result
    }

    #[tokio::test]
    async fn new_peer_validation_and_failed_publication_preserve_paused_session() -> Result<()> {
        let mut fixture = PolicyFixture::new(capped_policy(false)).await?;
        let handle = fixture.jobs[0].handle.as_ref().unwrap().clone();
        let result = async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
            let peer = listener.local_addr()?;
            for peers in [vec!["127.0.0.1:0".parse()?], vec!["0.0.0.0:80".parse()?],
                vec!["224.0.0.1:80".parse()?], vec![peer; 129]] {
                assert!(fixture.apply(Command::Start(1, true, peers)).await.is_err());
                assert_eq!(fixture.checkpoint()?.0, 1);
                assert!(std::sync::Arc::ptr_eq(fixture.jobs[0].handle.as_ref().unwrap(), &handle));
                assert_eq!(rows(&fixture.jobs)[0].state, "Paused");
            }
            assert!(fixture.apply(Command::Start(1, false, vec![peer])).await.is_err());
            let directory = fixture.records.join("1");
            let unavailable = fixture.records.join("1-unavailable");
            std::fs::rename(&directory, &unavailable)?;
            assert!(fixture.apply(Command::Start(1, true, vec![peer])).await.is_err());
            assert!(std::sync::Arc::ptr_eq(fixture.jobs[0].handle.as_ref().unwrap(), &handle));
            assert!(fixture.jobs[0].backend.is_some() && fixture.jobs[0].peers.is_empty());
            assert_eq!(rows(&fixture.jobs)[0].state, "Paused");
            assert_eq!(journal::recover(&unavailable)?.0, 1);
            assert!(tokio::time::timeout(Duration::from_millis(150), listener.accept()).await.is_err());
            std::fs::rename(&unavailable, &directory)?;
            Ok(())
        }.await;
        drop(handle);
        fixture.cleanup().await?;
        result
    }

    #[tokio::test]
    async fn policy_changes_require_pause_and_consent_then_restore_offline() -> Result<()> {
        let mut fixture = PolicyFixture::new(TransferPolicy::default()).await?;
        let policy = capped_policy(true);
        assert!(rows(&fixture.jobs)[0].editable);
        assert!(rows(&fixture.jobs)[0].can_pause);
        assert!(fixture.apply(Command::Configure { id: 1, policy, consent: false }).await.is_err());
        assert_eq!(fixture.checkpoint()?.0, 1);
        assert_eq!(fixture.jobs[0].policy, TransferPolicy::default());
        let invalid = TransferPolicy { upload_bps: std::num::NonZeroU32::new(1), ..policy };
        assert!(fixture.apply(Command::Configure { id: 1, policy: invalid, consent: true }).await.is_err());
        fixture.apply(Command::Start(1, true, Vec::new())).await?;
        let row = rows(&fixture.jobs).remove(0);
        assert_eq!(row.state, "Live");
        assert!(!row.editable);
        assert_eq!(row.peers.unwrap().live, 0);
        let error = fixture.apply(Command::Configure { id: 1, policy, consent: true }).await.unwrap_err();
        assert!(error.to_string().contains("Pause"));
        assert_eq!(fixture.checkpoint()?.0, 1);
        fixture.apply(Command::Pause(1)).await?;
        fixture.apply(Command::Configure { id: 1, policy, consent: true }).await?;
        assert!(matches!(fixture.receiver.try_recv()?, Update::Configured(1, saved) if saved == policy));
        assert_eq!(fixture.checkpoint()?.0, 3);
        assert_eq!(fixture.checkpoint()?.1.transfer_policy(), policy);
        let row = rows(&fixture.jobs).remove(0);
        assert!(row.editable && !row.can_pause && row.peers.is_none());
        assert!(fixture.jobs[0].backend.is_none() && fixture.jobs[0].handle.is_none());
        fixture.jobs.clear();
        load_jobs(&fixture.records, &mut fixture.jobs)?;
        assert_eq!(fixture.jobs[0].policy, policy);
        assert!(fixture.jobs[0].backend.is_none());
        assert!(fixture.apply(Command::Start(1, false, Vec::new())).await.is_err());
        assert!(fixture.jobs[0].backend.is_none());
        fixture.apply(Command::Start(1, true, Vec::new())).await?;
        assert_eq!(fixture.jobs[0].policy, policy);
        assert_eq!(rows(&fixture.jobs)[0].state, "Live");
        fixture.apply(Command::Pause(1)).await?;
        assert_eq!(fixture.checkpoint()?.1.transfer_policy(), policy);
        fixture.cleanup().await
    }

    #[tokio::test]
    async fn failed_policy_publication_keeps_prior_policy_and_paused_handle() -> Result<()> {
        let mut fixture = PolicyFixture::new(TransferPolicy::default()).await?;
        let handle = fixture.jobs[0].handle.as_ref().unwrap().clone();
        let directory = fixture.records.join("1");
        let unavailable = fixture.records.join("1-unavailable");
        std::fs::rename(&directory, &unavailable)?;
        assert!(fixture.apply(Command::Configure { id: 1, policy: capped_policy(true), consent: true }).await.is_err());
        assert_eq!(fixture.jobs[0].policy, TransferPolicy::default());
        assert!(fixture.jobs[0].backend.is_some());
        assert!(std::sync::Arc::ptr_eq(fixture.jobs[0].handle.as_ref().unwrap(), &handle));
        assert_eq!(rows(&fixture.jobs)[0].state, "Paused");
        assert!(fixture.receiver.try_recv().is_err());
        assert_eq!(journal::recover(&unavailable)?.0, 1);
        assert_eq!(journal::recover(&unavailable)?.1.transfer_policy(), TransferPolicy::default());
        std::fs::rename(&unavailable, &directory)?;
        drop(handle);
        fixture.apply(Command::Configure { id: 1, policy: capped_policy(true), consent: true }).await?;
        assert_eq!(fixture.checkpoint()?.0, 2);
        assert!(fixture.jobs[0].backend.is_none());
        std::fs::rename(&directory, &unavailable)?;
        assert!(fixture.apply(Command::Configure { id: 1, policy: capped_policy(false), consent: false }).await.is_err());
        assert_eq!(fixture.jobs[0].policy, capped_policy(true));
        std::fs::rename(&unavailable, &directory)?;
        assert_eq!(fixture.checkpoint()?.1.transfer_policy(), capped_policy(true));
        fixture.cleanup().await
    }

    #[tokio::test]
    async fn offline_policy_changes_preserve_upload_totals_without_opening_payload() -> Result<()> {
        let mut fixture = PolicyFixture::new(capped_policy(true)).await?;
        fixture.jobs[0].backend.as_ref().unwrap().stop().await;
        fixture.jobs.clear();
        let path = fixture.records.join("1/checkpoint-00000000000000000001.json");
        let mut checkpoint: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        checkpoint["uploaded_bytes"] = 98304.into();
        std::fs::write(&path, serde_json::to_vec(&checkpoint)?)?;
        let unavailable = fixture.root.join("payload-unavailable");
        std::fs::rename(&fixture.payload, &unavailable)?;
        load_jobs(&fixture.records, &mut fixture.jobs)?;
        assert_eq!(rows(&fixture.jobs)[0].uploaded, 98304);
        assert!(fixture.jobs[0].backend.is_none());
        assert!(fixture.apply(Command::Configure { id: 1, policy: capped_policy(true), consent: false }).await.is_err());
        fixture.apply(Command::Configure { id: 1, policy: capped_policy(false), consent: false }).await?;
        assert!(!fixture.payload.exists());
        assert!(fixture.jobs[0].backend.is_none() && fixture.jobs[0].handle.is_none());
        assert_eq!(fixture.checkpoint()?.1.uploaded_bytes(), 98304);
        fixture.jobs.clear();
        load_jobs(&fixture.records, &mut fixture.jobs)?;
        assert_eq!(rows(&fixture.jobs)[0].uploaded, 98304);
        assert_eq!(rows(&fixture.jobs)[0].policy, capped_policy(false));
        assert!(fixture.apply(Command::Start(1, false, Vec::new())).await.is_err());
        assert!(!fixture.payload.exists());
        std::fs::rename(&unavailable, &fixture.payload)?;
        fixture.cleanup().await
    }

    #[tokio::test]
    async fn corrupt_latest_policy_cannot_silently_restore_or_publish_older_defaults() -> Result<()> {
        let mut fixture = PolicyFixture::new(capped_policy(true)).await?;
        fixture.apply(Command::Configure { id: 1, policy: capped_policy(false), consent: false }).await?;
        std::fs::write(fixture.records.join("1/checkpoint-00000000000000000002.json"), b"{")?;
        fixture.jobs.clear();
        load_jobs(&fixture.records, &mut fixture.jobs)?;
        assert!(fixture.jobs[0].error.as_ref().unwrap().contains("terbaru rusak"));
        assert!(fixture.apply(Command::Start(1, true, Vec::new())).await.is_err());
        assert!(fixture.apply(Command::Configure { id: 1, policy: TransferPolicy::default(), consent: false }).await.is_err());
        assert!(fixture.jobs[0].backend.is_none());
        let (generation, checkpoint, rejected) = journal::recover(&fixture.records.join("1"))?;
        assert_eq!(generation, 1);
        assert_eq!(rejected, vec![2]);
        assert_eq!(checkpoint.transfer_policy(), capped_policy(true));
        fixture.cleanup().await
    }

    #[tokio::test]
    async fn add_pause_shutdown_and_offline_reload_keep_checkpoint() -> Result<()> {
        let root = fixture();
        let records = root.join("records");
        let payload = root.join("payload");
        std::fs::create_dir(&payload)?;
        let mut pending = Some(b"d4:infod6:lengthi1e4:name11:fixture.bin12:piece lengthi16384e6:pieces20:00000000000000000000ee".to_vec());
        let mut jobs = Vec::new();
        let (sender, receiver) = mpsc::channel();
        let stop = tokio_util::sync::CancellationToken::new();
        apply(
            Command::Add {
                folder: payload.clone(),
                files: vec![0],
                consent: true,
                policy: TransferPolicy::default(),
            },
            &records,
            &mut jobs,
            &mut pending,
            &sender,
            &stop,
        )
        .await?;
        assert!(matches!(receiver.try_recv()?, Update::Added));
        assert!(pending.is_none());
        assert_eq!(jobs.len(), 1);
        assert_eq!(rows(&jobs)[0].state, "Paused");
        apply(
            Command::Pause(1),
            &records,
            &mut jobs,
            &mut pending,
            &sender,
            &stop,
        )
        .await?;
        assert!(jobs[0].backend.is_none());
        jobs.clear();
        load_jobs(&records, &mut jobs)?;
        assert_eq!(jobs.len(), 1);
        assert!(jobs[0].backend.is_none());
        let (generation, checkpoint, rejected) = journal::recover(&jobs[0].directory)?;
        assert_eq!(generation, 2);
        assert!(rejected.is_empty());
        apply(Command::Start(1, true, Vec::new()), &records, &mut jobs, &mut pending, &sender, &stop).await?;
        assert!(jobs[0].backend.is_some());
        apply(Command::Pause(1), &records, &mut jobs, &mut pending, &sender, &stop).await?;
        assert_eq!(rows(&jobs)[0].state, "Dijeda");
        apply(Command::Start(1, true, Vec::new()), &records, &mut jobs, &mut pending, &sender, &stop).await?;
        let directory = jobs[0].directory.clone();
        let missing = directory.with_extension("temporarily-moved");
        std::fs::rename(&directory, &missing)?;
        assert!(prepare_exit(&jobs).await.is_err());
        assert!(jobs[0].backend.is_some());
        std::fs::rename(&missing, &directory)?;
        prepare_exit(&jobs).await?;
        jobs.clear();
        let backend = TorrentBackend::open(payload.clone(), true).await?;
        let handle = backend.restore_paused(checkpoint, payload).await?;
        assert_eq!(format!("{:?}", handle.stats().state), "Paused");
        backend.stop().await;
        drop(handle);
        drop(backend);
        jobs.clear();
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[tokio::test]
    async fn magnet_timeout_closes_tracker_without_payload_and_worker_accepts_retry() -> Result<()> {
        use tokio::io::AsyncReadExt;
        let root = fixture();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let worker = Worker::spawn(root.clone());
        worker.begin_cancellable();
        worker.commands.send(Command::Inspect(format!("magnet:?xt=urn:btih:0123456789012345678901234567890123456789&tr=http%3A%2F%2F127.0.0.1%3A{}%2Fannounce", address.port()), true))?;
        let (mut connection, _) = tokio::time::timeout(Duration::from_secs(10), listener.accept()).await??;
        let mut request = [0; 4096];
        assert!(connection.read(&mut request).await? > 0);
        let started = std::time::Instant::now();
        let deadline = started + Duration::from_secs(70);
        loop {
            match worker.updates.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))? {
                Update::Error(error) => {
                    assert!(error.contains("60 detik"), "Unexpected timeout result: {error}");
                    break;
                }
                Update::Metadata(_) => bail!("Silent tracker published metadata"),
                _ => (),
            }
        }
        assert!(started.elapsed() >= Duration::from_secs(50), "Timeout returned prematurely");
        tokio::time::timeout(Duration::from_secs(5), connection.read_to_end(&mut Vec::new())).await??;
        assert_eq!(std::fs::read_dir(&root)?.count(), 0);
        worker.begin_cancellable();
        worker.commands.send(Command::Inspect("missing.torrent".into(), false))?;
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            match worker.updates.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))? {
                Update::Error(error) => { assert!(error.contains("Persetujuan")); break; }
                Update::Metadata(_) => bail!("Retry published unexpected metadata"),
                _ => (),
            }
        }
        drop(worker);
        std::fs::remove_dir(root)?;
        Ok(())
    }

    #[tokio::test]
    async fn worker_cancel_inspection_closes_tracker_and_retry_keeps_worker_alive() -> Result<()> {
        use tokio::io::AsyncReadExt;
        let root = fixture();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let worker = Worker::spawn(root.clone());
        worker.begin_cancellable();
        worker.commands.send(Command::Inspect(format!("magnet:?xt=urn:btih:0123456789012345678901234567890123456789&tr=http%3A%2F%2F127.0.0.1%3A{}%2Fannounce", address.port()), true))?;
        let (mut connection, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept()).await??;
        let mut request = [0; 4096];
        assert!(connection.read(&mut request).await? > 0);
        worker.cancel_operation();
        tokio::time::timeout(Duration::from_secs(5), connection.read_to_end(&mut Vec::new())).await??;
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            match worker.updates.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))? {
                Update::Error(error) => { assert!(error.contains("dibatalkan")); break; }
                Update::Metadata(_) => bail!("Cancellation published metadata"),
                _ => (),
            }
        }
        worker.begin_cancellable();
        worker.commands.send(Command::Inspect("missing.torrent".into(), false))?;
        loop {
            match worker.updates.recv_timeout(Duration::from_secs(5))? {
                Update::Error(error) => { assert!(error.contains("Persetujuan")); break; }
                Update::Metadata(_) => bail!("Retry published unexpected metadata"),
                _ => (),
            }
        }
        drop(worker);
        assert_eq!(std::fs::read_dir(&root)?.count(), 0);
        std::fs::remove_dir(root)?;
        Ok(())
    }

    #[tokio::test]
    async fn cancelled_inspection_cleans_session_without_metadata_or_payload() -> Result<()> {
        let root = fixture();
        let stop = tokio_util::sync::CancellationToken::new();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        let cancel = stop.clone();
        let tracker = tokio::spawn(async move {
            use tokio::io::AsyncReadExt;
            let (mut connection, _) = listener.accept().await?;
            let mut request = [0; 4096];
            assert!(connection.read(&mut request).await? > 0);
            cancel.cancel();
            let mut remainder = Vec::new();
            tokio::time::timeout(
                Duration::from_secs(5),
                connection.read_to_end(&mut remainder),
            )
            .await??;
            Ok::<_, anyhow::Error>(())
        });
        let (sender, receiver) = mpsc::channel();
        let mut jobs = Vec::new();
        let mut pending = None;
        let result = tokio::time::timeout(Duration::from_secs(5), apply(
            Command::Inspect(format!("magnet:?xt=urn:btih:0123456789012345678901234567890123456789&tr=http%3A%2F%2F127.0.0.1%3A{}%2Fannounce", address.port()), true),
            &root, &mut jobs, &mut pending, &sender, &stop,
        )).await?;
        assert!(result.unwrap_err().to_string().contains("dibatalkan"));
        assert!(pending.is_none());
        assert!(receiver.try_recv().is_err());
        assert_eq!(std::fs::read_dir(&root)?.count(), 0);
        tracker.await??;
        std::fs::remove_dir(root)?;
        Ok(())
    }

    #[tokio::test]
    async fn startup_records_stay_offline_and_consent_rejects_before_io() -> Result<()> {
        let root = fixture();
        let directory = root.join("1");
        std::fs::create_dir(&directory)?;
        std::fs::write(
            directory.join("record.json"),
            serde_json::to_vec(&Record {
                version: 1,
                folder: root.join("payload"),
            })?,
        )?;
        let mut jobs = Vec::new();
        load_jobs(&root, &mut jobs)?;
        assert_eq!(jobs.len(), 1);
        assert!(jobs[0].backend.is_none());
        assert!(jobs[0].handle.is_none());
        let (sender, _) = mpsc::channel();
        let mut pending = None;
        let stop = tokio_util::sync::CancellationToken::new();
        assert!(apply(
            Command::Inspect("missing.torrent".into(), false),
            &root,
            &mut jobs,
            &mut pending,
            &sender,
            &stop
        )
        .await
        .is_err());
        assert!(apply(
            Command::Start(1, false, Vec::new()),
            &root,
            &mut jobs,
            &mut pending,
            &sender,
            &stop
        )
        .await
        .is_err());
        assert!(jobs[0].backend.is_none());
        std::fs::remove_file(directory.join("record.json"))?;
        std::fs::remove_dir(directory)?;
        std::fs::remove_dir(root)?;
        Ok(())
    }
}
