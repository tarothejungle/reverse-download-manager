//! Payload I/O uses retained file handles, never reopens filenames after creation.

use crate::destination::DestinationGuard;
use anyhow::{bail, Context, Result};
use librqbit::{
    storage::{BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage},
    ManagedTorrentShared, TorrentMetadata,
};
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::{Component, Path},
    sync::{Arc, Mutex, Weak},
};

#[derive(Clone)]
pub(crate) struct GuardedStorageFactory(
    pub(crate) std::path::PathBuf,
    pub(crate) Option<crate::resume::ResumeReceipt>,
    pub(crate) StorageControl,
    pub(crate) Option<Vec<usize>>,
);

const SUPPORT_DIRECTORY: &str = ".rdm-piece-cache";
/// Name before 0.2.57. Torrents started back then keep it until they finish.
pub(crate) const OLD_SUPPORT_DIRECTORY: &str = ".rdlm-piece-cache";

pub(crate) fn payload_path(
    path: &Path,
    index: usize,
    selected: Option<&[usize]>,
    receipt: Option<&crate::resume::ResumeReceipt>,
) -> std::path::PathBuf {
    if selected.is_some_and(|selected| !selected.contains(&index)) {
        let old = receipt.is_some_and(|receipt| receipt.uses_directory(OLD_SUPPORT_DIRECTORY));
        std::path::PathBuf::from(if old { OLD_SUPPORT_DIRECTORY } else { SUPPORT_DIRECTORY }).join(format!("{index}.bin"))
    } else {
        path.to_owned()
    }
}

pub(crate) fn validate_support_namespace<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Result<()> {
    for path in paths {
        if path.components().next().is_some_and(|part| [SUPPORT_DIRECTORY, OLD_SUPPORT_DIRECTORY]
            .iter().any(|name| part.as_os_str().to_string_lossy().eq_ignore_ascii_case(name))) {
            bail!("Nama torrent memakai folder internal RDM yang dicadangkan");
        }
    }
    Ok(())
}

#[derive(Clone, Default)]
pub(crate) struct StorageControl(Arc<Mutex<Weak<Payload>>>);

impl StorageControl {
    pub(crate) fn receipt(&self) -> Result<crate::resume::ResumeReceipt> {
        let payload = self
            .0
            .lock()
            .unwrap()
            .upgrade()
            .context("Storage torrent sudah dilepas")?;
        let locked = payload
            .files
            .iter()
            .map(|file| file.as_ref().map(|file| file.lock().unwrap()))
            .collect::<Vec<_>>();
        crate::resume::ResumeReceipt::from_open_files(
            locked
                .iter()
                .enumerate()
                .filter_map(|(index, file)| {
                    file.as_ref()
                        .map(|file| (payload.paths[index].clone(), &**file))
                })
                .collect(),
        )
    }
}

impl StorageFactory for GuardedStorageFactory {
    type Storage = GuardedStorage;

    fn create(&self, _: &ManagedTorrentShared, _: &TorrentMetadata) -> Result<Self::Storage> {
        Ok(GuardedStorage {
            root: self.0.clone(),
            receipt: self.1.clone(),
            control: self.2.clone(),
            selected: self.3.clone(),
            state: Mutex::new(None),
        })
    }

    fn clone_box(&self) -> BoxStorageFactory {
        self.clone().boxed()
    }
}

struct Payload {
    files: Vec<Option<Mutex<File>>>,
    lengths: Vec<u64>,
    paths: Vec<std::path::PathBuf>,
    _directories: HashMap<std::path::PathBuf, DestinationGuard>,
}

pub(crate) struct GuardedStorage {
    root: std::path::PathBuf,
    receipt: Option<crate::resume::ResumeReceipt>,
    control: StorageControl,
    selected: Option<Vec<usize>>,
    state: Mutex<Option<Arc<Payload>>>,
}

#[cfg(test)]
fn create_file(
    root: &Path,
    relative: &Path,
    directories: &mut HashMap<std::path::PathBuf, DestinationGuard>,
) -> Result<File> {
    open_file(root, relative, directories, None)
}

fn open_file(
    root: &Path,
    relative: &Path,
    directories: &mut HashMap<std::path::PathBuf, DestinationGuard>,
    resume: Option<(&crate::resume::ResumeReceipt, u64)>,
) -> Result<File> {
    let components = relative.components().collect::<Vec<_>>();
    if components.is_empty()
        || components
            .iter()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        bail!("Path payload torrent tidak relatif atau tidak aman");
    }
    let mut parent = root.to_owned();
    lock_directory(&parent, directories)?;
    for component in &components[..components.len() - 1] {
        parent.push(component.as_os_str());
        match if resume.is_some() {
            Ok(())
        } else {
            std::fs::create_dir(&parent)
        } {
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error.into()),
        }
        lock_directory(&parent, directories)?;
    }
    let path = parent.join(components.last().unwrap().as_os_str());
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create_new(resume.is_none());
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1).custom_flags(0x00200000);
    }
    if let Some((receipt, length)) = resume {
        return receipt.open_existing(relative, length, &options, &path);
    }
    Ok(options
        .open(path)
        .context("File torrent sudah ada atau tidak dapat dibuat tanpa penimpaan")?)
}

