//! Shared engine state, public API, and persistence glue.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, RwLock as StdRwLock};

use tokio::sync::{broadcast, Mutex as TokioMutex, RwLock as TokioRwLock};
use tokio_util::sync::CancellationToken;

use crate::db::DownloadDb;
use crate::error::{AddError, EngineError};
use crate::hls_job;
use crate::http_job::run_job;
use crate::models::{DownloadItem, DownloadKind, DownloadStatus, FormRequest, PartState, SegmentState};
use crate::queue::{Admission, QueueSettings, QueueSnapshot};
use crate::settings::EngineConfig;

/// Suffix used while a download is in progress when
/// `EngineConfig::append_ext_to_incomplete` is set.
pub const INCOMPLETE_EXT: &str = ".rdm";

/// Suggested name extraction from the URL path,
/// tolerant of trailing slashes and query strings. "download" as fallback.
fn suggested_name_from_url(url: &str) -> Option<String> {
    let url = reqwest::Url::parse(url).ok()?;
    let last = url
        .path_segments()?
        .filter(|s| !s.is_empty())
        .next_back()?
        .to_owned();
    let decoded = urldecode(&last);
    Some(if decoded.is_empty() {
        "download".to_owned()
    } else {
        decoded
    })
}

fn urldecode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
                if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    out.push(v);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Strip characters that are invalid in file names on Windows.
pub(crate) fn sanitize_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if (c as u32) < 0x20 => '-',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').to_owned();
    if cleaned.is_empty() {
        "download".to_owned()
    } else {
        cleaned
    }
}

#[derive(Debug, Clone)]
pub struct NewDownload {
    pub url: String,
    pub folder: PathBuf,
    pub name: Option<String>,
    pub headers: BTreeMap<String, String>,
    /// HTTP multipart or HLS playlist.
    pub kind: DownloadKind,
    /// Start downloading immediately after adding.
    pub start: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictPolicy {
    Reject,
    Numbered,
    Replace,
}

fn numbered_name(name: &str, index: u32) -> String {
    let path = std::path::Path::new(name);
    match (
        path.file_stem().and_then(|s| s.to_str()),
        path.extension().and_then(|s| s.to_str()),
    ) {
        (Some(stem), Some(ext)) => format!("{stem} ({index}).{ext}"),
        _ => format!("{name} ({index})"),
    }
}

fn same_destination(a: &DownloadItem, b: &DownloadItem) -> bool {
    let normalize = |item: &DownloadItem| {
        let folder = std::fs::canonicalize(&item.folder).unwrap_or_else(|_| item.folder.clone());
        let value = folder.join(&item.name).to_string_lossy().into_owned();
        if cfg!(windows) {
            value.to_lowercase()
        } else {
            value
        }
    };
    normalize(a) == normalize(b)
}

#[derive(Debug, Clone, PartialEq)]
pub struct OwnedProgress {
    pub id: u64,
    pub downloaded: u64,
    pub total: Option<u64>,
}

#[derive(Debug, Clone)]
pub enum EngineEvent {
    VideoReview(String),
    ItemAdded { id: u64 },
    StatusChanged { id: u64, status: DownloadStatus },
    Progress(OwnedProgress),
    ItemRemoved { id: u64 },
}

pub struct Inner {
    add_lock: TokioMutex<()>,
    pub cfg: EngineConfig,
    pub db: DownloadDb,
    pub client: reqwest::Client,
    events: broadcast::Sender<EngineEvent>,
    admission: TokioMutex<Admission>,
    items: TokioRwLock<HashMap<u64, DownloadItem>>,
    /// Live part states, shared between the engine API and running jobs.
    parts: StdRwLock<HashMap<u64, BTreeMap<i32, PartState>>>,
    /// Live HLS segment states (keyed by segment index).
    segments: StdRwLock<HashMap<u64, BTreeMap<i64, SegmentState>>>,
}

impl Inner {
    pub async fn resolve_server_name(
        &self,
        id: u64,
        suggested: Option<&str>,
    ) -> Result<DownloadItem, EngineError> {
        let _add_guard = self.add_lock.lock().await;
        let mut items = self.items.write().await;
        let mut item = items.get(&id).cloned().ok_or(EngineError::Cancelled)?;
        if !item.resolve_server_name {
            return Ok(item);
        }
        // Never move resumed bytes or overwrite a destination the user did not approve.
        if !self.parts_snapshot(id).is_empty() || self.active_output_path(&item).exists() {
            return Ok(item);
        }
        if let Some(suggested) = suggested {
            let base = sanitize_name(suggested);
            item.name = base.clone();
            let mut suffix = 0u32;
            while items
                .values()
                .any(|other| other.id != id && same_destination(other, &item))
                || self.final_output_path(&item).exists()
                || self.active_output_path(&item).exists()
            {
                if !item.number_server_name_conflicts {
                    return Err(EngineError::DestinationUnavailable(format!(
                        "Nama server sudah dipakai: {}. Pilih nama lain atau salinan bernomor.",
                        self.final_output_path(&item).display()
                    )));
                }
                suffix = suffix.checked_add(1).ok_or_else(|| {
                    EngineError::DestinationUnavailable("Tidak ada nama file kosong".into())
                })?;
                item.name = numbered_name(&base, suffix);
            }
            self.validate_destination(&item)
                .map_err(|error| EngineError::DestinationUnavailable(error.to_string()))?;
        }
        item.resolve_server_name = false;
        self.db.save_item(&item).map_err(EngineError::Io)?;
        items.insert(id, item.clone());
        Ok(item)
    }
    fn dispatch(
        self: &Arc<Self>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), EngineError>> + Send + '_>>
    {
        Box::pin(async move {
            let mut admission = self.admission.lock().await;
            if !admission.enabled || admission.shutting_down {
                return Ok(());
            }
            // Reconcile persisted membership before admitting any new worker.
            // Running workers retain their slot until their supervisor finishes.
            let mut next = admission.settings.clone();
            let items = self.items.read().await;
            let mut seen = std::collections::HashSet::new();
            next.order.retain(|id| {
                seen.insert(*id)
                    && (admission.tokens.contains_key(id)
                        || items.get(id).is_some_and(|item| !item.status.is_terminal()))
            });
            drop(items);
            if next.order != admission.settings.order {
                if let Err(error) = self.db.save_queue(&next) {
                    admission.enabled = false;
                    let error =
                        EngineError::Storage(format!("Gagal membersihkan antrean: {error}"));
                    admission.last_error = Some(error.to_string());
                    return Err(error);
                }
                admission.settings = next;
            }
            let order = admission.settings.order.clone();
            for id in order {
                if admission.tokens.len() >= admission.settings.max_active as usize {
                    break;
                }
                if admission.tokens.contains_key(&id) || admission.removing.contains(&id) {
                    continue;
                }
                let Some(item) = self.get_item(id).await else {
                    continue;
                };
                if item.status == DownloadStatus::Completed {
                    continue;
                }
                let token = CancellationToken::new();
                let connections = item.threads.unwrap_or(admission.settings.default_threads);
                admission.tokens.insert(id, token.clone());
                self.set_status(id, DownloadStatus::Downloading).await;
                let inner = self.clone();
                let worker_inner = inner.clone();
                let worker = tokio::spawn(async move {
                    match item.kind {
                        DownloadKind::Video => worker_inner.run_video(item, token).await,
                        DownloadKind::Http => run_job(worker_inner, id, token, connections).await,
                        DownloadKind::Hls => {
                            hls_job::run_job(worker_inner, id, token, connections).await
                        }
                    }
                });
                tokio::spawn(inner.supervise_worker(id, worker));
            }
            Ok(())
        })
    }

