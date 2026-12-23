//! BitTorrent is kept separate from HTTP and opened only after explicit consent.

mod destination;
pub mod journal;
pub mod resume;
pub mod source;
mod storage;
pub mod transfer;
#[cfg(test)]
mod transfer_tests;

use std::{path::PathBuf, sync::Arc, time::Duration};

use anyhow::{bail, Context, Result};
use librqbit::storage::StorageFactoryExt;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, ManagedTorrent, Session, SessionOptions,
    TorrentStats,
};
pub use librqbit::TorrentStatsState;
use transfer::{TransferPolicy, UploadCounter};

pub type ManagedTorrentHandle = Arc<ManagedTorrent>;

/// Uploads can occur while downloading, even when post-completion seeding is off.
pub const PRIVACY_NOTICE: &str = "BitTorrent membagikan alamat IP kepada peer dan dapat mengunggah data selama unduhan. Seeding setelah selesai nonaktif secara bawaan.";

pub const MAX_TORRENT_FILES: usize = 4096;
pub const MAX_TORRENT_DIRECTORIES: usize = 4096;
pub const MAX_PATH_COMPONENTS: usize = 32;

fn validate_component(component: &str) -> Result<()> {
    let stem = component
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    if component.encode_utf16().count() > 255
        || component.is_empty()
        || component == "."
        || component == ".."
        || component.ends_with(['.', ' '])
        || component
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
    {
        bail!("Nama file torrent tidak aman untuk Windows");
    }
    Ok(())
}

fn validate_paths(paths: impl IntoIterator<Item = Vec<String>>) -> Result<()> {
    let mut files = std::collections::HashSet::new();
    let mut directories = std::collections::HashSet::new();
    for (file_index, components) in paths.into_iter().enumerate() {
        if file_index >= MAX_TORRENT_FILES {
            bail!("Torrent melebihi batas 4096 file");
        }
        if components.len() > MAX_PATH_COMPONENTS {
            bail!("Path torrent melebihi batas 32 komponen");
        }
        if components.is_empty() {
            bail!("Path file torrent kosong");
        }
        let mut path = String::new();
        for (index, component) in components.iter().enumerate() {
            validate_component(component)?;
            if index > 0 {
                path.push('/');
            }
            path.push_str(&component.to_lowercase());
            if index + 1 < components.len() {
                if files.contains(&path) {
                    bail!("Path file dan folder torrent berbenturan");
                }
                directories.insert(path.clone());
                if directories.len() > MAX_TORRENT_DIRECTORIES {
                    bail!("Torrent melebihi batas 4096 folder");
                }
            }
        }
        if directories.contains(&path) || !files.insert(path) {
            bail!("Path torrent duplikat atau berbenturan pada Windows");
        }
    }
    Ok(())
}

fn validate_selection(files: &[usize], count: usize) -> Result<()> {
    let unique: std::collections::HashSet<_> = files.iter().copied().collect();
    if files.is_empty() || unique.len() != files.len() || files.iter().any(|&index| index >= count)
    {
        bail!("Pilihan file torrent tidak valid atau duplikat");
    }
    Ok(())
}

fn validate_metadata_paths(info: &librqbit::ValidatedTorrentMetaV1Info<impl AsRef<[u8]>>) -> Result<()> {
    if info.iter_file_details().any(|file| file.attrs().symlink || file.symlink_path.is_some()) {
        bail!("Metadata symlink torrent tidak didukung");
    }
    validate_paths(info.iter_file_details().map(|file| {
        file.filename.iter_components().map(|part| part.to_string()).collect()
    }))
}

/// Validate manual peer input before opening or replacing a network session.
pub fn validate_peers(peers: &[std::net::SocketAddr]) -> Result<()> {
    if peers.len() > 128
        || peers.iter().any(|peer| {
            peer.port() == 0 || peer.ip().is_unspecified() || peer.ip().is_multicast()
        })
    {
        bail!("Daftar peer melebihi batas atau berisi alamat tidak valid");
    }
    Ok(())
}

pub struct TorrentBackend {
    session: Arc<Session>,
    destinations: std::sync::Mutex<Vec<destination::DestinationGuard>>,
    monitors: std::sync::Mutex<std::collections::HashMap<usize, tokio::task::JoinHandle<()>>>,
    records: std::sync::Mutex<std::collections::HashMap<usize, TorrentRecord>>,
}

struct TorrentRecord {
    checkpoint_version: u32,
    bytes: Vec<u8>,
    selected: Vec<usize>,
    storage: storage::StorageControl,
    handle: std::sync::Weak<ManagedTorrent>,
    journal: Option<PathBuf>,
    folder: PathBuf,
    policy: TransferPolicy,
    uploads: Arc<std::sync::Mutex<UploadCounter>>,
}

impl TorrentBackend {
    /// No session, DHT, or peer connection is created before the caller consents.
    pub async fn open(folder: PathBuf, consent: bool) -> Result<Self> {
        if !consent {
            bail!("Persetujuan jaringan BitTorrent diperlukan");
        }
        if !folder.is_absolute() {
            bail!("Folder torrent harus absolut");
        }
        let session = Session::new_with_opts(
            folder,
            SessionOptions {
                dht: None,
                disable_local_service_discovery: true,
                ..Default::default()
            },
        )
        .await?;
        Ok(Self {
            session,
            destinations: Default::default(),
            monitors: Default::default(),
            records: Default::default(),
        })
    }

    /// Inspect torrent bytes without starting a transfer or writing payload files.
    pub async fn inspect(&self, bytes: Vec<u8>) -> Result<librqbit::ListOnlyResponse> {
        if bytes.is_empty() || bytes.len() > 16 * 1024 * 1024 {
            bail!("Metadata torrent kosong atau melebihi 16 MiB");
        }
        match self
            .session
            .add_torrent(
                AddTorrent::from_bytes(bytes),
                Some(AddTorrentOptions {
                    list_only: true,
                    disable_trackers: true,
                    ..Default::default()
                }),
            )
            .await?
        {
            AddTorrentResponse::ListOnly(metadata) => {
                validate_metadata_paths(&metadata.info)?;
                Ok(metadata)
            }
            _ => bail!("Respons metadata torrent tidak sesuai"),
        }
    }

    pub async fn inspect_url(
        &self,
        url: &str,
        consent: bool,
    ) -> Result<librqbit::ListOnlyResponse> {
        self.inspect(source::fetch_metadata(url, consent).await?)
            .await
    }