fn lock_directory(
    path: &Path,
    directories: &mut HashMap<std::path::PathBuf, DestinationGuard>,
) -> Result<()> {
    if !directories.contains_key(path) {
        if directories.len() > crate::MAX_TORRENT_DIRECTORIES {
            bail!("Storage torrent melebihi batas folder");
        }
        directories.insert(path.to_owned(), DestinationGuard::lock(path)?);
    }
    Ok(())
}

impl GuardedStorage {
    fn payload(&self) -> Result<Arc<Payload>> {
        self.state
            .lock()
            .unwrap()
            .clone()
            .context("Storage torrent tidak aktif")
    }

    fn check_range(payload: &Payload, id: usize, offset: u64, length: usize) -> Result<()> {
        let maximum = *payload
            .lengths
            .get(id)
            .context("ID file torrent tidak valid")?;
        if offset
            .checked_add(u64::try_from(length)?)
            .is_none_or(|end| end > maximum)
        {
            bail!("Operasi storage melewati ukuran file torrent");
        }
        Ok(())
    }
}

impl TorrentStorage for GuardedStorage {
    fn init(&mut self, _: &ManagedTorrentShared, metadata: &TorrentMetadata) -> Result<()> {
        if self.state.lock().unwrap().is_some() {
            bail!("Storage torrent sudah diinisialisasi");
        }
        if metadata.file_infos.len() > crate::MAX_TORRENT_FILES {
            bail!("Torrent melebihi batas 4096 file");
        }
        let mut directories = HashMap::new();
        let mut files = Vec::new();
        let paths: Vec<_> = metadata.file_infos.iter().enumerate()
            .map(|(index, info)| payload_path(&info.relative_filename, index, self.selected.as_deref(), self.receipt.as_ref())).collect();
        if self.selected.is_some() {
            validate_support_namespace(metadata.file_infos.iter().map(|info| info.relative_filename.as_path()))?;
        }
        for (index, info) in metadata.file_infos.iter().enumerate() {
            files.push(if info.attrs.padding {
                None
            } else {
                let file = open_file(
                    &self.root,
                    &paths[index],
                    &mut directories,
                    self.receipt.as_ref().map(|receipt| (receipt, info.len)),
                )?;
                if self.receipt.is_none() {
                    // Pin the logical length before the first receipt, including boundary-piece cache files.
                    file.set_len(info.len)?;
                }
                Some(Mutex::new(file))
            });
        }
        let payload = Arc::new(Payload {
            files,
            lengths: metadata.file_infos.iter().map(|info| info.len).collect(),
            paths,
            _directories: directories,
        });
        *self.control.0.lock().unwrap() = Arc::downgrade(&payload);
        *self.state.lock().unwrap() = Some(payload);
        Ok(())
    }

    fn pread_exact(&self, id: usize, offset: u64, buf: &mut [u8]) -> Result<()> {
        let payload = self.payload()?;
        Self::check_range(&payload, id, offset, buf.len())?;
        match payload
            .files
            .get(id)
            .context("ID file torrent tidak valid")?
        {
            Some(file) => {
                let mut file = file.lock().unwrap();
                file.seek(SeekFrom::Start(offset))?;
                file.read_exact(buf)?;
            }
            None => buf.fill(0),
        }
        Ok(())
    }

    fn pwrite_all(&self, id: usize, offset: u64, buf: &[u8]) -> Result<()> {
        let payload = self.payload()?;
        Self::check_range(&payload, id, offset, buf.len())?;
        if let Some(file) = payload
            .files
            .get(id)
            .context("ID file torrent tidak valid")?
        {
            let mut file = file.lock().unwrap();
            file.seek(SeekFrom::Start(offset))?;
            file.write_all(buf)?;
        }
        Ok(())
    }