    async fn run_video(&self, item: DownloadItem, token: CancellationToken) {
        let id = item.id;
        #[cfg(all(windows, feature = "windows"))]
        let result = self.transfer_video(&item, &token).await;
        #[cfg(not(all(windows, feature = "windows")))]
        let result: Result<Option<u64>, String> = if token.is_cancelled() {
            Ok(None)
        } else {
            Err("Video memerlukan dukungan Windows.".into())
        };
        let (status, error, size) = match result {
            Ok(Some(size)) => (DownloadStatus::Completed, None, Some(size)),
            Ok(None) => (DownloadStatus::Paused, None, None),
            Err(error) => (DownloadStatus::Error, Some(error), None),
        };
        self.update_item(id, |i| {
            i.last_error = error;
            i.size = size;
            i.video_bytes = size.unwrap_or_default();
            i.completed_at_ms = size.map(|_| now_ms());
        })
        .await;
        self.set_status(id, status).await;
        self.emit_progress(id);
    }

    #[cfg(all(windows, feature = "windows"))]
    async fn transfer_video(
        &self,
        item: &DownloadItem,
        token: &CancellationToken,
    ) -> Result<Option<u64>, String> {
        let mut retry_full = false;
        let first = self.transfer_video_once(item, token, &mut retry_full).await;
        if !retry_full || token.is_cancelled() {
            return first;
        }
        // Only a confirmed extractor failure can retry, always with fresh staging.
        self.transfer_video_once(item, token, &mut retry_full).await
    }