    /// Metadata exchange may reveal IP addresses. Payload is never started here.
    pub async fn inspect_magnet(
        &self,
        magnet: &str,
        consent: bool,
    ) -> Result<librqbit::ListOnlyResponse> {
        if !consent {
            bail!("Persetujuan resolusi metadata magnet diperlukan");
        }
        if !magnet.starts_with("magnet:?") || magnet.len() > 16 * 1024 {
            bail!("Magnet tidak valid atau melebihi 16 KiB");
        }
        let response = tokio::time::timeout(
            Duration::from_secs(60),
            self.session.add_torrent(
                AddTorrent::from_url(magnet),
                Some(AddTorrentOptions {
                    list_only: true,
                    paused: true,
                    ..Default::default()
                }),
            ),
        )
        .await
        .context("Resolusi magnet melewati batas 60 detik")?
        .map_err(|_| anyhow::anyhow!("Resolusi metadata magnet gagal"))?;
        match response {
            AddTorrentResponse::ListOnly(metadata) => {
                self.inspect(metadata.torrent_bytes.to_vec()).await
            }
            _ => bail!("Resolusi magnet tidak menghasilkan metadata inspeksi"),
        }
    }

    /// Capture only after the prior session and all its handles have been dropped.
    /// Capture an existing legacy payload layout (version 1), including unselected files.
    /// Managed transfers must use `capture_checkpoint` to retain their storage layout and policy.
    pub async fn checkpoint(
        &self,
        bytes: Vec<u8>,
        folder: &std::path::Path,
        selected: Vec<usize>,
    ) -> Result<resume::TorrentCheckpoint> {
        let metadata = self.inspect(bytes.clone()).await?;
        let count = metadata.info.iter_file_details().count();
        validate_selection(&selected, count)?;
        let paths = metadata
            .info
            .iter_file_details()
            .filter(|file| !file.attrs().padding)
            .map(|file| {
                file.filename
                    .iter_components()
                    .map(|part| part.to_string())
                    .collect::<PathBuf>()
            })
            .collect::<Vec<_>>();
        resume::TorrentCheckpoint::new(
            bytes,
            selected,
            resume::ResumeReceipt::capture(folder, &paths)?,
        )
    }

    /// Restore and rehash locally. Tracker requests wait for explicit start.
    pub async fn restore_paused(
        &self,
        checkpoint: resume::TorrentCheckpoint,
        folder: PathBuf,
    ) -> Result<ManagedTorrentHandle> {
        self.restore_with_peers_paused(checkpoint, folder, Vec::new(), false)
            .await
    }

    /// Optional peers require consent but remain disconnected until explicit start.
    pub async fn restore_with_peers_paused(
        &self,
        checkpoint: resume::TorrentCheckpoint,
        folder: PathBuf,
        peers: Vec<std::net::SocketAddr>,
        consent: bool,
    ) -> Result<ManagedTorrentHandle> {
        checkpoint.policy.validate()?;
        if !peers.is_empty() && !consent {
            bail!("Persetujuan koneksi peer diperlukan untuk melanjutkan torrent");
        }
        validate_peers(&peers)?;
        let metadata = self.inspect(checkpoint.metadata.clone()).await?;
        validate_selection(
            &checkpoint.selected,
            metadata.info.iter_file_details().count(),
        )?;
        let layout = metadata
            .info
            .iter_file_details()
            .enumerate()
            .filter(|(_, file)| !file.attrs().padding)
            .map(|(index, file)| {
                (checkpoint.storage_path(&file, index), file.len)
            })
            .collect::<Vec<_>>();
        checkpoint.receipt.matches_layout(&layout)?;
        let control = storage::StorageControl::default();
        let mut record = TorrentRecord {
            checkpoint_version: checkpoint.version,
            bytes: checkpoint.metadata.clone(),
            selected: checkpoint.selected.clone(),
            storage: control.clone(),
            handle: Default::default(),
            journal: None,
            folder: folder.clone(),
            policy: checkpoint.policy,
            uploads: Arc::new(std::sync::Mutex::new(UploadCounter {
                total: checkpoint.uploaded_bytes,
                live_observed: 0,
            })),
        };
        let guard = destination::DestinationGuard::lock(&folder)?;
        let handle = self
            .session
            .add_torrent(
                AddTorrent::from_bytes(checkpoint.metadata),
                Some(AddTorrentOptions {
                    paused: true,
                    only_files: Some(checkpoint.selected),
                    ratelimits: checkpoint.policy.limits(),
                    overwrite: false,
                    initial_peers: Some(peers),
                    output_folder: Some(
                        folder
                            .to_str()
                            .context("Path folder bukan UTF-8")?
                            .to_owned(),
                    ),
                    storage_factory: Some(
                        storage::GuardedStorageFactory(folder, Some(checkpoint.receipt), control,
                            (checkpoint.version == 2).then_some(record.selected.clone()))
                            .boxed(),
                    ),
                    ..Default::default()
                }),
            )
            .await?
            .into_handle()
            .context("Torrent resume tidak ditambahkan")?;
        handle.wait_until_initialized().await?;
        self.destinations.lock().unwrap().push(guard);
        record.handle = Arc::downgrade(&handle);
        self.records
            .lock()
            .unwrap()
            .insert(Arc::as_ptr(&handle) as usize, record);
        Ok(handle)
    }

    /// A fresh empty directory avoids implicit replacement of existing user files.
    pub async fn add(
        &self,
        bytes: Vec<u8>,
        folder: PathBuf,
        files: Vec<usize>,
    ) -> Result<ManagedTorrentHandle> {
        self.add_with_policy(bytes, folder, files, TransferPolicy::default()).await
    }

    pub async fn add_with_policy(
        &self,
        bytes: Vec<u8>,
        folder: PathBuf,
        files: Vec<usize>,
        policy: TransferPolicy,
    ) -> Result<ManagedTorrentHandle> {
        self.add_configured(bytes, folder, files, None, policy).await
    }

    #[cfg(test)]
    async fn add_with_peers(
        &self,
        bytes: Vec<u8>,
        folder: PathBuf,
        files: Vec<usize>,
        peers: Option<Vec<std::net::SocketAddr>>,
    ) -> Result<ManagedTorrentHandle> {
        self.add_configured(bytes, folder, files, peers, TransferPolicy::default()).await
    }

