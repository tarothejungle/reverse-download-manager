//! Resume receipts identify existing files without granting permission to overwrite paths.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha1w::{ISha1, Sha1};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

use crate::destination::DestinationGuard;

const MAX_RECEIPT_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileIdentity {
    volume: u64,
    index: u64,
    created: u64,
}

impl FileIdentity {
    pub(crate) fn read(file: &File) -> Result<Self> {
        if !file.metadata()?.is_file() {
            bail!("Payload resume bukan file reguler");
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Storage::FileSystem::{
                GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
            };
            let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
            if unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, &mut info) } == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            if info.dwFileAttributes & 0x400 != 0 || info.nNumberOfLinks != 1 {
                bail!("Payload resume tidak boleh berupa reparse point atau hard link");
            }
            Ok(Self {
                volume: u64::from(info.dwVolumeSerialNumber),
                index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
                created: (u64::from(info.ftCreationTime.dwHighDateTime) << 32)
                    | u64::from(info.ftCreationTime.dwLowDateTime),
            })
        }
        #[cfg(not(windows))]
        {
            let _ = file;
            bail!("Identitas resume hanya didukung pada Windows");
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    path: PathBuf,
    length: u64,
    identity: FileIdentity,
}

impl Entry {
    fn open_checked(&self, root: &Path, guards: &mut Vec<DestinationGuard>) -> Result<File> {
        let file = open_payload(root, &self.path, guards)?;
        if FileIdentity::read(&file)? != self.identity || file.metadata()?.len() != self.length {
            bail!("Identitas atau ukuran payload resume berubah");
        }
        Ok(file)
    }
}

/// Local receipt only. Loading this record never opens a BitTorrent session.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResumeReceipt {
    version: u32,
    files: Vec<Entry>,
}

/// Retains verified handles and ancestor locks until the caller releases them.
pub struct VerifiedPayload {
    files: Vec<File>,
    _guards: Vec<DestinationGuard>,
}

impl VerifiedPayload {
    pub fn file_count(&self) -> usize {
        self.files.len()
    }
}

fn relative_components(path: &Path) -> Result<Vec<String>> {
    let parts = path
        .components()
        .map(|part| match part {
            Component::Normal(value) => value
                .to_str()
                .map(str::to_owned)
                .context("Path resume bukan UTF-8"),
            _ => anyhow::bail!("Path resume harus relatif tanpa traversal"),
        })
        .collect::<Result<Vec<_>>>()?;
    if parts.is_empty() {
        bail!("Path resume kosong");
    }
    Ok(parts)
}

fn open_payload(root: &Path, relative: &Path, guards: &mut Vec<DestinationGuard>) -> Result<File> {
    let parts = relative_components(relative)?;
    crate::validate_paths(vec![parts.clone()])?;
    let mut parent = root.to_owned();
    guards.push(DestinationGuard::lock(&parent)?);
    for part in &parts[..parts.len() - 1] {
        parent.push(part);
        guards.push(DestinationGuard::lock(&parent)?);
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1).custom_flags(0x00200000);
    }
    options
        .open(parent.join(parts.last().unwrap()))
        .context("Payload resume hilang atau tidak dapat dikunci")
}

impl ResumeReceipt {
    pub(crate) fn uses_directory(&self, name: &str) -> bool {
        self.files.iter().any(|entry| entry.path.starts_with(name))
    }

    pub(crate) fn from_open_files(files: Vec<(PathBuf, &File)>) -> Result<Self> {
        let receipt = Self {
            version: 1,
            files: files
                .into_iter()
                .map(|(path, file)| {
                    file.sync_all()?;
                    Ok(Entry {
                        path,
                        length: file.metadata()?.len(),
                        identity: FileIdentity::read(file)?,
                    })
                })
                .collect::<Result<Vec<_>>>()?,
        };
        receipt.validate()?;
        Ok(receipt)
    }
    pub(crate) fn open_existing(
        &self,
        relative: &Path,
        expected_length: u64,
        options: &std::fs::OpenOptions,
        absolute: &Path,
    ) -> Result<File> {
        let entry = self
            .files
            .iter()
            .find(|entry| entry.path == relative)
            .context("File tidak tercatat dalam catatan resume")?;
        if entry.length > expected_length {
            bail!("Ukuran payload resume melebihi metadata");
        }
        let file = options
            .open(absolute)
            .context("Payload resume tidak dapat dibuka")?;
        if FileIdentity::read(&file)? != entry.identity || file.metadata()?.len() != entry.length {
            bail!("Identitas atau ukuran payload resume berubah");
        }
        Ok(file)
    }