    #[cfg(all(windows, feature = "windows"))]
    async fn transfer_video_once(
        &self,
        item: &DownloadItem,
        token: &CancellationToken,
        retry_full: &mut bool,
    ) -> Result<Option<u64>, String> {
        use crate::{
            video_lifecycle::{Outcome, Phase},
            video_probe,
            video_transfer::ManagedTransfer,
        };
        let format = item
            .video_format
            .as_deref()
            .ok_or("Periksa ulang kualitas video.")?;
        let app = std::env::current_exe().map_err(|_| "Lokasi aplikasi tidak tersedia.")?;
        let exe =
            video_probe::bundled_executable(app.parent().ok_or("Folder aplikasi tidak tersedia.")?);
        let root =
            PathBuf::from(std::env::var_os("SystemRoot").ok_or("Folder Windows tidak tersedia.")?);
        let metadata = tokio::select! {
            _ = token.cancelled() => return Ok(None),
            result = async {
                if *retry_full {
                    video_probe::probe_once(&exe, &item.url, false).await
                } else {
                    video_probe::probe_for_format(&exe, &item.url, Some(format)).await
                }
            } => result?,
        };
        let _verified = video_probe::verify_bundle(&exe)?;
        let ffmpeg = exe.with_file_name("ffmpeg.exe");
        let stage = video_probe::private_scratch(&item.folder)
            .map_err(|_| "Folder sementara video gagal dibuat.")?;
        let scratch_parent = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Folder lokal tidak tersedia.")?).join("Temp");
        let scratch = video_probe::private_scratch(&scratch_parent).map_err(|_| "Folder kerja video gagal dibuat.")?;
        let output = stage.join("output");
        std::fs::create_dir(&output).map_err(|_| "Folder hasil video gagal dibuat.")?;
        let transfer =
            ManagedTransfer::new(&output).map_err(|_| "Proses video gagal disiapkan.")?;
        let result = async {
            if token.is_cancelled() {
                return Ok(None);
            }
            transfer.start(&exe, &ffmpeg, &root, &scratch, &item.url, &metadata, format)?;
            let mut last_progress = std::time::Instant::now();
            let mut stopping = None;
            loop {
                if token.is_cancelled() && stopping.is_none() {
                    transfer
                        .cancel()
                        .map_err(|_| "Proses video gagal dihentikan.")?;
                    stopping = Some(std::time::Instant::now());
                }
                if stopping.is_some_and(|s| s.elapsed().as_secs() >= 5) {
                    return Err("Penghentian video belum terkonfirmasi.".into());
                }
                match transfer
                    .poll()
                    .map_err(|_| "Status proses video tidak dapat dipastikan.")?
                {
                    Phase::ReadyToPublish => {
                        let _guard = self.admission.lock().await;
                        if token.is_cancelled() {
                            return Ok(None);
                        }
                        let name =
                            crate::video_output::completed_staged_name_after_success(&output)?;
                        let source = output.join(name);
                        let ext = source
                            .extension()
                            .and_then(|e| e.to_str())
                            .ok_or("Format hasil tidak valid.")?;
                        let allowed = if format == crate::video_metadata::MP3 {
                            ext == "mp3"
                        } else if metadata.formats.iter().any(|f| f.id == format && f.audio_only) {
                            crate::video_metadata::AUDIO_EXTENSIONS.contains(&ext)
                        } else {
                            crate::video_metadata::VIDEO_EXTENSIONS.contains(&ext)
                        };
                        if !allowed
                            || !item.name.to_ascii_lowercase().ends_with(&format!(".{ext}"))
                        {
                            return Err(format!(
                                "Format hasil berbeda. Pilih nama berakhiran .{ext}."
                            ));
                        }
                        let size = source
                            .metadata()
                            .map_err(|_| "Ukuran video tidak tersedia.")?
                            .len();
                        transfer
                            .publish(&item.folder, item.name.as_ref())
                            .map_err(|_| "Penyimpanan video gagal.")??;
                        return Ok(Some(size));
                    }
                    Phase::Finished(Outcome::Cancelled) => return Ok(None),
                    Phase::Finished(Outcome::Failed) => {
                        *retry_full = metadata.fast_youtube;
                        return Err("Unduhan video gagal. Periksa ulang kualitas video.".into())
                    }
                    Phase::Finished(_) => return Err("Status unduhan video tidak valid.".into()),
                    _ => {}
                }
                if last_progress.elapsed().as_millis() >= 500 {
                    let bytes = std::fs::read_dir(&output)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .filter_map(|e| e.metadata().ok())
                        .filter(|m| m.is_file())
                        .map(|m| m.len())
                        .sum();
                    if let Some(i) = self.items.write().await.get_mut(&item.id) {
                        i.video_bytes = bytes;
                    }
                    self.emit_progress(item.id);
                    last_progress = std::time::Instant::now();
                }
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        }
        .await;
        transfer.finish_owned(&stage, &scratch);
        result
    }

    async fn supervise_worker(self: Arc<Self>, id: u64, worker: tokio::task::JoinHandle<()>) {
        let result = worker.await;
        let mut admission = self.admission.lock().await;
        if let Err(error) = result {
            self.update_item(id, |i| {
                i.last_error = Some(format!("worker failed: {error}"))
            })
            .await;
            self.set_status(id, DownloadStatus::Error).await;
        }
        let paused = self
            .get_item(id)
            .await
            .is_some_and(|i| i.status == DownloadStatus::Paused);
        // Queue-wide pause retains membership; individual pause already removed it.
        if !paused {
            let mut next = admission.settings.clone();
            next.order.retain(|entry| *entry != id);
            if next != admission.settings {
                match self.db.save_queue(&next) {
                    Ok(()) => admission.settings = next,
                    Err(error) => {
                        admission.enabled = false;
                        admission.last_error = Some(format!(
                            "Gagal menyimpan antrean setelah worker berhenti: {error}"
                        ));
                    }
                }
            }
        }
        admission.tokens.remove(&id);
        drop(admission);
        if let Err(error) = self.dispatch().await {
            eprintln!("rdm: {error}");
        }
    }

    fn emit(&self, event: EngineEvent) {
        // No active subscribers is fine.
        let _ = self.events.send(event);
    }

    pub fn emit_progress(&self, id: u64) {
        let Ok(items) = self.items.try_read() else {
            return;
        };
        let Some(item) = items.get(&id) else {
            return;
        };
        let downloaded = match item.kind {
            DownloadKind::Video => item.size.unwrap_or(item.video_bytes),
            DownloadKind::Http => {
                let guard = self.parts.read().ok();
                let map = guard.as_ref().and_then(|parts| parts.get(&id));
                map.map(|m| m.values().map(|p| p.current.saturating_sub(p.from)).sum())
                    .unwrap_or(0)
            }
            DownloadKind::Hls => {
                let guard = self.segments.read().ok();
                let map = guard.as_ref().and_then(|segments| segments.get(&id));
                map.map(|m| {
                    m.values().fold(0u64, |acc, s| {
                        acc + if s.completed {
                            s.length.unwrap_or(s.current)
                        } else {
                            s.current
                        }
                    })
                })
                .unwrap_or(0)
            }
        };
        self.emit(EngineEvent::Progress(OwnedProgress {
            id,
            downloaded,
            total: item.size,
        }));
    }

    /// Snapshot of an item.
    pub async fn get_item(&self, id: u64) -> Option<DownloadItem> {
        self.items.read().await.get(&id).cloned()
    }

    pub async fn items_snapshot(&self) -> Vec<DownloadItem> {
        let mut v: Vec<DownloadItem> = self.items.read().await.values().cloned().collect();
        v.sort_by_key(|i| i.id);
        v
    }

    /// Updates an item in memory and on disk.
    pub async fn update_item<F: FnOnce(&mut DownloadItem)>(
        &self,
        id: u64,
        f: F,
    ) -> Option<DownloadItem> {
        let mut guard = self.items.write().await;
        let item = guard.get_mut(&id)?;
        f(item);
        let item = item.clone();
        if let Err(e) = self.db.save_item(&item) {
            eprintln!("rdm: failed to persist item {id}: {e}");
        }
        Some(item)
    }

    pub async fn set_status(&self, id: u64, status: DownloadStatus) {
        self.update_item(id, |i| i.status = status).await;
        self.emit(EngineEvent::StatusChanged { id, status });
    }

    /// Ensures a parts entry exists for `id`, loading it from disk once.
    pub fn ensure_parts_entry(&self, id: u64) {
        let mut parts = self.parts.write().unwrap();
        if parts.contains_key(&id) {
            return;
        }
        let loaded = self
            .db
            .load_parts(id)
            .ok()
            .flatten()
            .unwrap_or_default()
            .into_iter()
            .map(|p| (p.id, p))
            .collect();
        parts.insert(id, loaded);
    }

    pub fn drop_parts_entry(&self, id: u64) {
        self.parts.write().unwrap().remove(&id);
    }

    pub fn read_part(&self, id: u64, part_id: i32) -> Option<PartState> {
        self.parts
            .read()
            .unwrap()
            .get(&id)
            .and_then(|m| m.get(&part_id))
            .cloned()
    }

    /// Mutates a part in memory; persistence is caller-controlled so this
    /// stays cheap enough to call per chunk.
    pub fn update_part<F: FnOnce(&mut PartState)>(&self, id: u64, part_id: i32, f: F) -> bool {
        let mut parts = self.parts.write().unwrap();
        let Some(part) = parts.get_mut(&id).and_then(|m| m.get_mut(&part_id)) else {
            return false;
        };
        f(part);
        true
    }

    pub fn replace_parts(&self, id: u64, values: BTreeMap<i32, PartState>) {
        self.parts.write().unwrap().insert(id, values);
    }

    pub fn insert_part(&self, id: u64, part: PartState) {
        self.parts
            .write()
            .unwrap()
            .entry(id)
            .or_default()
            .insert(part.id, part);
    }

    /// Gives the tail of a running part to `part`, shortening `owner` in the
    /// same step. Refused when the owner is too close to the new range: a write
    /// it already started is at most `min_part_size` long.
    pub fn hand_over_part(&self, id: u64, owner: i32, part: PartState) -> bool {
        let mut parts = self.parts.write().unwrap();
        let Some(map) = parts.get_mut(&id) else {
            return false;
        };
        if map.contains_key(&part.id) {
            return false;
        }
        let Some(running) = map.get_mut(&owner) else {
            return false;
        };
        let clear = running.current.max(running.from) + self.cfg.min_part_size.max(1);
        if running.completed || running.end != part.end || part.from < clear {
            return false;
        }
        running.end = Some(part.from - 1);
        map.insert(part.id, part);
        true
    }

    pub fn parts_snapshot(&self, id: u64) -> BTreeMap<i32, PartState> {
        self.parts
            .read()
            .unwrap()
            .get(&id)
            .cloned()
            .unwrap_or_default()
    }

    /// Persists part states; failures become `EngineError::Storage`.
    pub fn save_parts_sync(&self, id: u64) -> Result<(), EngineError> {
        // Keep snapshot creation and the shared temp-file write ordered.
        let parts = self.parts.write().unwrap();
        let snapshot = parts.get(&id).cloned().unwrap_or_default();
        self.db
            .save_parts(id, &snapshot)
            .map_err(|e| EngineError::Storage(format!("saving parts of {id}: {e}")))
    }

    /// Ensures a segment entry exists for `id`, loading it from disk once.
    pub fn ensure_segments_entry(&self, id: u64) {
        let mut segments = self.segments.write().unwrap();
        if segments.contains_key(&id) {
            return;
        }
        let loaded = self
            .db
            .load_segments(id)
            .ok()
            .flatten()
            .unwrap_or_default()
            .into_iter()
            .map(|s| (s.segment_index, s))
            .collect();
        segments.insert(id, loaded);
    }

    pub fn drop_segments_entry(&self, id: u64) {
        self.segments.write().unwrap().remove(&id);
    }

    pub fn segments_snapshot(&self, id: u64) -> BTreeMap<i64, SegmentState> {
        self.segments
            .read()
            .unwrap()
            .get(&id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn read_segment(&self, id: u64, index: i64) -> Option<SegmentState> {
        self.segments
            .read()
            .unwrap()
            .get(&id)
            .and_then(|m| m.get(&index))
            .cloned()
    }

    pub fn replace_segments(&self, id: u64, values: BTreeMap<i64, SegmentState>) {
        self.segments.write().unwrap().insert(id, values);
    }

    /// Mutates a segment in memory; persistence is caller-controlled so this
    /// stays cheap enough to call per chunk.
    pub fn update_segment<F: FnOnce(&mut SegmentState)>(&self, id: u64, index: i64, f: F) -> bool {
        let mut segments = self.segments.write().unwrap();
        let Some(segment) = segments.get_mut(&id).and_then(|m| m.get_mut(&index)) else {
            return false;
        };
        f(segment);
        true
    }

    /// Persists segment states; failures become `EngineError::Storage`.
    pub fn save_segments_sync(&self, id: u64) -> Result<(), EngineError> {
        let segments = self.segments.write().unwrap();
        let snapshot = segments.get(&id).cloned().unwrap_or_default();
        self.db
            .save_segments(id, &snapshot)
            .map_err(|e| EngineError::Storage(format!("saving segments of {id}: {e}")))
    }

    /// Per-item temp directory holding one file per downloaded segment.
    pub fn hls_temp_dir(&self, id: u64) -> PathBuf {
        self.db.root().join(id.to_string())
    }

    /// Path that is written during the download.
    pub fn active_output_path(&self, item: &DownloadItem) -> PathBuf {
        if item.kind == DownloadKind::Video || !self.cfg.append_ext_to_incomplete {
            return item.folder.join(&item.name);
        }
        match item.name.rsplit_once('.') {
            Some((base, ext)) => item.folder.join(format!("{base}{INCOMPLETE_EXT}.{ext}")),
            None => item.folder.join(format!("{}{INCOMPLETE_EXT}", item.name)),
        }
    }

    /// Final path after completion (no suffix when the incomplete extension
    /// is configured).
    pub fn final_output_path(&self, item: &DownloadItem) -> PathBuf {
        item.folder.join(&item.name)
    }

    pub fn validate_destination(&self, item: &DownloadItem) -> Result<(), AddError> {
        std::fs::create_dir_all(&item.folder)?;
        if self.final_output_path(item).exists() {
            return Err(AddError::FileExists(
                self.final_output_path(item).display().to_string(),
            ));
        }
        Ok(())
    }

    /// Finalizes a finished download: rename of the incomplete file, status
    /// update and persistence. Part states stay in memory for progress
    /// reporting (sum of currents == size). HLS items take their size from the
    /// assembled output file.
    pub(crate) async fn finish(&self, id: u64) -> Result<(), EngineError> {
        let Some(item) = self.get_item(id).await else {
            return Err(EngineError::NotFound(id));
        };
        let kind = item.kind;
        let incomplete = self.active_output_path(&item);
        let final_path = self.final_output_path(&item);
        if incomplete != final_path {
            if incomplete.exists() || final_path.exists() {
                crate::storage::atomic_replace_file(&incomplete, &final_path)?;
            }
        }
        if kind == DownloadKind::Hls {
            if let Ok(meta) = std::fs::metadata(&final_path) {
                let len = meta.len();
                self.update_item(id, |i| i.size = Some(len)).await;
            }
            // Segment temp files are no longer
            // needed once the output is assembled.
            let _ = std::fs::remove_dir_all(self.hls_temp_dir(id));
        }
        self.set_status(id, DownloadStatus::Completed).await;
        self.update_item(id, |i| i.completed_at_ms = Some(now_ms()))
            .await;
        match kind {
            DownloadKind::Video => unreachable!("video publication uses its own gate"),
            DownloadKind::Http => {
                let _ = self.save_parts_sync(id);
            }
            DownloadKind::Hls => {
                let _ = self.save_segments_sync(id);
            }
        }
        Ok(())
    }
}

/// Multipart HTTP download engine.
#[derive(Clone)]
pub struct DownloadEngine {
    inner: Arc<Inner>,
}

#[cfg(windows)]
fn windows_tls() -> Result<rustls::ClientConfig, EngineError> {
    use rustls_platform_verifier::BuilderVerifierExt;
    let mut config = rustls::ClientConfig::builder_with_provider(rustls::crypto::ring::default_provider().into())
        .with_safe_default_protocol_versions()
        .and_then(|builder| builder.with_platform_verifier())
        .map_err(|_| EngineError::InvalidSetting("Gagal menyiapkan verifikasi TLS Windows.".into()))?
        .with_no_client_auth();
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(config)
}

#[cfg(all(test, windows))]
#[test]
#[ignore = "Live TLS only; requires explicit network permission"]
fn compare_cdn_tls() {
    use rustls::{ClientConnection, RootCertStore, client::danger::ServerCertVerifier};
    use std::net::TcpStream;
    let mut roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    let current = windows_tls().unwrap();
    let old = rustls::client::WebPkiServerVerifier::builder_with_provider(roots.into(), current.crypto_provider().clone()).build().unwrap();
    let native = rustls_platform_verifier::Verifier::new(current.crypto_provider().clone()).unwrap();
    for host in ["ee317r.cloudatacdn.com", "jm305k.cloudatacdn.com"] {
        let mut socket = TcpStream::connect((host, 443)).unwrap();
        socket.set_read_timeout(Some(std::time::Duration::from_secs(12))).unwrap();
        let mut tls = ClientConnection::new(current.clone().into(), host.try_into().unwrap()).unwrap();
        tls.complete_io(&mut socket).unwrap();
        let certs = tls.peer_certificates().unwrap();
        let verify = |verifier: &dyn ServerCertVerifier, name: &'static str| {
            verifier.verify_server_cert(&certs[0], &certs[1..], &name.try_into().unwrap(), &[], rustls::pki_types::UnixTime::now())
        };
        eprintln!("{host}: Windows OK; old {:?}", verify(old.as_ref(), host));
        assert!(verify(&native, "wrong.invalid").is_err());
    }
}

impl DownloadEngine {
    /// Boots the engine, loading persisted downloads. Items found in the
    /// runtime-only `Downloading` state (i.e. the process died mid-download)
    /// are demoted to `Paused`: booting recreates non-completed jobs without
    /// transferring data.
    pub fn new(db_root: impl Into<PathBuf>, cfg: EngineConfig) -> Result<Self, EngineError> {
        let db = DownloadDb::open(db_root)
            .map_err(|e| EngineError::Storage(format!("opening download db: {e}")))?;
        let (events, _rx) = broadcast::channel(1024);

        let builder = reqwest::Client::builder();
        #[cfg(windows)]
        let builder = builder.use_preconfigured_tls(windows_tls()?);
        let client = builder
            .user_agent(concat!("rdm/", env!("CARGO_PKG_VERSION")))
            .redirect(crate::redirect::policy())
            .referer(false)
            .build()
            .map_err(EngineError::Request)?;

        let stored_queue = db
            .load_queue()
            .map_err(|e| EngineError::Storage(format!("loading queue: {e}")))?;
        let enabled = stored_queue.as_ref().is_none_or(|q| q.order.is_empty());
        let queue_settings = stored_queue.unwrap_or(QueueSettings {
            order: Vec::new(),
            max_active: 3,
            default_threads: cfg.default_threads.clamp(1, 32),
        });
        validate_limits(queue_settings.max_active, queue_settings.default_threads)?;

        let engine = DownloadEngine {
            inner: Arc::new(Inner {
                cfg,
                db,
                client,
                events,
                admission: TokioMutex::new(Admission {
                    settings: queue_settings,
                    enabled,
                    tokens: HashMap::new(),
                    removing: Default::default(),
                    last_error: None,
                    shutting_down: false,
                }),
                add_lock: TokioMutex::new(()),
                items: TokioRwLock::new(HashMap::new()),
                parts: StdRwLock::new(HashMap::new()),
                segments: StdRwLock::new(HashMap::new()),
            }),
        };
        engine.boot_items();
        Ok(engine)
    }

    fn boot_items(&self) {
        let items = match self.inner.db.list_items() {
            Ok(items) => items,
            Err(e) => {
                eprintln!("rdm: failed to load items: {e}");
                return;
            }
        };
        let mut map = HashMap::new();
        for mut item in items {
            if matches!(
                item.status,
                DownloadStatus::Downloading | DownloadStatus::Queued
            ) {
                item.status = DownloadStatus::Paused;
                if let Err(e) = self.inner.db.save_item(&item) {
                    eprintln!("rdm: failed to persist item {}: {e}", item.id);
                }
            }
            map.insert(item.id, item);
        }
        if let Ok(mut guard) = self.inner.items.try_write() {
            *guard = map;
        } else {
            let mut guard = self.inner.items.blocking_write();
            *guard = map;
        }
    }

    pub fn review_video(&self, url: String) -> Result<(), String> {
        crate::video_metadata::validate_page_url(&url).map_err(str::to_owned)?;
        self.inner.events.send(EngineEvent::VideoReview(url)).map(|_| ()).map_err(|_| "Buka aplikasi RDM terlebih dahulu.".into())
    }

    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.inner.events.subscribe()
    }

    pub fn config(&self) -> &EngineConfig {
        &self.inner.cfg
    }

    pub fn db(&self) -> &DownloadDb {
        &self.inner.db
    }

    pub async fn add(&self, req: NewDownload) -> Result<u64, AddError> {
        self.add_with_policy(req, ConflictPolicy::Reject).await
    }

    pub async fn add_with_policy(
        &self,
        req: NewDownload,
        policy: ConflictPolicy,
    ) -> Result<u64, AddError> {
        if req.kind == DownloadKind::Video {
            return Err(AddError::Storage(
                "Pilih kualitas video terlebih dahulu.".into(),
            ));
        }
        self.insert_download(req, policy, None, None).await
    }

    pub async fn add_video(
        &self,
        req: NewDownload,
        format: String,
        policy: ConflictPolicy,
    ) -> Result<u64, AddError> {
        crate::video_metadata::validate_page_url(&req.url)
            .map_err(|e| AddError::Storage(e.into()))?;
        if req.kind != DownloadKind::Video
            || !req.headers.is_empty()
            || policy == ConflictPolicy::Replace
            || (format != crate::video_metadata::MP3 && !crate::video_metadata::safe_id(&format))
            || !req.folder.is_absolute()
            || req.name.as_deref().is_none_or(|n| n.trim().is_empty())
        {
            return Err(AddError::Storage(
                "Pilihan video atau lokasi tujuan tidak valid.".into(),
            ));
        }
        self.insert_download(req, policy, Some(format), None).await
    }

    /// Adds a file that answers a submitted form. The form is sent once per start:
    /// never probed, split or retried, because sending it again may repeat an action.
    pub async fn add_form(
        &self,
        req: NewDownload,
        body: String,
        policy: ConflictPolicy,
    ) -> Result<u64, AddError> {
        let unnamed = req.name.as_deref().is_none_or(|n| n.trim().is_empty());
        if req.kind != DownloadKind::Http || body.len() > 1024 * 1024 {
            return Err(AddError::Storage("Formulir ini tidak didukung.".into()));
        }
        if policy == ConflictPolicy::Replace && unnamed {
            return Err(AddError::Storage("Isi nama file sebelum menimpa.".into()));
        }
        let form = FormRequest { body: Some(body.into()) };
        self.insert_download(req, policy, None, Some(form)).await
    }

    async fn insert_download(
        &self,
        req: NewDownload,
        policy: ConflictPolicy,
        video_format: Option<String>,
        form: Option<FormRequest>,
    ) -> Result<u64, AddError> {
        // Serialize name selection and insertion across GUI/RPC callers.
        let _add_guard = self.inner.add_lock.lock().await;
        if self.inner.admission.lock().await.shutting_down {
            return Err(AddError::Storage(EngineError::ShuttingDown.to_string()));
        }
        let url =
            reqwest::Url::parse(&req.url).map_err(|_| AddError::InvalidUrl(req.url.clone()))?;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
            return Err(AddError::InvalidUrl(req.url.clone()));
        }
        // Resolve the actual replacement target before deleting any old data.
        // Otherwise a later Content-Disposition rename loses the approved policy.
        let resolve_replacement_name = policy == ConflictPolicy::Replace
            && req.kind == DownloadKind::Http
            && req.name.as_deref().map(str::trim).unwrap_or("").is_empty();
        let server_name = if resolve_replacement_name {
            crate::probe::probe(&self.inner.client, url.as_str(), &req.headers)
                .await
                .map_err(|error| AddError::Storage(error.to_string()))?
                .filename
        } else {
            None
        };
        let base: String = match req.name.as_deref() {
            Some(n) if !n.trim().is_empty() => n.trim().to_owned(),
            _ => server_name
                .or_else(|| suggested_name_from_url(&req.url))
                .unwrap_or_else(|| "download".to_owned()),
        };
        let name = sanitize_name(&base);

        let mut seed = DownloadItem {
            id: 0,
            url: url.to_string(),
            kind: req.kind,
            video_format,
            video_bytes: 0,
            headers: req.headers,
            form,
            folder: req.folder,
            name,
            resolve_server_name: req.kind == DownloadKind::Http
                && !resolve_replacement_name
                && req.name.as_deref().map(str::trim).unwrap_or("").is_empty(),
            number_server_name_conflicts: policy == ConflictPolicy::Numbered,
            size: None,
            duration: None,
            etag: None,
            status: DownloadStatus::Paused,
            last_error: None,
            threads: None,
            created_at_ms: now_ms(),
            completed_at_ms: None,
        };

        let base_name = seed.name.clone();
        let mut suffix = 0u32;
        loop {
            let existing = self
                .items()
                .await
                .into_iter()
                .find(|i| same_destination(i, &seed));
            let occupied = existing.is_some()
                || self.inner.final_output_path(&seed).exists()
                || self.inner.active_output_path(&seed).exists();
            if !occupied {
                break;
            }
            match policy {
                ConflictPolicy::Reject => {
                    return Err(AddError::FileExists(
                        self.inner.final_output_path(&seed).display().to_string(),
                    ))
                }
                ConflictPolicy::Numbered => {
                    suffix = suffix
                        .checked_add(1)
                        .ok_or_else(|| AddError::Storage("Tidak ada nama file kosong".into()))?;
                    seed.name = numbered_name(&base_name, suffix);
                }
                ConflictPolicy::Replace => {
                    if let Some(old) = existing {
                        if old.status == DownloadStatus::Downloading {
                            return Err(AddError::Storage(
                                "Unduhan tujuan sedang berjalan. Jeda dulu sebelum menimpa.".into(),
                            ));
                        }
                        self.remove(old.id, true)
                            .await
                            .map_err(|e| AddError::Storage(e.to_string()))?;
                    }
                    for path in [
                        self.inner.final_output_path(&seed),
                        self.inner.active_output_path(&seed),
                    ] {
                        match std::fs::remove_file(path) {
                            Ok(()) => {}
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                            Err(e) => return Err(AddError::Io(e)),
                        }
                    }
                    break;
                }
            }
        }
        self.inner.validate_destination(&seed)?;
        let mut item = seed.clone();
        let id = self.inner.db.insert_item(seed).map_err(AddError::Io)?;
        item.id = id;

        self.inner.items.write().await.insert(id, item);
        self.inner.emit(EngineEvent::ItemAdded { id });

        if req.start {
            self.start(id)
                .await
                .map_err(|e| AddError::Storage(e.to_string()))?;
        }
        Ok(id)
    }