    async fn add_configured(
        &self,
        bytes: Vec<u8>,
        folder: PathBuf,
        files: Vec<usize>,
        peers: Option<Vec<std::net::SocketAddr>>,
        policy: TransferPolicy,
    ) -> Result<ManagedTorrentHandle> {
        policy.validate()?;
        let metadata = self.inspect(bytes.clone()).await?;
        let count = metadata.info.iter_file_details().count();
        validate_selection(&files, count)?;
        let paths = metadata.info.iter_file_details().map(|file| file.filename.iter_components()
            .map(|part| part.to_string()).collect::<PathBuf>()).collect::<Vec<_>>();
        storage::validate_support_namespace(paths.iter().map(|path| path.as_path()))?;
        let guard = destination::DestinationGuard::acquire(&folder)?;
        let control = storage::StorageControl::default();
        let mut record = TorrentRecord {
            checkpoint_version: 2,
            bytes: bytes.clone(),
            selected: files.clone(),
            storage: control.clone(),
            handle: Default::default(),
            journal: None,
            folder: folder.clone(),
            policy,
            uploads: Default::default(),
        };
        let handle = self
            .session
            .add_torrent(
                AddTorrent::from_bytes(bytes),
                Some(AddTorrentOptions {
                    paused: true,
                    only_files: Some(files.clone()),
                    ratelimits: policy.limits(),
                    overwrite: false,
                    storage_factory: Some(
                        storage::GuardedStorageFactory(folder.clone(), None, control, Some(files)).boxed(),
                    ),
                    disable_trackers: peers.is_some(),
                    initial_peers: peers,
                    output_folder: Some(
                        folder
                            .to_str()
                            .context("Path folder bukan UTF-8")?
                            .to_owned(),
                    ),
                    ..Default::default()
                }),
            )
            .await?
            .into_handle()
            .context("Torrent tidak ditambahkan")?;
        self.destinations.lock().unwrap().push(guard);
        record.handle = Arc::downgrade(&handle);
        self.records
            .lock()
            .unwrap()
            .insert(Arc::as_ptr(&handle) as usize, record);
        Ok(handle)
    }

    pub async fn start(&self, handle: &ManagedTorrentHandle) -> Result<()> {
        self.start_with_seeding_consent(handle, false).await
    }