    pub(crate) fn matches_layout(&self, layout: &[(PathBuf, u64)]) -> Result<()> {
        self.validate()?;
        if self.files.len() != layout.len()
            || layout.iter().any(|(path, length)| {
                !self
                    .files
                    .iter()
                    .any(|entry| &entry.path == path && entry.length <= *length)
            })
        {
            bail!("Daftar payload resume tidak cocok dengan metadata torrent");
        }
        Ok(())
    }
    /// Call only after the torrent is paused and its writable storage handles are released.
    pub fn capture(root: &Path, paths: &[PathBuf]) -> Result<Self> {
        if paths.is_empty() || paths.len() > crate::MAX_TORRENT_FILES {
            bail!("Daftar payload resume harus berisi 1 sampai 4096 file");
        }
        crate::validate_paths(
            paths
                .iter()
                .map(|path| relative_components(path))
                .collect::<Result<Vec<_>>>()?,
        )?;
        let mut guards = Vec::new();
        let mut handles = Vec::new();
        let mut files = Vec::new();
        for path in paths {
            let file = open_payload(root, path, &mut guards)?;
            files.push(Entry {
                path: path.clone(),
                length: file.metadata()?.len(),
                identity: FileIdentity::read(&file)?,
            });
            handles.push(file);
        }
        Ok(Self { version: 1, files })
    }

    fn validate(&self) -> Result<()> {
        if self.version != 1 || self.files.is_empty() || self.files.len() > crate::MAX_TORRENT_FILES
        {
            bail!("Versi atau daftar file catatan resume tidak valid");
        }
        crate::validate_paths(
            self.files
                .iter()
                .map(|entry| relative_components(&entry.path))
                .collect::<Result<Vec<_>>>()?,
        )
    }

    /// Creates a new receipt, never replaces an existing record. Caller owns rotation.
    pub fn save_new(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() as u64 > MAX_RECEIPT_BYTES {
            bail!("Catatan resume melebihi 1 MiB");
        }
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0).custom_flags(0x00200000);
        }
        let mut file = options.open(path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        let mut bytes = Vec::new();
        file.take(MAX_RECEIPT_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_RECEIPT_BYTES {
            bail!("Catatan resume melebihi 1 MiB");
        }
        let receipt: Self = serde_json::from_slice(&bytes).context("Catatan resume rusak")?;
        receipt.validate()?;
        Ok(receipt)
    }

    /// Read-only preflight. Does not verify piece hashes or authorize writes/network.
    pub fn verify(&self, root: &Path) -> Result<VerifiedPayload> {
        self.validate()?;
        let mut guards = Vec::new();
        let mut files = Vec::new();
        for entry in &self.files {
            files.push(entry.open_checked(root, &mut guards)?);
        }
        Ok(VerifiedPayload {
            files,
            _guards: guards,
        })
    }
}

const MAX_CHECKPOINT_BYTES: u64 = 100 * 1024 * 1024;

/// Local checkpoint. Starting a BitTorrent session after recovery requires explicit consent.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TorrentCheckpoint {
    pub(crate) version: u32,
    pub(crate) metadata: Vec<u8>,
    pub(crate) selected: Vec<usize>,
    pub(crate) receipt: ResumeReceipt,
    #[serde(default)]
    pub(crate) policy: crate::transfer::TransferPolicy,
    #[serde(default)]
    pub(crate) uploaded_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct DisplaySummary {
    pub name: Option<String>,
    pub selected_bytes: u64,
}

pub struct OfflineVerification {
    pub verified_bytes: u64,
    pub completed_files: Option<Vec<(PathBuf, SystemTime)>>,
}