    /// Admit through the shared FIFO. Restored queues require `start_queue`.
    pub async fn start(&self, id: u64) -> Result<bool, EngineError> {
        let mut admission = self.inner.admission.lock().await;
        if admission.shutting_down {
            return Err(EngineError::ShuttingDown);
        }
        if admission.removing.contains(&id) {
            return Err(EngineError::Removing(id));
        }
        if admission.tokens.contains_key(&id) || admission.settings.order.contains(&id) {
            return Ok(false);
        }
        let Some(item) = self.inner.get_item(id).await else {
            return Err(EngineError::NotFound(id));
        };
        if item.status == DownloadStatus::Completed {
            return Ok(false);
        }

        let mut next = admission.settings.clone();
        next.order.push(id);
        self.inner.db.save_queue(&next)?;
        admission.settings = next;
        self.inner.set_status(id, DownloadStatus::Queued).await;
        drop(admission);
        self.inner.dispatch().await?;
        Ok(true)
    }

    /// Requests a pause. Returns whether a running job was cancelled.
    pub async fn pause(&self, id: u64) -> bool {
        match self.pause_checked(id).await {
            Ok(changed) => changed,
            Err(e) => {
                eprintln!("rdm: pause {id}: {e}");
                false
            }
        }
    }

    pub async fn pause_checked(&self, id: u64) -> Result<bool, EngineError> {
        let mut admission = self.inner.admission.lock().await;
        let changed = admission.settings.order.contains(&id) || admission.tokens.contains_key(&id);
        if !changed {
            return Ok(false);
        }
        let mut next = admission.settings.clone();
        next.order.retain(|entry| *entry != id);
        if next != admission.settings {
            self.inner.db.save_queue(&next)?;
            admission.settings = next;
        }
        if let Some(token) = admission.tokens.get(&id) {
            token.cancel();
        } else if changed {
            self.inner.set_status(id, DownloadStatus::Paused).await;
        }
        Ok(changed)
    }