    fn ensure_file_length(&self, id: usize, length: u64) -> Result<()> {
        let payload = self.payload()?;
        if *payload
            .lengths
            .get(id)
            .context("ID file torrent tidak valid")?
            != length
        {
            bail!("Ukuran file tidak sesuai metadata torrent");
        }
        if let Some(file) = payload
            .files
            .get(id)
            .context("ID file torrent tidak valid")?
        {
            file.lock().unwrap().set_len(length)?;
        }
        Ok(())
    }

    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        let payload = self
            .state
            .lock()
            .unwrap()
            .take()
            .context("Storage torrent sudah dipindahkan")?;
        Ok(Box::new(Self {
            root: self.root.clone(),
            receipt: self.receipt.clone(),
            control: self.control.clone(),
            selected: self.selected.clone(),
            state: Mutex::new(Some(payload)),
        }))
    }

    fn remove_file(&self, _: usize, _: &Path) -> Result<()> {
        bail!("Penghapusan payload torrent memerlukan tindakan pengguna terpisah")
    }

    fn remove_directory_if_empty(&self, _: &Path) -> Result<()> {
        bail!("Penghapusan folder torrent tidak dilakukan otomatis")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_layout_separates_support_files_and_reserves_namespace() -> Result<()> {
        let selected = [0, 2];
        assert_eq!(payload_path(Path::new("nested/wanted.bin"), 2, Some(&selected), None), Path::new("nested/wanted.bin"));
        assert_eq!(payload_path(Path::new("private/skip.bin"), 1, Some(&selected), None), Path::new(".rdm-piece-cache/1.bin"));
        assert_eq!(payload_path(Path::new("private/skip.bin"), 1, None, None), Path::new("private/skip.bin"));
        assert!(validate_support_namespace([Path::new(".RDM-PIECE-CACHE/injected.bin")]).is_err());
        assert!(validate_support_namespace([Path::new(".rdlm-piece-cache/injected.bin")]).is_err());
        validate_support_namespace([Path::new("nested/.rdm-piece-cache/file.bin")])?;
        Ok(())
    }

    #[test]
    fn shared_parent_guards_are_reused() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut guards = HashMap::new();
        let first = create_file(root.path(), Path::new("nested/first.bin"), &mut guards)?;
        let count = guards.len();
        let second = create_file(root.path(), Path::new("nested/second.bin"), &mut guards)?;
        assert_eq!(count, 2);
        assert_eq!(guards.len(), count);
        drop((first, second));
        Ok(())
    }

    #[test]
    fn retained_storage_checks_ranges_padding_and_take() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut guards = HashMap::new();
        let file = create_file(root.path(), Path::new("data.bin"), &mut guards)?;
        let storage = GuardedStorage {
            root: root.path().to_owned(),
            receipt: None,
            control: StorageControl::default(),
            selected: None,
            state: Mutex::new(Some(Arc::new(Payload {
                files: vec![Some(Mutex::new(file)), None],
                lengths: vec![8, 4],
                paths: vec!["data.bin".into(), "padding".into()],
                _directories: guards,
            }))),
        };
        storage.ensure_file_length(0, 8)?;
        storage.pwrite_all(0, 2, b"test")?;
        let mut bytes = [0; 4];
        storage.pread_exact(0, 2, &mut bytes)?;
        assert_eq!(&bytes, b"test");
        assert!(storage.pwrite_all(0, 7, b"no").is_err());
        assert!(storage.pread_exact(0, u64::MAX, &mut bytes).is_err());
        assert!(storage.ensure_file_length(0, 9).is_err());
        assert!(storage.pwrite_all(2, 0, b"").is_err());
        storage.pwrite_all(1, 0, b"data")?;
        storage.pread_exact(1, 0, &mut bytes)?;
        assert_eq!(bytes, [0; 4]);
        assert!(storage.pwrite_all(1, 1, b"data").is_err());
        let moved = storage.take()?;
        assert!(storage.take().is_err());
        assert!(storage.pread_exact(0, 0, &mut bytes).is_err());
        moved.pread_exact(0, 2, &mut bytes)?;
        assert_eq!(&bytes, b"test");
        assert!(moved.remove_file(0, Path::new("data.bin")).is_err());
        assert!(moved.remove_directory_if_empty(root.path()).is_err());
        drop(moved);
        assert_eq!(std::fs::metadata(root.path().join("data.bin"))?.len(), 8);
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn injected_nested_junction_cannot_receive_payload() -> Result<()> {
        let root = tempfile::tempdir()?;
        let outside = tempfile::tempdir()?;
        let link = root.path().join("nested");
        let result = std::process::Command::new("cmd.exe")
            .args(["/D", "/C", "mklink", "/J"])
            .arg(&link)
            .arg(outside.path())
            .output()?;
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let rejected = create_file(
            root.path(),
            Path::new("nested/file.bin"),
            &mut HashMap::new(),
        )
        .is_err();
        std::fs::remove_dir(&link)?;
        assert!(rejected);
        assert_eq!(std::fs::read_dir(outside.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn injected_file_is_never_overwritten() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("keep.bin");
        std::fs::write(&path, b"untouched")?;
        assert!(create_file(root.path(), Path::new("keep.bin"), &mut HashMap::new()).is_err());
        assert_eq!(std::fs::read(path)?, b"untouched");
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn payload_handle_blocks_replacement_and_external_write() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut guards = HashMap::new();
        let file = create_file(root.path(), Path::new("nested/file.bin"), &mut guards)?;
        let path = root.path().join("nested/file.bin");
        assert!(std::fs::remove_file(&path).is_err());
        assert!(std::fs::OpenOptions::new().write(true).open(&path).is_err());
        assert!(std::fs::rename(root.path().join("nested"), root.path().join("moved")).is_err());
        drop(file);
        drop(guards);
        std::fs::remove_file(path)?;
        Ok(())
    }
}