struct OfflineFile {
    offset: u64,
    end: u64,
    selected: bool,
    payload: Option<(File, u64)>,
}

impl TorrentCheckpoint {
    pub(crate) fn new(
        metadata: Vec<u8>,
        selected: Vec<usize>,
        receipt: ResumeReceipt,
    ) -> Result<Self> {
        let checkpoint = Self {
            version: 1,
            metadata,
            selected,
            receipt,
            policy: Default::default(),
            uploaded_bytes: 0,
        };
        checkpoint.validate()?;
        Ok(checkpoint)
    }

    fn validate(&self) -> Result<()> {
        if !matches!(self.version, 1 | 2)
            || self.metadata.is_empty()
            || self.metadata.len() > crate::source::MAX_METADATA_BYTES
            || self.selected.is_empty()
            || self.selected.len() > crate::MAX_TORRENT_FILES
        {
            bail!("Checkpoint torrent tidak valid");
        }
        self.policy.validate()?;
        self.receipt.validate()
    }

    pub fn transfer_policy(&self) -> crate::transfer::TransferPolicy {
        self.policy
    }

    pub fn uploaded_bytes(&self) -> u64 {
        self.uploaded_bytes
    }

    fn metainfo(&self) -> Result<librqbit::ValidatedTorrentMetaV1Info<librqbit::ByteBuf<'_>>> {
        self.validate()?;
        let info = librqbit::torrent_from_bytes(&self.metadata)?.info.data;
        if info.piece_length == 0 {
            bail!("Ukuran piece torrent tidak valid");
        }
        let total = info.files.iter().flatten().try_fold(info.length.unwrap_or(0), |sum, file| {
            sum.checked_add(file.length).context("Ukuran torrent terlalu besar")
        })?;
        if total.div_ceil(u64::from(info.piece_length)) > u64::from(u32::MAX) {
            bail!("Jumlah piece torrent terlalu besar");
        }
        Ok(info.validate()?)
    }

    /// Reads metainfo only. Payload existence, piece hashes, and network consent are not checked.
    pub fn display_summary(&self) -> Result<DisplaySummary> {
        let info = self.metainfo()?;
        let files: Vec<_> = info.iter_file_details().take(crate::MAX_TORRENT_FILES + 1).collect();
        if files.len() > crate::MAX_TORRENT_FILES {
            bail!("Jumlah file metadata melebihi 4096");
        }
        let selected: std::collections::BTreeSet<_> = self.selected.iter().copied().collect();
        if selected.len() != self.selected.len() || selected.iter().any(|index| *index >= files.len()) {
            bail!("Seleksi checkpoint tidak cocok dengan metadata");
        }
        let selected_bytes = selected.iter().map(|index| &files[*index])
            .filter(|file| !file.attrs().padding).map(|file| file.len).sum();
        let name = info.name().filter(|name| name.len() <= 32767 && !name.chars().any(char::is_control))
            .map(|name| name.into_owned());
        Ok(DisplaySummary { name, selected_bytes })
    }

    /// Relative paths for selected, non-padding files, in metainfo order.
    pub fn selected_payload_paths(&self) -> Result<Vec<PathBuf>> {
        let info = self.metainfo()?;
        let selected: std::collections::BTreeSet<_> = self.selected.iter().copied().collect();
        Ok(info.iter_file_details().enumerate()
            .filter(|(index, file)| selected.contains(index) && !file.attrs().padding)
            .map(|(_, file)| file.filename.to_pathbuf())
            .collect())
    }

    pub(crate) fn storage_path(&self, file: &librqbit::FileDetails<'_, impl AsRef<[u8]>>, index: usize) -> PathBuf {
        crate::storage::payload_path(
            &file.filename.to_pathbuf(),
            index,
            (self.version == 2).then_some(self.selected.as_slice()),
            Some(&self.receipt),
        )
    }

    /// Verify selected v1 pieces using only read-only payload handles. No session is needed.
    /// Cancellation returns `None` and publishes no result.
    pub fn verify_offline(&self, root: &Path, cancelled: impl Fn() -> bool) -> Result<Option<OfflineVerification>> {
        if cancelled() {
            return Ok(None);
        }
        let info = self.metainfo()?;
        crate::validate_metadata_paths(&info)?;
        let lengths = info.lengths();
        if info.info().pieces.as_ref().len() as u64 != u64::from(lengths.total_pieces()) * 20 {
            bail!("Daftar hash piece tidak cocok dengan metadata torrent");
        }
        crate::validate_selection(&self.selected, info.iter_file_details().count())?;
        let selected: HashSet<_> = self.selected.iter().copied().collect();
        let layout: Vec<_> = info.iter_file_details().enumerate()
            .filter(|(_, file)| !file.attrs().padding)
            .map(|(index, file)| (self.storage_path(&file, index), file.len))
            .collect();
        self.receipt.matches_layout(&layout)?;

        let mut guards = Vec::new();
        let mut handles = HashMap::new();
        for entry in &self.receipt.files {
            if cancelled() {
                return Ok(None);
            }
            let file = entry.open_checked(root, &mut guards)
                .with_context(|| format!("Verifikasi offline: {}", entry.path.display()))?;
            handles.insert(&entry.path, (file, entry.length));
        }

        let mut completed_files = Vec::new();
        let mut layout = layout.iter();
        let mut files = Vec::new();
        for (index, file) in info.iter_file_details_ext().enumerate() {
            let (selected, payload) = if file.details.attrs().padding {
                (false, None)
            } else {
                let (path, _) = layout.next().context("Daftar file torrent tidak cocok")?;
                let selected = selected.contains(&index);
                let payload = handles.remove(path).context("File tidak tercatat dalam checkpoint torrent")?;
                if selected {
                    completed_files.push((path.clone(), payload.0.metadata()?.modified()?));
                }
                (selected, Some(payload))
            };
            files.push(OfflineFile { offset: file.offset, end: file.offset + file.details.len, selected, payload });
        }
        if completed_files.is_empty() {
            bail!("Tidak ada file terpilih untuk diverifikasi");
        }

        let mut verified_bytes = 0;
        let mut all_valid = true;
        let mut first_file = 0;
        let mut buffer = vec![0; 64 * 1024];
        for piece in lengths.iter_piece_infos() {
            if cancelled() {
                return Ok(None);
            }
            let start = lengths.piece_offset(piece.piece_index);
            let end = start + u64::from(piece.len);
            first_file += files[first_file..].partition_point(|file| file.end <= start);
            let file_count = files[first_file..].partition_point(|file| file.offset < end);
            let piece_files = &mut files[first_file..first_file + file_count];
            let selected_bytes = piece_files.iter().filter(|file| file.selected)
                .map(|file| file.end.min(end) - file.offset.max(start)).sum::<u64>();
            if selected_bytes == 0 {
                continue;
            }

            let mut sha1 = Sha1::new();
            let mut readable = true;
            for file in piece_files {
                let offset = start.saturating_sub(file.offset);
                let mut remaining = file.end.min(end) - file.offset.max(start);
                if let Some((handle, length)) = &mut file.payload {
                    if remaining == 0 {
                        continue;
                    }
                    if offset + remaining > *length {
                        readable = false;
                        break;
                    }
                    handle.seek(SeekFrom::Start(offset))?;
                }
                while remaining > 0 {
                    if cancelled() {
                        return Ok(None);
                    }
                    let chunk_size = remaining.min(buffer.len() as u64) as usize;
                    let chunk = &mut buffer[..chunk_size];
                    if let Some((handle, _)) = &mut file.payload {
                        handle.read_exact(chunk)?;
                    } else {
                        chunk.fill(0);
                    }
                    sha1.update(chunk);
                    remaining -= chunk_size as u64;
                }
            }
            if readable && info.info().compare_hash(piece.piece_index.get(), sha1.finish()) == Some(true) {
                verified_bytes += selected_bytes;
            } else {
                all_valid = false;
            }
        }
        Ok((!cancelled()).then_some(OfflineVerification {
            verified_bytes,
            completed_files: all_valid.then_some(completed_files),
        }))
    }

    /// Keep the file and its ancestors pinned while the caller opens it by path.
    pub fn with_verified_payload_file<T>(
        &self, root: &Path, relative: &Path, open: impl FnOnce(&Path) -> Result<T>,
    ) -> Result<T> {
        let entry = self.receipt.files.iter().find(|entry| entry.path == relative)
            .context("File tidak tercatat dalam checkpoint torrent")?;
        let mut guards = Vec::new();
        let file = open_payload(root, relative, &mut guards)?;
        if FileIdentity::read(&file)? != entry.identity || file.metadata()?.len() != entry.length {
            bail!("Identitas atau ukuran file torrent berubah. Verifikasi ulang sebelum membuka file");
        }
        open(&root.join(relative))
    }

    /// Changing a checkpoint does not reconfigure a running handle or grant consent.
    pub fn with_transfer_policy(mut self, policy: crate::transfer::TransferPolicy) -> Result<Self> {
        policy.validate()?;
        self.policy = policy;
        Ok(self)
    }

    pub fn save_new(&self, path: &Path) -> Result<()> {
        self.validate()?;
        let bytes = serde_json::to_vec(self)?;
        if bytes.len() as u64 > MAX_CHECKPOINT_BYTES {
            bail!("Checkpoint melebihi 100 MiB");
        }
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0).custom_flags(0x00200000);
        }
        let mut file = options.open(path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_CHECKPOINT_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_CHECKPOINT_BYTES {
            bail!("Checkpoint melebihi 100 MiB");
        }
        let checkpoint: Self =
            serde_json::from_slice(&bytes).context("Checkpoint torrent rusak")?;
        checkpoint.validate()?;
        Ok(checkpoint)
    }
}