    pub async fn remove(&self, id: u64, delete_file: bool) -> Result<(), EngineError> {
        {
            let mut admission = self.inner.admission.lock().await;
            if !admission.removing.insert(id) {
                return Err(EngineError::Removing(id));
            }
        }
        let result = self.remove_inner(id, delete_file).await;
        self.inner.admission.lock().await.removing.remove(&id);
        result
    }

    async fn remove_inner(&self, id: u64, delete_file: bool) -> Result<(), EngineError> {
        self.pause_checked(id).await?;
        self.wait_until_idle(id).await;
        let item = self.inner.get_item(id).await;

        self.inner
            .db
            .delete_item(id)
            .map_err(|e| EngineError::Storage(format!("removing item {id}: {e}")))?;
        self.inner.items.write().await.remove(&id);
        self.inner.drop_parts_entry(id);
        self.inner.drop_segments_entry(id);

        if delete_file {
            if let Some(item) = item {
                if item.kind != DownloadKind::Video || item.status == DownloadStatus::Completed {
                    for path in [
                        self.inner.final_output_path(&item),
                        self.inner.active_output_path(&item),
                    ] {
                        match std::fs::remove_file(&path) {
                            Ok(()) => {}
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                            Err(e) => return Err(EngineError::Io(e)),
                        }
                    }
                }
            }
        }

        // Segment temp files are internal state; remove them with the item.
        match std::fs::remove_dir_all(self.inner.hls_temp_dir(id)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(EngineError::Io(e)),
        }
        self.inner.emit(EngineEvent::ItemRemoved { id });
        Ok(())
    }

