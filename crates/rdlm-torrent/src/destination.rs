//! Reject redirected ancestors and retain directory handles while a torrent is managed.

use anyhow::{bail, Result};
use std::{fs::File, path::Path};

pub(crate) struct DestinationGuard {
    _handles: Vec<File>,
}

impl DestinationGuard {
    pub(crate) fn acquire(folder: &Path) -> Result<Self> {
        let guard = Self::lock(folder)?;
        if std::fs::read_dir(folder)?.next().is_some() {
            bail!("Folder torrent harus kosong");
        }
        Ok(guard)
    }

    pub(crate) fn lock(folder: &Path) -> Result<Self> {
        if !folder.is_absolute() {
            bail!("Folder torrent harus absolut");
        }
        let mut handles = Vec::new();
        // Pin parents before opening children through their paths.
        for ancestor in folder.ancestors().collect::<Vec<_>>().into_iter().rev() {
            let metadata = std::fs::symlink_metadata(ancestor)?;
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                bail!("Folder torrent dan leluhurnya tidak boleh berupa symlink");
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
                const REPARSE_POINT: u32 = 0x400;
                const BACKUP_SEMANTICS: u32 = 0x02000000;
                const OPEN_REPARSE_POINT: u32 = 0x00200000;
                if metadata.file_attributes() & REPARSE_POINT != 0 {
                    bail!("Folder torrent tidak boleh melewati junction atau reparse point");
                }
                let handle = std::fs::OpenOptions::new()
                    .read(true)
                    .share_mode(1 | 2)
                    .custom_flags(BACKUP_SEMANTICS | OPEN_REPARSE_POINT)
                    .open(ancestor)?;
                if handle.metadata()?.file_attributes() & REPARSE_POINT != 0 {
                    bail!("Folder berubah menjadi reparse point");
                }
                handles.push(handle);
            }
            #[cfg(not(windows))]
            handles.push(File::open(ancestor)?);
        }
        Ok(Self { _handles: handles })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonempty_destination_preserves_existing_file() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let file = folder.path().join("keep.txt");
        std::fs::write(&file, b"keep")?;
        assert!(DestinationGuard::acquire(folder.path()).is_err());
        assert_eq!(std::fs::read(file)?, b"keep");
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn locked_destination_cannot_be_renamed_until_guard_dropped() -> Result<()> {
        let root = tempfile::tempdir()?;
        let folder = root.path().join("payload");
        let renamed = root.path().join("moved");
        std::fs::create_dir(&folder)?;
        let guard = DestinationGuard::acquire(&folder)?;
        assert!(std::fs::rename(&folder, &renamed).is_err());
        drop(guard);
        std::fs::rename(folder, renamed)?;
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn junction_ancestor_rejected_without_touching_target() -> Result<()> {
        let root = tempfile::tempdir()?;
        let target = root.path().join("real");
        let link = root.path().join("redirect");
        std::fs::create_dir_all(target.join("payload"))?;
        let result = std::process::Command::new("cmd.exe")
            .args(["/D", "/C", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .output()?;
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let rejected = DestinationGuard::acquire(&link.join("payload")).is_err();
        // Remove the junction itself, never recursively remove its target.
        std::fs::remove_dir(&link)?;
        assert!(rejected);
        assert_eq!(std::fs::read_dir(target.join("payload"))?.count(), 0);
        Ok(())
    }
}