#[cfg(test)]
mod display_tests {
    use super::*;

    fn metadata(name: &str, lengths: &[u64]) -> Vec<u8> {
        let mut bytes = b"d4:infod5:filesl".to_vec();
        for (index, length) in lengths.iter().enumerate() {
            let path = format!("file-{index}.bin");
            bytes.extend_from_slice(format!("d6:lengthi{length}e4:pathl{}:{path}ee", path.len()).as_bytes());
        }
        let pieces = lengths.iter().sum::<u64>().div_ceil(16384) as usize * 20;
        bytes.extend_from_slice(format!("e4:name{}:{name}12:piece lengthi16384e6:pieces{pieces}:", name.len()).as_bytes());
        bytes.extend(std::iter::repeat_n(b'0', pieces));
        bytes.extend_from_slice(b"ee");
        bytes
    }

    fn checkpoint(metadata: Vec<u8>, selected: Vec<usize>) -> Result<TorrentCheckpoint> {
        // Synthetic identities keep this metainfo-only fixture independent of payload I/O.
        let receipt = ResumeReceipt {
            version: 1,
            files: [7, 11, 13].into_iter().enumerate().map(|(index, length)| Entry {
                path: format!("file-{index}.bin").into(), length,
                identity: FileIdentity { volume: 0, index: index as u64, created: 0 },
            }).collect(),
        };
        TorrentCheckpoint::new(metadata, selected, receipt)
    }