    pub async fn item(&self, id: u64) -> Option<DownloadItem> {
        self.inner.get_item(id).await
    }

    pub async fn items(&self) -> Vec<DownloadItem> {
        self.inner.items_snapshot().await
    }

    pub async fn is_running(&self, id: u64) -> bool {
        self.inner.admission.lock().await.tokens.contains_key(&id)
    }

    pub async fn queue(&self) -> QueueSnapshot {
        let admission = self.inner.admission.lock().await;
        let mut active: Vec<_> = admission.tokens.keys().copied().collect();
        active.sort_unstable();
        QueueSnapshot {
            settings: admission.settings.clone(),
            running: admission.enabled,
            active,
            last_error: admission.last_error.clone(),
            shutting_down: admission.shutting_down,
        }
    }

    pub async fn configure_queue(
        &self,
        max_active: u32,
        default_threads: u32,
    ) -> Result<(), EngineError> {
        validate_limits(max_active, default_threads)?;
        let mut admission = self.inner.admission.lock().await;
        if admission.shutting_down {
            return Err(EngineError::ShuttingDown);
        }
        let mut next = admission.settings.clone();
        next.max_active = max_active;
        next.default_threads = default_threads;
        self.inner.db.save_queue(&next)?;
        admission.settings = next;
        drop(admission);
        self.inner.dispatch().await?;
        Ok(())
    }