    /// A stored opt-in is not permission to start post-completion uploading.
    pub async fn start_with_seeding_consent(
        &self,
        handle: &ManagedTorrentHandle,
        consent: bool,
    ) -> Result<()> {
        let (policy, uploads) = {
            let records = self.records.lock().unwrap();
            let record = records.get(&(Arc::as_ptr(handle) as usize))
                .context("Torrent bukan milik backend ini")?;
            (record.policy, record.uploads.clone())
        };
        if policy.seed_after_complete && !consent {
            bail!("Persetujuan seeding diperlukan sebelum Start");
        }
        handle.wait_until_initialized().await?;
        if !matches!(handle.stats().state, TorrentStatsState::Paused) {
            bail!("Torrent harus paused sebelum Start");
        }
        self.cancel_monitor(handle).await;
        uploads.lock().unwrap().live_observed = 0;
        self.session.unpause(handle).await?;
        let key = Arc::as_ptr(handle) as usize;
        let session = self.session.clone();
        let torrent = handle.clone();
        let monitor = tokio::spawn(async move {
            loop {
                let stats = torrent.stats();
                if stats.error.is_some() {
                    return;
                }
                if stats.live.is_none() {
                    return;
                }
                uploads.lock().unwrap().observe(stats.uploaded_bytes);
                if stats.finished && !policy.seed_after_complete {
                    let _ = pause_and_capture_uploads(&session, &torrent, &uploads).await;
                    return;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        if let Some(previous) = self.monitors.lock().unwrap().insert(key, monitor) {
            previous.abort();
        }
        Ok(())
    }

    pub async fn pause(&self, handle: &ManagedTorrentHandle) -> Result<()> {
        let uploads = self.records.lock().unwrap()
            .get(&(Arc::as_ptr(handle) as usize))
            .context("Torrent bukan milik backend ini")?.uploads.clone();
        self.cancel_monitor(handle).await;
        pause_and_capture_uploads(&self.session, handle, &uploads).await
    }

    async fn cancel_monitor(&self, handle: &ManagedTorrentHandle) {
        let task = self.monitors.lock().unwrap().remove(&(Arc::as_ptr(handle) as usize));
        if let Some(task) = task {
            task.abort();
            let _ = task.await;
        }
    }

    /// librqbit's live upload counter resets on Pause; retain observed totals locally.
    pub fn stats(&self, handle: &ManagedTorrentHandle) -> Result<TorrentStats> {
        let records = self.records.lock().unwrap();
        let record = records.get(&(Arc::as_ptr(handle) as usize))
            .context("Torrent bukan milik backend ini")?;
        let mut stats = handle.stats();
        let mut uploads = record.uploads.lock().unwrap();
        if stats.live.is_some() {
            uploads.observe(stats.uploaded_bytes);
        }
        stats.uploaded_bytes = uploads.total;
        Ok(stats)
    }

    /// Pause first, then flush and capture identities directly from retained handles.
    pub async fn save_checkpoint(
        &self,
        handle: &ManagedTorrentHandle,
        directory: &std::path::Path,
    ) -> Result<u64> {
        journal::publish(directory, &self.capture_checkpoint(handle).await?)
    }

    /// Capturing pauses and flushes the payload without publishing a generation.
    pub async fn capture_checkpoint(&self, handle: &ManagedTorrentHandle) -> Result<resume::TorrentCheckpoint> {
        if !self
            .records
            .lock()
            .unwrap()
            .contains_key(&(Arc::as_ptr(handle) as usize))
        {
            bail!("Torrent bukan milik backend ini");
        }
        handle.wait_until_initialized().await?;
        self.pause(handle).await?;
        let records = self.records.lock().unwrap();
        let record = records
            .get(&(Arc::as_ptr(handle) as usize))
            .context("Torrent bukan milik backend ini")?;
        let mut checkpoint = resume::TorrentCheckpoint::new(
            record.bytes.clone(),
            record.selected.clone(),
            record.storage.receipt()?,
        )?;
        checkpoint.policy = record.policy;
        checkpoint.version = record.checkpoint_version;
        checkpoint.uploaded_bytes = record.uploads.lock().unwrap().total;
        Ok(checkpoint)
    }

    /// Configure a dedicated journal per torrent before starting a managed transfer.
    pub fn set_checkpoint_directory(
        &self,
        handle: &ManagedTorrentHandle,
        directory: PathBuf,
    ) -> Result<()> {
        let _guard = destination::DestinationGuard::lock(&directory)?;
        let directory = std::fs::canonicalize(directory)?;
        let mut records = self.records.lock().unwrap();
        for record in records.values() {
            let payload = std::fs::canonicalize(&record.folder)?;
            if directory.starts_with(&payload) || payload.starts_with(&directory) {
                bail!("Folder jurnal dan payload harus terpisah tanpa hubungan ancestor");
            }
        }
        if records.iter().any(|(key, record)| {
            *key != Arc::as_ptr(handle) as usize && record.journal.as_ref() == Some(&directory)
        }) {
            bail!("Folder jurnal sudah digunakan torrent lain");
        }
        records
            .get_mut(&(Arc::as_ptr(handle) as usize))
            .context("Torrent bukan milik backend ini")?
            .journal = Some(directory);
        Ok(())
    }

    /// App shutdown entrypoint. Missing configuration fails before pausing any torrent.
    pub async fn shutdown(&self) -> Result<Vec<u64>> {
        let torrents = {
            let records = self.records.lock().unwrap();
            records
                .values()
                .map(|record| {
                    Ok((
                        record
                            .handle
                            .upgrade()
                            .context("Handle torrent sudah dilepas")?,
                        record
                            .journal
                            .clone()
                            .context("Folder checkpoint belum dikonfigurasi untuk semua torrent")?,
                    ))
                })
                .collect::<Result<Vec<_>>>()?
        };
        self.checkpoint_and_stop(&torrents).await
    }

    /// Save every requested torrent before stopping. A save failure leaves the
    /// session open and already processed torrents paused, so callers can retry.
    pub async fn checkpoint_and_stop(
        &self,
        torrents: &[(ManagedTorrentHandle, PathBuf)],
    ) -> Result<Vec<u64>> {
        let mut generations = Vec::new();
        for (handle, directory) in torrents {
            generations.push(self.save_checkpoint(handle, directory).await?);
        }
        self.stop().await;
        Ok(generations)
    }

    /// Stop seeding once completion is observed. Upload during download remains possible.
    pub async fn wait_and_pause(&self, handle: &ManagedTorrentHandle) -> Result<()> {
        loop {
            let stats = handle.stats();
            if let Some(error) = stats.error {
                bail!("{error}");
            }
            if stats.finished {
                if format!("{:?}", stats.state) != "Paused" {
                    if let Err(error) = self.pause(handle).await {
                        if format!("{:?}", handle.stats().state) != "Paused" {
                            return Err(error);
                        }
                    }
                }
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    pub async fn stop(&self) {
        for (_, task) in self.monitors.lock().unwrap().drain() {
            task.abort();
        }
        self.session.stop().await;
        self.destinations.lock().unwrap().clear();
    }
}

async fn pause_and_capture_uploads(
    session: &Arc<Session>,
    handle: &ManagedTorrentHandle,
    uploads: &std::sync::Mutex<UploadCounter>,
) -> Result<()> {
    let live = handle.live();
    let result = if matches!(handle.stats().state, TorrentStatsState::Paused) {
        Ok(())
    } else {
        session.pause(handle).await
    };
    if let Some(live) = live {
        uploads.lock().unwrap().observe(live.stats_snapshot().uploaded_bytes);
    }
    match result {
        Err(_) if matches!(handle.stats().state, TorrentStatsState::Paused) => Ok(()),
        result => result,
    }
}

impl Drop for TorrentBackend {
    fn drop(&mut self) {
        for (_, task) in self.monitors.get_mut().unwrap().drain() {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn valid_magnet_resolves_loopback_metadata_without_payload() -> Result<()> {
        use librqbit::{
            create_torrent, spawn_utils::BlockingSpawner, CreateTorrentOptions, ListenerOptions,
        };
        let seed = tempfile::tempdir()?;
        let destination = tempfile::tempdir()?;
        std::fs::write(seed.path().join("fixture.bin"), vec![0x5a; 16384])?;
        let bytes = create_torrent(
            seed.path(),
            CreateTorrentOptions::default(),
            &BlockingSpawner::new(1),
        )
        .await?
        .as_bytes()?
        .to_vec();
        let server = Session::new_with_opts(
            seed.path().to_owned(),
            SessionOptions {
                dht: None,
                disable_local_service_discovery: true,
                disable_trackers: true,
                listen: Some(ListenerOptions {
                    listen_addr: "127.0.0.1:0".parse()?,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await?;
        let result = async {
            let source = server
                .add_torrent(
                    AddTorrent::from_bytes(bytes.clone()),
                    Some(AddTorrentOptions {
                        output_folder: Some(seed.path().to_str().unwrap().to_owned()),
                        overwrite: true,
                        ..Default::default()
                    }),
                )
                .await?
                .into_handle()
                .context("Seeder absent")?;
            tokio::time::timeout(Duration::from_secs(10), source.wait_until_completed()).await??;
            let backend = TorrentBackend::open(destination.path().to_owned(), true).await?;
            let metadata = backend.inspect(bytes).await?;
            let tracker = tiny_http::Server::http("127.0.0.1:0")
                .map_err(|error| anyhow::anyhow!(error.to_string()))?;
            let port = tracker
                .server_addr()
                .to_ip()
                .context("Tracker address absent")?
                .port();
            let peer = server.listen_addr().context("Seeder address absent")?;
            let tracker_thread = std::thread::spawn(move || -> Result<()> {
                let request = tracker
                    .recv_timeout(Duration::from_secs(10))?
                    .context("Tracker request absent")?;
                assert!(request.url().starts_with("/announce?"));
                let mut response = b"d8:intervali60e5:peers6:".to_vec();
                response.extend_from_slice(&[127, 0, 0, 1]);
                response.extend_from_slice(&peer.port().to_be_bytes());
                response.push(b'e');
                request.respond(tiny_http::Response::from_data(response))?;
                Ok(())
            });
            let magnet = format!(
                "magnet:?xt=urn:btih:{}&tr=http%3A%2F%2F127.0.0.1%3A{port}%2Fannounce",
                metadata.info_hash.as_string()
            );
            let resolved = backend.inspect_magnet(&magnet, true).await;
            backend.stop().await;
            tracker_thread
                .join()
                .map_err(|_| anyhow::anyhow!("Tracker thread panicked"))??;
            let resolved = resolved?;
            assert_eq!(resolved.info_hash, metadata.info_hash);
            assert_eq!(resolved.info.iter_file_details().count(), 1);
            assert_eq!(std::fs::read_dir(destination.path())?.count(), 0);
            Ok(())
        }
        .await;
        server.stop().await;
        result
    }

    #[tokio::test]
    async fn restored_tracker_waits_for_explicit_start() -> Result<()> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let tracker = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/announce", tracker.local_addr()?);
        let mut bytes = format!("d8:announce{}:{}4:infod6:lengthi1e4:name11:fixture.bin12:piece lengthi16384e6:pieces20:", url.len(), url).into_bytes();
        bytes.extend_from_slice(b"00000000000000000000ee");
        let payload = tempfile::tempdir()?;
        let records = tempfile::tempdir()?;
        let first = TorrentBackend::open(payload.path().to_owned(), true).await?;
        let handle = first.add(bytes, payload.path().to_owned(), vec![0]).await?;
        first.save_checkpoint(&handle, records.path()).await?;
        first.stop().await;
        drop(handle);
        drop(first);
        let (_, checkpoint, _) = journal::recover(records.path())?;
        let backend = TorrentBackend::open(payload.path().to_owned(), true).await?;
        let handle = backend
            .restore_paused(checkpoint, payload.path().to_owned())
            .await?;
        assert!(
            tokio::time::timeout(Duration::from_millis(300), tracker.accept())
                .await
                .is_err()
        );
        backend.start(&handle).await?;
        let (mut connection, _) =
            tokio::time::timeout(Duration::from_secs(5), tracker.accept()).await??;
        let mut request = [0; 4096];
        let length =
            tokio::time::timeout(Duration::from_secs(5), connection.read(&mut request)).await??;
        assert!(String::from_utf8_lossy(&request[..length]).starts_with("GET /announce?"));
        connection.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 25\r\nConnection: close\r\n\r\nd8:intervali60e5:peers0:e").await?;
        drop(connection);
        backend.stop().await;
        Ok(())
    }

    #[tokio::test]
    async fn missing_consent_cannot_create_session_or_directory() {
        let folder = std::env::temp_dir().join("rdlm-torrent-no-consent-test");
        assert!(TorrentBackend::open(folder, false).await.is_err());
    }

    #[tokio::test]
    async fn relative_destination_rejected_before_session_creation() {
        assert!(TorrentBackend::open(PathBuf::from("relative"), true)
            .await
            .is_err());
    }

    #[test]
    fn windows_paths_reject_traversal_devices_and_alternate_streams() {
        for value in [
            "..", ".", "", "CON", "nul.txt", "COM1.zip", "LPT9", "a:b", "a/b", "a\\b", "a.", "a ",
            "a\0b",
        ] {
            assert!(validate_component(value).is_err(), "{value:?}");
        }
        for value in ["archive.zip", "folder", "épisode.mkv", "COM10.txt"] {
            assert!(validate_component(value).is_ok(), "{value:?}");
        }
    }

    #[test]
    fn metadata_resource_limits_reject_excess_before_storage() {
        let file = |name: String| vec![name];
        assert!(validate_paths((0..MAX_TORRENT_FILES).map(|i| file(format!("{i}.bin")))).is_ok());
        assert!(validate_paths((0..=MAX_TORRENT_FILES).map(|i| file(format!("{i}.bin")))).is_err());
        assert!(validate_paths(vec![vec!["part".to_owned(); MAX_PATH_COMPONENTS + 1]]).is_err());
        assert!(validate_paths(vec![file("x".repeat(256))]).is_err());
        assert!(validate_paths(vec![file("é".repeat(255))]).is_ok());
        assert!(validate_paths((0..MAX_TORRENT_FILES).map(|i| vec![
            format!("folder{i}"),
            "nested".to_owned(),
            "data.bin".to_owned()
        ]))
        .is_err());
    }

    #[test]
    fn windows_path_collisions_rejected_in_either_order() {
        let paths = |items: &[&str]| {
            items
                .iter()
                .map(|path| path.split('/').map(str::to_owned).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        };
        for items in [
            vec!["Readme.txt", "README.TXT"],
            vec!["data", "data/file.bin"],
            vec!["data/file.bin", "DATA"],
            vec!["a/file", "a/file"],
        ] {
            assert!(validate_paths(paths(&items)).is_err());
        }
        assert!(validate_paths(paths(&["data/a.bin", "data/b.bin", "other.txt"])).is_ok());
        assert!(validate_paths(vec![Vec::new()]).is_err());
    }

    #[tokio::test]
    async fn magnet_requires_consent_and_rejects_invalid_input_without_payload() -> Result<()> {
        let root = tempfile::tempdir()?;
        let backend = TorrentBackend::open(root.path().to_owned(), true).await?;
        let error = backend
            .inspect_magnet("not a magnet", false)
            .await
            .err()
            .context("Missing consent accepted")?;
        assert!(error.to_string().contains("Persetujuan"));
        assert!(backend
            .inspect_magnet("https://example.test/file", true)
            .await
            .is_err());
        assert!(backend
            .inspect_magnet(&format!("magnet:?{}", "x".repeat(16 * 1024)), true)
            .await
            .is_err());
        assert!(backend
            .inspect_magnet("magnet:?xt=invalid", true)
            .await
            .is_err());
        backend.stop().await;
        assert_eq!(std::fs::read_dir(root.path())?.count(), 0);
        Ok(())
    }

    #[tokio::test]
    async fn invalid_metadata_rejected_without_payload_files() -> Result<()> {
        let root = tempfile::tempdir()?;
        let backend = TorrentBackend::open(root.path().to_owned(), true).await?;
        assert!(backend.inspect(b"not a torrent".to_vec()).await.is_err());
        assert!(backend.inspect(Vec::new()).await.is_err());
        backend.stop().await;
        assert_eq!(std::fs::read_dir(root.path())?.count(), 0);
        Ok(())
    }

    #[tokio::test]
    async fn subprocess_restore_fixture() -> Result<()> {
        let Some(record) = std::env::var_os("RDLM_TORRENT_TEST_RECORD") else {
            return Ok(());
        };
        let folder = PathBuf::from(
            std::env::var_os("RDLM_TORRENT_TEST_FOLDER").context("Missing fixture folder")?,
        );
        let backend = TorrentBackend::open(folder.clone(), true).await?;
        let peer = std::env::var("RDLM_TORRENT_TEST_PEER")
            .ok()
            .map(|value| value.parse::<std::net::SocketAddr>())
            .transpose()?;
        let hold = std::env::var_os("RDLM_TORRENT_TEST_READY");
        let handle = backend
            .restore_with_peers_paused(
                resume::TorrentCheckpoint::load(std::path::Path::new(&record))?,
                folder.clone(),
                peer.into_iter().collect(),
                true,
            )
            .await?;
        assert_eq!(format!("{:?}", handle.stats().state), "Paused");
        if let Some(ready) = hold {
            std::fs::write(ready, b"restored-paused")?;
            std::future::pending::<()>().await;
        }
        if peer.is_some() {
            assert!(!handle.stats().finished);
            assert!(handle.stats().progress_bytes > 0);
            let progress = handle.stats().progress_bytes;
            assert!(handle.stats().live.is_none());
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert_eq!(handle.stats().progress_bytes, progress, "Restore must not start transfer automatically");
            backend.start(&handle).await?;
            tokio::time::timeout(Duration::from_secs(30), handle.wait_until_completed()).await??;
            if std::env::var_os("RDLM_TORRENT_TEST_MULTIFILE").is_some() {
                assert_eq!(std::fs::read(folder.join("first.bin"))?, vec![0x31; 12345]);
                assert_eq!(std::fs::read(folder.join("nested/wanted.bin"))?, vec![0x53; 196613]);
                assert!(!folder.join("nested/skip.bin").exists());
                assert_eq!(backend.capture_checkpoint(&handle).await?.version, 2);
            } else {
                assert_eq!(
                    std::fs::read(folder.join("fixture.bin"))?,
                    vec![0x5a; 256 * 1024]
                );
            }
        } else {
            assert!(handle.stats().finished);
        }
        backend.stop().await;
        Ok(())
    }

    #[tokio::test]
    async fn checkpoint_restores_new_session_paused_and_rehashes_modified_bytes() -> Result<()> {
        use librqbit::{create_torrent, spawn_utils::BlockingSpawner, CreateTorrentOptions};
        let seed = tempfile::tempdir()?;
        let destination = tempfile::tempdir()?;
        let records = tempfile::tempdir()?;
        let payload = vec![0x5a; 64 * 1024];
        std::fs::write(seed.path().join("fixture.bin"), &payload)?;
        let bytes = create_torrent(
            seed.path(),
            CreateTorrentOptions {
                piece_length: Some(16 * 1024),
                ..Default::default()
            },
            &BlockingSpawner::new(1),
        )
        .await?
        .as_bytes()?
        .to_vec();
        std::fs::write(destination.path().join("fixture.bin"), &payload)?;
        let first = TorrentBackend::open(destination.path().to_owned(), true).await?;
        let checkpoint = first.checkpoint(bytes, destination.path(), vec![0]).await?;
        let record = records.path().join("checkpoint.json");
        checkpoint.save_new(&record)?;
        assert!(checkpoint.save_new(&record).is_err());
        first.stop().await;
        drop(first);
        let ready = records.path().join("child-ready");
        let mut interrupted = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "tests::subprocess_restore_fixture",
                "--nocapture",
            ])
            .env("RDLM_TORRENT_TEST_RECORD", &record)
            .env("RDLM_TORRENT_TEST_FOLDER", destination.path())
            .env("RDLM_TORRENT_TEST_READY", &ready)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        let ready_result = tokio::time::timeout(Duration::from_secs(15), async {
            while !ready.exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        interrupted.kill()?;
        interrupted.wait()?;
        ready_result?;
        let child = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "tests::subprocess_restore_fixture",
                "--nocapture",
            ])
            .env("RDLM_TORRENT_TEST_RECORD", &record)
            .env("RDLM_TORRENT_TEST_FOLDER", destination.path())
            .output()?;
        assert!(
            child.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        let second = TorrentBackend::open(destination.path().to_owned(), true).await?;
        let handle = second
            .restore_paused(
                resume::TorrentCheckpoint::load(&record)?,
                destination.path().to_owned(),
            )
            .await?;
        assert_eq!(format!("{:?}", handle.stats().state), "Paused");
        assert!(handle.stats().finished);
        second.stop().await;
        drop(handle);
        drop(second);
        // Preserve file identity and length while corrupting one piece.
        {
            use std::io::{Seek, SeekFrom, Write};
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .open(destination.path().join("fixture.bin"))?;
            file.seek(SeekFrom::Start(0))?;
            file.write_all(&[0])?;
            file.sync_all()?;
        }
        let third = TorrentBackend::open(destination.path().to_owned(), true).await?;
        let handle = third
            .restore_paused(
                resume::TorrentCheckpoint::load(&record)?,
                destination.path().to_owned(),
            )
            .await?;
        assert_eq!(format!("{:?}", handle.stats().state), "Paused");
        assert!(!handle.stats().finished);
        assert!(handle.stats().progress_bytes < payload.len() as u64);
        third.stop().await;
        drop(handle);
        drop(third);
        assert_eq!(std::fs::read(destination.path().join("fixture.bin"))?[0], 0);
        std::fs::rename(
            destination.path().join("fixture.bin"),
            destination.path().join("original.bin"),
        )?;
        std::fs::write(destination.path().join("fixture.bin"), &payload)?;
        let fourth = TorrentBackend::open(destination.path().to_owned(), true).await?;
        assert!(fourth
            .restore_paused(
                resume::TorrentCheckpoint::load(&record)?,
                destination.path().to_owned()
            )
            .await
            .is_err());
        fourth.stop().await;
        drop(fourth);
        assert_eq!(
            std::fs::read(destination.path().join("fixture.bin"))?,
            payload
        );
        Ok(())
    }

    #[tokio::test]
    async fn legacy_multifile_checkpoint_preserves_original_layout_without_migration() -> Result<()> {
        use librqbit::{create_torrent, spawn_utils::BlockingSpawner, CreateTorrentOptions};
        let root = tempfile::tempdir()?;
        std::fs::create_dir(root.path().join("nested"))?;
        std::fs::write(root.path().join("wanted.bin"), vec![0x31; 12345])?;
        std::fs::write(root.path().join("nested/skip.bin"), vec![0x42; 98307])?;
        let bytes = create_torrent(root.path(), CreateTorrentOptions {
            piece_length: Some(16 * 1024), ..Default::default()
        }, &BlockingSpawner::new(1)).await?.as_bytes()?.to_vec();
        let backend = TorrentBackend::open(root.path().to_owned(), true).await?;
        let result: Result<()> = async {
            let metadata = backend.inspect(bytes.clone()).await?;
            let selected = metadata.info.iter_file_details().enumerate().filter_map(|(index, file)| {
                (file.filename.iter_components().map(|part| part.to_string()).collect::<Vec<_>>().join("/") == "wanted.bin").then_some(index)
            }).collect::<Vec<_>>();
            assert_eq!(selected.len(), 1);
            let checkpoint = backend.checkpoint(bytes, root.path(), selected).await?;
            assert_eq!(checkpoint.version, 1);
            let handle = backend.restore_paused(checkpoint, root.path().to_owned()).await?;
            assert!(handle.stats().finished);
            assert_eq!(format!("{:?}", handle.stats().state), "Paused");
            assert_eq!(backend.capture_checkpoint(&handle).await?.version, 1);
            assert!(!root.path().join(".rdlm-piece-cache").exists());
            assert_eq!(std::fs::read(root.path().join("nested/skip.bin"))?, vec![0x42; 98307]);
            Ok(())
        }.await;
        backend.stop().await;
        result
    }

    #[tokio::test]
    async fn multifile_selection_crosses_piece_boundaries_and_restores() -> Result<()> {
        use librqbit::{create_torrent, spawn_utils::BlockingSpawner, CreateTorrentOptions, ListenerOptions};
        let seed = tempfile::tempdir()?;
        let destination = tempfile::tempdir()?;
        let records = tempfile::tempdir()?;
        std::fs::create_dir(seed.path().join("nested"))?;
        // Non-aligned lengths force pieces shared by selected and skipped files.
        let fixtures = [
            ("first.bin", vec![0x31; 12345]),
            ("nested/skip.bin", vec![0x42; 98307]),
            ("nested/wanted.bin", vec![0x53; 196613]),
        ];
        for (name, payload) in &fixtures {
            std::fs::write(seed.path().join(name), payload)?;
        }
        let bytes = create_torrent(seed.path(), CreateTorrentOptions {
            piece_length: Some(16 * 1024), ..Default::default()
        }, &BlockingSpawner::new(1)).await?.as_bytes()?.to_vec();
        let server = Session::new_with_opts(seed.path().to_owned(), SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: Some(ListenerOptions {
                listen_addr: "127.0.0.1:0".parse()?, ..Default::default()
            }),
            ..Default::default()
        }).await?;
        let result = async {
            let source = server.add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(AddTorrentOptions {
                output_folder: Some(seed.path().to_str().context("Invalid seed path")?.to_owned()),
                overwrite: true,
                ..Default::default()
            })).await?.into_handle().context("Seeder absent")?;
            tokio::time::timeout(Duration::from_secs(15), source.wait_until_completed()).await??;
            let client = TorrentBackend::open(destination.path().to_owned(), true).await?;
            let transfer = async {
                let metadata = client.inspect(bytes.clone()).await?;
                let selected = metadata.info.iter_file_details().enumerate().filter_map(|(index, file)| {
                    let name = file.filename.iter_components().map(|part| part.to_string()).collect::<Vec<_>>().join("/");
                    (!name.ends_with("skip.bin")).then_some(index)
                }).collect::<Vec<_>>();
                assert_eq!(selected.len(), 2);
                let handle = client.add_with_peers(bytes, destination.path().to_owned(), selected.clone(),
                    Some(vec![server.listen_addr().context("Listener absent")?])).await?;
                assert_eq!(handle.only_files(), Some(selected.clone()));
                client.set_checkpoint_directory(&handle, records.path().to_owned())?;
                client.start(&handle).await?;
                tokio::time::timeout(Duration::from_secs(30), handle.wait_until_completed())
                    .await.with_context(|| format!("Multifile transfer stalled: {:?}", handle.stats()))??;
                client.pause(&handle).await?;
                assert!(!destination.path().join("nested/skip.bin").exists(), "Unselected output must not be created");
                assert!(destination.path().join(".rdlm-piece-cache").is_dir());
                for (name, payload) in &fixtures {
                    if !name.ends_with("skip.bin") {
                        assert_eq!(std::fs::read(destination.path().join(name))?, *payload, "{name}");
                    }
                }
                client.shutdown().await?;
                drop(handle);
                let checkpoint = journal::recover(records.path())?.1;
                assert_eq!(checkpoint.selected, selected);
                assert_eq!(checkpoint.version, 2);
                Ok::<_, anyhow::Error>(checkpoint)
            }.await;
            client.stop().await;
            drop(client);
            let checkpoint = transfer?;
            let restored = TorrentBackend::open(destination.path().to_owned(), true).await?;
            let result: Result<()> = async {
                let handle = restored.restore_paused(checkpoint.clone(), destination.path().to_owned()).await?;
                assert_eq!(format!("{:?}", handle.stats().state), "Paused");
                assert!(handle.stats().finished);
                assert_eq!(handle.only_files().as_ref().map(Vec::len), Some(2));
                assert!(!destination.path().join("nested/skip.bin").exists(), "Restore created unselected output");
                for (name, payload) in &fixtures {
                    if !name.ends_with("skip.bin") {
                        assert_eq!(std::fs::read(destination.path().join(name))?, *payload, "{name}");
                    }
                }
                Ok(())
            }.await;
            restored.stop().await;
            drop(restored);
            result?;
            let support = destination.path().join(".rdlm-piece-cache");
            let support_file = std::fs::read_dir(&support)?.next().context("Missing support file")??.path();
            let record = records.path().join("cross-process.json");
            checkpoint.save_new(&record)?;
            // Keep identities and lengths, but invalidate selected and shared boundary pieces.
            for path in [destination.path().join("nested/wanted.bin"), support_file.clone()] {
                use std::io::Write;
                let mut file = std::fs::OpenOptions::new().write(true).open(path)?;
                file.write_all(&[0])?;
                file.sync_all()?;
            }
            let child = tokio::time::timeout(Duration::from_secs(45),
                tokio::process::Command::new(std::env::current_exe()?)
                    .args(["--exact", "tests::subprocess_restore_fixture", "--nocapture"])
                    .env("RDLM_TORRENT_TEST_RECORD", &record)
                    .env("RDLM_TORRENT_TEST_FOLDER", destination.path())
                    .env("RDLM_TORRENT_TEST_PEER", server.listen_addr().context("Listener absent")?.to_string())
                    .env("RDLM_TORRENT_TEST_MULTIFILE", "1")
                    .kill_on_drop(true)
                    .output()).await??;
            assert!(child.status.success(), "{}\n{}",
                String::from_utf8_lossy(&child.stdout), String::from_utf8_lossy(&child.stderr));
            assert!(!destination.path().join("nested/skip.bin").exists());
            let original = support_file.with_extension("original");
            std::fs::rename(&support_file, &original)?;
            let replacement = vec![0x91; std::fs::metadata(&original)?.len() as usize];
            std::fs::write(&support_file, &replacement)?;
            let replaced = TorrentBackend::open(destination.path().to_owned(), true).await?;
            let rejected = replaced.restore_paused(checkpoint.clone(), destination.path().to_owned()).await.is_err();
            replaced.stop().await;
            drop(replaced);
            assert!(rejected, "Same-length replacement must fail identity verification");
            assert_eq!(std::fs::read(&support_file)?, replacement);
            std::fs::remove_file(&support_file)?;
            std::fs::rename(&original, &support_file)?;
            std::fs::remove_file(&support_file)?;
            let missing = TorrentBackend::open(destination.path().to_owned(), true).await?;
            let rejected = missing.restore_paused(checkpoint, destination.path().to_owned()).await.is_err();
            missing.stop().await;
            assert!(rejected, "Missing support identity must not be recreated silently");
            assert!(!support_file.exists());
            assert!(!destination.path().join("nested/skip.bin").exists());
            Ok(())
        }.await;
        server.stop().await;
        result
    }

    #[tokio::test]
    async fn local_peer_transfers_verified_payload_without_public_discovery() -> Result<()> {
        use librqbit::{
            create_torrent, spawn_utils::BlockingSpawner, CreateTorrentOptions, ListenerOptions,
        };
        let seed = tempfile::tempdir()?;
        let destination = tempfile::tempdir()?;
        let payload = vec![0x5au8; 256 * 1024];
        std::fs::write(seed.path().join("fixture.bin"), &payload)?;
        let torrent = create_torrent(
            seed.path(),
            CreateTorrentOptions {
                piece_length: Some(16 * 1024),
                ..Default::default()
            },
            &BlockingSpawner::new(1),
        )
        .await?;
        let bytes = torrent.as_bytes()?;
        let options = || SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            ..Default::default()
        };
        let server = Session::new_with_opts(
            seed.path().to_owned(),
            SessionOptions {
                listen: Some(ListenerOptions {
                    listen_addr: "127.0.0.1:0".parse()?,
                    ..Default::default()
                }),
                ..options()
            },
        )
        .await?;
        let result = async {
            let client = TorrentBackend::open(destination.path().to_owned(), true).await?;
            let source = server
                .add_torrent(
                    AddTorrent::from_bytes(bytes.clone()),
                    Some(AddTorrentOptions {
                        output_folder: Some(seed.path().to_str().unwrap().to_owned()),
                        ratelimits: librqbit::limits::LimitsConfig {
                            upload_bps: std::num::NonZeroU32::new(65536),
                            ..Default::default()
                        },
                        overwrite: true,
                        disable_trackers: true,
                        ..Default::default()
                    }),
                )
                .await?
                .into_handle()
                .context("Seeder absent")?;
            tokio::time::timeout(Duration::from_secs(15), source.wait_until_completed()).await??;
            let target = client
                .add_with_peers(
                    bytes.to_vec(),
                    destination.path().to_owned(),
                    vec![0],
                    Some(vec![server
                        .listen_addr()
                        .context("No local listen address")?]),
                )
                .await?;
            target.wait_until_initialized().await?;
            assert!(!target.stats().finished);
            client.start(&target).await?;
            tokio::time::timeout(Duration::from_secs(15), async {
                loop {
                    let stats = target.stats();
                    if stats.progress_bytes > 0 && !stats.finished {
                        break;
                    }
                    assert!(!stats.finished, "Fixture finished before partial pause");
                    assert!(stats.error.is_none(), "{:?}", stats.error);
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await?;
            client.pause(&target).await?;
            let paused = target.stats();
            assert_eq!(format!("{:?}", paused.state), "Paused");
            assert!(!paused.finished);
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert_eq!(target.stats().progress_bytes, paused.progress_bytes);
            let records = tempfile::tempdir()?;
            assert!(client.shutdown().await.is_err());
            assert!(client
                .checkpoint_and_stop(&[(target.clone(), records.path().join("missing"))])
                .await
                .is_err());
            assert_eq!(format!("{:?}", target.stats().state), "Paused");
            client.set_checkpoint_directory(&target, records.path().to_owned())?;
            assert_eq!(client.shutdown().await?, vec![1]);
            drop(target);
            drop(client);
            let child_directory = records.path().to_owned();
            let child_folder = destination.path().to_owned();
            let child_peer = server.listen_addr().context("No local listen address")?;
            let child = tokio::task::spawn_blocking(move || -> Result<std::process::Output> {
                let (generation, _, _) = journal::recover(&child_directory)?;
                Ok(std::process::Command::new(std::env::current_exe()?)
                    .args([
                        "--exact",
                        "tests::subprocess_restore_fixture",
                        "--nocapture",
                    ])
                    .env(
                        "RDLM_TORRENT_TEST_RECORD",
                        child_directory.join(format!("checkpoint-{generation:020}.json")),
                    )
                    .env("RDLM_TORRENT_TEST_FOLDER", child_folder)
                    .env("RDLM_TORRENT_TEST_PEER", child_peer.to_string())
                    .output()?)
            })
            .await??;
            assert!(
                child.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&child.stdout),
                String::from_utf8_lossy(&child.stderr)
            );
            // Restore the earlier partial byte layout before the in-process checks.
            // Piece hashes, not the receipt, determine which bytes are complete.
            std::fs::write(
                destination.path().join("fixture.bin"),
                vec![0; payload.len()],
            )?;
            {
                use std::io::Write;
                let mut file = std::fs::OpenOptions::new()
                    .write(true)
                    .open(destination.path().join("fixture.bin"))?;
                file.write_all(&payload[..16 * 1024])?;
            }
            let client = TorrentBackend::open(destination.path().to_owned(), true).await?;
            let peer = server.listen_addr().context("No local listen address")?;
            assert!(client
                .restore_with_peers_paused(
                    journal::recover(records.path())?.1,
                    destination.path().to_owned(),
                    vec![peer],
                    false
                )
                .await
                .is_err());
            let target = client
                .restore_with_peers_paused(
                    journal::recover(records.path())?.1,
                    destination.path().to_owned(),
                    vec![peer],
                    true,
                )
                .await?;
            assert_eq!(format!("{:?}", target.stats().state), "Paused");
            assert!(!target.stats().finished);
            assert!(target.stats().progress_bytes > 0);
            let restored_progress = target.stats().progress_bytes;
            tokio::time::sleep(Duration::from_millis(300)).await;
            assert_eq!(target.stats().progress_bytes, restored_progress);
            client.start(&target).await?;
            tokio::time::timeout(Duration::from_secs(30), target.wait_until_completed()).await??;
            assert_eq!(
                std::fs::read(destination.path().join("fixture.bin"))?,
                payload
            );
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    if format!("{:?}", target.stats().state) == "Paused" {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await?;
            client.start(&target).await?;
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    if format!("{:?}", target.stats().state) == "Paused" {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await?;
            assert_eq!(
                std::fs::read(destination.path().join("fixture.bin"))?,
                payload
            );
            client.stop().await;
            anyhow::Ok(())
        }
        .await;
        server.stop().await;
        result
    }
}