    #[test]
    fn display_summary_reads_name_and_only_selected_lengths_without_payload() -> Result<()> {
        let checkpoint = checkpoint(metadata("Arsip-é-中文", &[7, 11, 13]), vec![2, 0])?;
        let summary = checkpoint.display_summary()?;
        assert_eq!(summary.name.as_deref(), Some("Arsip-é-中文"));
        assert_eq!(summary.selected_bytes, 20);
        assert_eq!(checkpoint.uploaded_bytes(), 0);
        assert_eq!(checkpoint.transfer_policy(), crate::transfer::TransferPolicy::default());
        Ok(())
    }

    #[test]
    fn display_summary_rejects_duplicate_out_of_range_and_empty_selections() -> Result<()> {
        let checkpoint = checkpoint(metadata("Fixture", &[7, 11, 13]), vec![0])?;
        for selection in [vec![0, 0], vec![3], Vec::new(), vec![0; crate::MAX_TORRENT_FILES + 1]] {
            let mut invalid = checkpoint.clone();
            invalid.selected = selection;
            assert!(invalid.display_summary().is_err(), "invalid selection accepted: {:?}", invalid.selected);
        }
        Ok(())
    }

    #[test]
    fn display_summary_omits_empty_control_character_and_oversized_names() -> Result<()> {
        for name in [String::new(), "Fixture\nname".into(), "x".repeat(32768)] {
            let summary = checkpoint(metadata(&name, &[7, 11, 13]), vec![1])?.display_summary()?;
            assert!(summary.name.is_none());
            assert_eq!(summary.selected_bytes, 11);
        }
        Ok(())
    }