    pub async fn reorder_queue(&self, order: Vec<u64>) -> Result<(), EngineError> {
        let mut admission = self.inner.admission.lock().await;
        if admission.shutting_down {
            return Err(EngineError::ShuttingDown);
        }
        let mut expected = admission.settings.order.clone();
        let mut supplied = order.clone();
        expected.sort_unstable();
        supplied.sort_unstable();
        if expected != supplied {
            return Err(EngineError::InvalidSetting(
                "queue order must contain each admitted ID exactly once".into(),
            ));
        }
        let mut next = admission.settings.clone();
        next.order = order;
        self.inner.db.save_queue(&next)?;
        admission.settings = next;
        Ok(())
    }

    pub async fn start_queue(&self) -> Result<(), EngineError> {
        let mut admission = self.inner.admission.lock().await;
        if admission.shutting_down {
            return Err(EngineError::ShuttingDown);
        }
        admission.enabled = true;
        admission.last_error = None;
        drop(admission);
        self.inner.dispatch().await
    }

    /// Stop admission and request cooperative pauses, retaining FIFO membership.
    pub async fn pause_queue(&self) {
        let mut admission = self.inner.admission.lock().await;
        admission.enabled = false;
        for token in admission.tokens.values() {
            token.cancel();
        }
    }

    pub async fn shutdown(&self) {
        {
            let _add_guard = self.inner.add_lock.lock().await;
            let mut admission = self.inner.admission.lock().await;
            admission.shutting_down = true;
            admission.enabled = false;
            for token in admission.tokens.values() {
                token.cancel();
            }
        }
        loop {
            if self.inner.admission.lock().await.tokens.is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }

    pub async fn set_connections(&self, id: u64, threads: Option<u32>) -> Result<(), EngineError> {
        if threads.is_some_and(|n| !(1..=32).contains(&n)) {
            return Err(EngineError::InvalidSetting(
                "connections must be 1..=32".into(),
            ));
        }
        let admission = self.inner.admission.lock().await;
        if admission.shutting_down {
            return Err(EngineError::ShuttingDown);
        }
        if admission.tokens.contains_key(&id) || admission.removing.contains(&id) {
            return Err(EngineError::InvalidSetting(
                "pause and wait for the worker before changing connections".into(),
            ));
        }
        let mut items = self.inner.items.write().await;
        let mut item = items.get(&id).cloned().ok_or(EngineError::NotFound(id))?;
        item.threads = threads;
        self.inner.db.save_item(&item)?;
        items.insert(id, item);
        Ok(())
    }

    /// Blocks until the job for `id` is no longer running (for tests).
    pub async fn wait_until_idle(&self, id: u64) {
        loop {
            if !self.is_running(id).await {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }

    pub fn progress(&self, id: u64) -> Option<OwnedProgress> {
        let items = self.inner.items.try_read().ok()?;
        let item = items.get(&id)?;
        let downloaded = match item.kind {
            DownloadKind::Video => item.size.unwrap_or(item.video_bytes),
            DownloadKind::Http => self
                .inner
                .parts
                .read()
                .unwrap()
                .get(&id)
                .map(|m| m.values().map(|p| p.current.saturating_sub(p.from)).sum())
                .unwrap_or(0),
            DownloadKind::Hls => self
                .inner
                .segments
                .read()
                .unwrap()
                .get(&id)
                .map(|m| {
                    m.values()
                        .map(|s| {
                            if s.completed {
                                s.length.unwrap_or(s.current)
                            } else {
                                s.current
                            }
                        })
                        .sum()
                })
                .unwrap_or(0),
        };
        Some(OwnedProgress {
            id,
            downloaded,
            total: item.size,
        })
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn validate_limits(max_active: u32, default_threads: u32) -> Result<(), EngineError> {
    if !(1..=32).contains(&max_active) || !(1..=32).contains(&default_threads) {
        return Err(EngineError::InvalidSetting(
            "active jobs and connections must be 1..=32".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    use tokio::sync::oneshot;

    fn test_dir(label: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "rdm-lifecycle-{}-{stamp}-{label}",
            std::process::id()
        ))
    }

    #[tokio::test]
    async fn video_queue_preserves_selection_and_never_deletes_unpublished_file() {
        let dir = test_dir("video-queue");
        let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
        let req = NewDownload {
            url: "https://example.invalid/watch".into(),
            folder: dir.join("files"),
            name: Some("clip.mp4".into()),
            headers: Default::default(),
            kind: DownloadKind::Video,
            start: false,
        };
        assert!(engine.add(req.clone()).await.is_err());
        assert!(engine
            .add_video(req.clone(), "18".into(), ConflictPolicy::Replace)
            .await
            .is_err());
        let id = engine
            .add_video(req.clone(), "18".into(), ConflictPolicy::Reject)
            .await
            .unwrap();
        drop(engine);
        let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
        let item = engine.inner.get_item(id).await.unwrap();
        assert_eq!(item.video_format.as_deref(), Some("18"));
        assert_eq!(item.status, DownloadStatus::Paused);
        let path = req.folder.join("clip.mp4");
        std::fs::write(&path, b"unrelated").unwrap();
        engine.remove(id, true).await.unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"unrelated");
        drop(engine);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(all(windows, feature = "windows"))]
    #[tokio::test]
    #[ignore = "online Windows Sandbox only, verified tools next to test binary"]
    async fn sandbox_video_real_queue() {
        let dir = test_dir("real-video");
        let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
        let url = std::env::var("RDM_QA_VIDEO_URL").unwrap();
        let exe = crate::video_probe::bundled_executable(
            std::env::current_exe().unwrap().parent().unwrap(),
        );
        let _files = crate::video_probe::verify_bundle(&exe).unwrap();
        let data = crate::video_probe::probe(&exe, &url).await.unwrap();
        let height = std::env::var("RDM_QA_HEIGHT").ok().map(|s| s.parse::<u32>().unwrap());
        let f = data
            .formats
            .iter()
            .filter(|f| f.audio_only == (height == Some(0)))
            .filter(|f| f.audio_only || height.is_none() || f.height == height)
            .filter(|f| crate::video_metadata::select_format(&data, &f.id, true).is_ok())
            .min_by_key(|f| (f.has_audio, f.height.unwrap_or_default()))
            .unwrap();
        let mp3 = std::env::var_os("RDM_QA_MP3").is_some();
        let ext = if mp3 {
            "mp3"
        } else if f.has_audio {
            f.extension.as_str()
        } else {
            "mkv"
        };
        let req = NewDownload {
            url,
            folder: dir.join("files"),
            name: Some(format!("clip.{ext}")),
            headers: Default::default(),
            kind: DownloadKind::Video,
            start: false,
        };
        let id = engine
            .add_video(req, if mp3 { crate::video_metadata::MP3.into() } else { f.id.clone() }, ConflictPolicy::Reject)
            .await
            .unwrap();
        engine.start(id).await.unwrap();
        engine.start_queue().await.unwrap();
        engine.wait_until_idle(id).await;
        let item = engine.inner.get_item(id).await.unwrap();
        assert_eq!(
            item.status,
            DownloadStatus::Completed,
            "{:?}",
            item.last_error
        );
        assert!(item.folder.join(&item.name).metadata().unwrap().len() > 0);
        assert_eq!(std::fs::read_dir(&item.folder).unwrap().count(), 1);
        println!("Verified {} {} bytes", ext, item.size.unwrap());
    }

    async fn queued(engine: &DownloadEngine, name: &str) -> u64 {
        engine
            .add(NewDownload {
                url: "http://127.0.0.1:1/file".into(),
                folder: engine.db().root().join("files"),
                name: Some(name.into()),
                headers: BTreeMap::new(),
                kind: DownloadKind::Http,
                start: true,
            })
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn cancelled_worker_holds_slot_until_cleanup_finishes() {
        let dir = test_dir("held-slot");
        let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
        engine.configure_queue(1, 1).await.unwrap();
        engine.pause_queue().await;
        let first = queued(&engine, "first.bin").await;
        let second = queued(&engine, "second.bin").await;
        let token = CancellationToken::new();
        engine
            .inner
            .admission
            .lock()
            .await
            .tokens
            .insert(first, token.clone());
        let (paused_tx, paused_rx) = oneshot::channel();
        let (cleanup_tx, cleanup_rx) = oneshot::channel();
        let inner = engine.inner.clone();
        let worker = tokio::spawn(async move {
            token.cancelled().await;
            inner.set_status(first, DownloadStatus::Paused).await;
            let _ = paused_tx.send(());
            let _ = cleanup_rx.await;
        });
        let supervisor = tokio::spawn(engine.inner.clone().supervise_worker(first, worker));
        engine.pause_queue().await;
        paused_rx.await.unwrap();
        engine.start_queue().await.unwrap();
        let held = engine.queue().await.active == vec![first]
            && engine.item(second).await.unwrap().status == DownloadStatus::Queued;
        let rejected = engine.set_connections(first, Some(2)).await.is_err();
        assert!(!engine.start(first).await.unwrap());
        engine.pause_queue().await;
        cleanup_tx.send(()).unwrap();
        supervisor.await.unwrap();
        assert!(engine.queue().await.active.is_empty());
        assert_eq!(engine.queue().await.settings.order, vec![first, second]);
        engine.shutdown().await;
        std::fs::remove_dir_all(dir).unwrap();
        assert!(
            held && rejected,
            "a Paused status cannot release a still-cleaning worker's slot"
        );
    }

    #[tokio::test]
    async fn removal_waits_for_delayed_worker_and_blocks_late_starts() {
        let dir = test_dir("remove-delayed");
        let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
        engine.pause_queue().await;
        let id = queued(&engine, "out.bin").await;
        let item = engine.item(id).await.unwrap();
        let output = engine.inner.active_output_path(&item);
        std::fs::write(&output, b"incomplete").unwrap();
        let token = CancellationToken::new();
        engine
            .inner
            .admission
            .lock()
            .await
            .tokens
            .insert(id, token.clone());
        let (paused_tx, paused_rx) = oneshot::channel();
        let (cleanup_tx, cleanup_rx) = oneshot::channel();
        let inner = engine.inner.clone();
        let worker_output = output.clone();
        let worker = tokio::spawn(async move {
            token.cancelled().await;
            inner.set_status(id, DownloadStatus::Paused).await;
            let _ = paused_tx.send(());
            let _ = cleanup_rx.await;
            tokio::fs::write(worker_output, b"last worker write")
                .await
                .unwrap();
        });
        let supervisor = tokio::spawn(engine.inner.clone().supervise_worker(id, worker));
        let remover_engine = engine.clone();
        let remover = tokio::spawn(async move { remover_engine.remove(id, true).await });
        paused_rx.await.unwrap();
        let waited = !remover.is_finished() && output.exists();
        let rejected = matches!(engine.start(id).await, Err(EngineError::Removing(_)));
        cleanup_tx.send(()).unwrap();
        supervisor.await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), remover)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        let removed = engine.item(id).await.is_none()
            && !output.exists()
            && engine.db().load_item(id).unwrap().is_none();
        engine.shutdown().await;
        std::fs::remove_dir_all(dir).unwrap();
        assert!(
            waited && rejected && removed,
            "removal must await writes and reject re-admission until deletion completes"
        );
    }
}