    #[test]
    fn display_summary_rejects_invalid_metainfo_and_excess_file_count() -> Result<()> {
        for bytes in [b"synthetic".to_vec(), b"d4:infodee".to_vec(), vec![b' '; crate::source::MAX_METADATA_BYTES + 1]] {
            let mut invalid = checkpoint(metadata("Fixture", &[7, 11, 13]), vec![0])?;
            invalid.metadata = bytes;
            assert!(invalid.display_summary().is_err());
        }
        let too_many = checkpoint(metadata("Fixture", &vec![1; crate::MAX_TORRENT_FILES + 1]), vec![0])?;
        assert!(too_many.display_summary().unwrap_err().to_string().contains("Jumlah file metadata"));
        Ok(())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn offline_verification_checks_selected_piece_boundaries_in_both_layouts() -> Result<()> {
        let mut contents = vec![b'a'; 12_000];
        contents.extend(std::iter::repeat_n(b'b', 16_000));
        contents.extend(std::iter::repeat_n(0, 1_000));
        contents.extend(std::iter::repeat_n(b'c', 10_000));
        let mut metadata = b"d4:infod5:filesl\
            d6:lengthi12000e4:pathl9:first.binee\
            d6:lengthi16000e4:pathl8:skip.binee\
            d4:attr1:p6:lengthi1000e4:pathl7:paddingee\
            d6:lengthi10000e4:pathl8:last.binee\
            d6:lengthi0e4:pathl9:empty.bineee\
            4:name7:Fixture12:piece lengthi16384e6:pieces60:".to_vec();
        for piece in contents.chunks(16_384) {
            let mut hash = Sha1::new();
            hash.update(piece);
            metadata.extend_from_slice(&hash.finish());
        }
        metadata.extend_from_slice(b"ee");

        for (version, old_name) in [(1, false), (2, false), (2, true)] {
            let root = tempfile::tempdir()?;
            let selected = [0, 2, 3, 4];
            let support = crate::storage::payload_path(Path::new("skip.bin"), 1, (version == 2).then_some(&selected), None);
            let support = if old_name {
                Path::new(crate::storage::OLD_SUPPORT_DIRECTORY).join("1.bin")
            } else {
                support
            };
            let paths = ["last.bin".into(), support.clone(), "empty.bin".into(), "first.bin".into()];
            let support = root.path().join(support);
            std::fs::create_dir_all(support.parent().unwrap())?;
            std::fs::write(root.path().join("first.bin"), &contents[..12_000])?;
            std::fs::write(&support, &contents[12_000..28_000])?;
            std::fs::write(root.path().join("last.bin"), &contents[29_000..])?;
            std::fs::write(root.path().join("empty.bin"), [])?;
            let receipt = ResumeReceipt::capture(root.path(), &paths)?;
            let mut checkpoint = TorrentCheckpoint::new(metadata.clone(), selected.to_vec(), receipt)?;
            checkpoint.version = version;
            assert_eq!(checkpoint.display_summary()?.selected_bytes, 22_000);

            let verified = checkpoint.verify_offline(root.path(), || false)?.unwrap();
            assert_eq!(verified.verified_bytes, 22_000);
            let paths: Vec<_> = verified.completed_files.unwrap().into_iter().map(|(path, _)| path).collect();
            assert_eq!(paths, ["first.bin", "last.bin", "empty.bin"].map(PathBuf::from));
            assert!(!root.path().join("padding").exists());
            assert!(checkpoint.verify_offline(root.path(), || true)?.is_none());

            let mut corrupted = contents[12_000..28_000].to_vec();
            corrupted[0] = b'x';
            std::fs::write(&support, corrupted)?;
            let verified = checkpoint.verify_offline(root.path(), || false)?.unwrap();
            assert_eq!(verified.verified_bytes, 10_000);
            assert!(verified.completed_files.is_none());

            std::fs::remove_file(&support)?;
            assert!(checkpoint.verify_offline(root.path(), || false).is_err());
            assert!(!support.exists());
        }
        Ok(())
    }

    #[test]
    fn older_checkpoints_default_off_and_invalid_limits_do_not_load() -> Result<()> {
        let root = tempfile::tempdir()?;
        std::fs::write(root.path().join("payload.bin"), b"fixture")?;
        let receipt = ResumeReceipt::capture(root.path(), &["payload.bin".into()])?;
        let checkpoint = TorrentCheckpoint::new(b"synthetic".to_vec(), vec![0], receipt)?;
        let mut value = serde_json::to_value(checkpoint)?;
        value.as_object_mut().unwrap().remove("policy");
        value.as_object_mut().unwrap().remove("uploaded_bytes");
        let record = root.path().join("checkpoint.json");
        std::fs::write(&record, serde_json::to_vec(&value)?)?;
        let loaded = TorrentCheckpoint::load(&record)?;
        assert_eq!(loaded.transfer_policy(), crate::transfer::TransferPolicy::default());
        assert_eq!(loaded.uploaded_bytes(), 0);
        value["policy"] = serde_json::json!({"seed_after_complete":true, "upload_bps":1});
        std::fs::write(&record, serde_json::to_vec(&value)?)?;
        assert!(TorrentCheckpoint::load(&record).is_err());
        Ok(())
    }

    #[test]
    fn receipt_roundtrip_pins_files_without_network_or_overwrite() -> Result<()> {
        let root = tempfile::tempdir()?;
        std::fs::write(root.path().join("payload.bin"), b"fixture")?;
        let receipt = ResumeReceipt::capture(root.path(), &["payload.bin".into()])?;
        let path = root.path().join("resume.json");
        receipt.save_new(&path)?;
        assert!(receipt.save_new(&path).is_err());
        let loaded = ResumeReceipt::load(&path)?;
        let verified = loaded.verify(root.path())?;
        assert_eq!(verified.file_count(), 1);
        assert!(std::fs::remove_file(root.path().join("payload.bin")).is_err());
        assert!(std::fs::write(root.path().join("payload.bin"), b"changed").is_err());
        drop(verified);
        std::fs::rename(
            root.path().join("payload.bin"),
            root.path().join("original.bin"),
        )?;
        std::fs::write(root.path().join("payload.bin"), b"fixture")?;
        assert!(loaded.verify(root.path()).is_err());
        assert_eq!(std::fs::read(root.path().join("payload.bin"))?, b"fixture");
        Ok(())
    }

    #[test]
    fn receipt_rejects_missing_resized_linked_and_invalid_records() -> Result<()> {
        let root = tempfile::tempdir()?;
        let payload = root.path().join("payload.bin");
        std::fs::write(&payload, b"fixture")?;
        let receipt = ResumeReceipt::capture(root.path(), &["payload.bin".into()])?;
        std::fs::write(&payload, b"short")?;
        assert!(receipt.verify(root.path()).is_err());
        std::fs::hard_link(&payload, root.path().join("alias.bin"))?;
        assert!(ResumeReceipt::capture(root.path(), &["payload.bin".into()]).is_err());
        std::fs::remove_file(&payload)?;
        assert!(receipt.verify(root.path()).is_err());
        assert!(ResumeReceipt::capture(root.path(), &["../escape.bin".into()]).is_err());
        let record = root.path().join("bad.json");
        for bytes in [
            b"{}".as_slice(),
            b"{\"version\":2,\"files\":[]}",
            b"truncated",
        ] {
            std::fs::write(&record, bytes)?;
            assert!(ResumeReceipt::load(&record).is_err());
        }
        std::fs::write(&record, vec![b' '; MAX_RECEIPT_BYTES as usize + 1])?;
        assert!(ResumeReceipt::load(&record).is_err());
        Ok(())
    }
}
