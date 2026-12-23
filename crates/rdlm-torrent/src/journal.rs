//! Immutable checkpoint generations with rotation after publication.

use anyhow::{bail, Context, Result};
use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
};

use crate::{destination::DestinationGuard, resume::TorrentCheckpoint};

const MAX_GENERATIONS: usize = 256;
const LOCK_NAME: &str = ".checkpoint.lock";
const STAGING_NAME: &str = ".checkpoint.staging";

fn generations(directory: &Path) -> Result<Vec<u64>> {
    let mut generations = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let Some(number) = name
            .strip_prefix("checkpoint-")
            .and_then(|name| name.strip_suffix(".json"))
        else {
            continue;
        };
        if number.len() != 20 || !number.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        generations.push(number.parse::<u64>()?);
    }
    generations.sort_unstable_by(|a, b| b.cmp(a));
    Ok(generations)
}

/// Caller supplies an existing private directory outside the torrent payload.
pub fn publish(directory: &Path, checkpoint: &TorrentCheckpoint) -> Result<u64> {
    publish_with(
        directory,
        |path| checkpoint.save_new(path),
        |path| fs::remove_file(path),
    )
}

fn lock_file(directory: &Path, write: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(write).create(write);
    #[cfg(windows)]
    {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        const OPEN_REPARSE_POINT: u32 = 0x00200000;
        const REPARSE_POINT: u32 = 0x400;
        let file = options
            .share_mode(1 | 2)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(directory.join(LOCK_NAME))?;
        if file.metadata()?.file_attributes() & REPARSE_POINT != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Lock checkpoint berupa reparse point",
            ));
        }
        Ok(file)
    }
    #[cfg(not(windows))]
    options.open(directory.join(LOCK_NAME))
}

fn generation_path(directory: &Path, generation: u64) -> PathBuf {
    directory.join(format!("checkpoint-{generation:020}.json"))
}

fn publish_with(
    directory: &Path,
    write_staging: impl FnOnce(&Path) -> Result<()>,
    remove_generation: impl FnMut(&Path) -> io::Result<()>,
) -> Result<u64> {
    let _guard = DestinationGuard::lock(directory)?;
    // Keep the lock file in place so all processes lock the same file after a crash.
    let lock = lock_file(directory, true)?;
    lock.lock()?;
    let existing = generations(directory)?;
    let generation = existing
        .first()
        .copied()
        .unwrap_or(0)
        .checked_add(1)
        .context("Nomor generasi checkpoint habis")?;
    let staging = directory.join(STAGING_NAME);
    match fs::remove_file(&staging) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("Staging checkpoint lama tidak bisa dibersihkan"),
    }
    let result = write_staging(&staging).and_then(|()| {
        // A hard link publishes the synced file without replacing an existing generation.
        fs::hard_link(&staging, generation_path(directory, generation))
            .context("Publikasi checkpoint gagal; generasi lama dipertahankan")
    });
    let _ = fs::remove_file(staging);
    result?;
    prune(directory, &existing, remove_generation);
    Ok(generation)
}

fn prune(
    directory: &Path,
    existing: &[u64],
    mut remove_generation: impl FnMut(&Path) -> io::Result<()>,
) {
    let excess = (existing.len() + 1).saturating_sub(MAX_GENERATIONS);
    if excess == 0 {
        return;
    }
    // Preserve the last readable checkpoint even if newer generations are corrupt.
    let mut fallback = None;
    for &generation in existing {
        match load_generation(directory, generation) {
            Ok(_) => {
                fallback = Some(generation);
                break;
            }
            Err(error) if error.is::<io::Error>() => return,
            Err(_) => {}
        }
    }
    for &generation in existing
        .iter()
        .rev()
        .filter(|&&id| Some(id) != fallback)
        .take(excess)
    {
        // The save already succeeded. Retry failed cleanup after the next save.
        let _ = remove_generation(&generation_path(directory, generation));
    }
}

fn load_generation(directory: &Path, generation: u64) -> Result<TorrentCheckpoint> {
    let path = generation_path(directory, generation);
    let metadata = fs::symlink_metadata(&path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            bail!("Checkpoint berupa reparse point");
        }
    }
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        bail!("Checkpoint bukan file reguler");
    }
    TorrentCheckpoint::load(&path)
}

fn recovery_lock(directory: &Path) -> Result<Option<File>> {
    match lock_file(directory, false) {
        Ok(file) => {
            file.lock_shared()?;
            Ok(Some(file))
        }
        // A legacy journal can be recovered without writing anything to it.
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Returns the newest structurally valid generation plus rejected generation numbers.
/// Payload identity and piece verification remain mandatory during restore.
pub fn recover(directory: &Path) -> Result<(u64, TorrentCheckpoint, Vec<u64>)> {
    let _guard = DestinationGuard::lock(directory)?;
    if let Some(_lock) = recovery_lock(directory)? {
        return recover_generations(directory);
    }
    let legacy = recover_generations(directory);
    // If the first writer arrived during the legacy scan, read again under its lock.
    if let Some(_lock) = recovery_lock(directory)? {
        return recover_generations(directory);
    }
    legacy
}

fn recover_generations(directory: &Path) -> Result<(u64, TorrentCheckpoint, Vec<u64>)> {
    let mut rejected = Vec::new();
    for generation in generations(directory)? {
        match load_generation(directory, generation) {
            Ok(checkpoint) => return Ok((generation, checkpoint, rejected)),
            Err(_) => rejected.push(generation),
        }
    }
    bail!(
        "Tidak ada generasi checkpoint valid; {} generasi ditolak",
        rejected.len()
    )
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::resume::ResumeReceipt;
    use std::{
        process::Command,
        thread,
        time::{Duration, Instant},
    };

    fn checkpoint() -> Result<TorrentCheckpoint> {
        let payload = tempfile::tempdir()?;
        fs::write(payload.path().join("data.bin"), b"data")?;
        let receipt = ResumeReceipt::capture(payload.path(), &["data.bin".into()])?;
        TorrentCheckpoint::new(b"synthetic".to_vec(), vec![0], receipt)
    }

    fn full_legacy_journal(directory: &Path, checkpoint: &TorrentCheckpoint) -> Result<()> {
        let first = generation_path(directory, 1);
        checkpoint.save_new(&first)?;
        for generation in 2..=MAX_GENERATIONS as u64 {
            fs::copy(&first, generation_path(directory, generation))?;
        }
        Ok(())
    }

    #[test]
    fn incomplete_staging_and_corrupt_generation_preserve_previous_checkpoint() -> Result<()> {
        let journal = tempfile::tempdir()?;
        let checkpoint = checkpoint()?;
        assert_eq!(publish(journal.path(), &checkpoint)?, 1);
        std::fs::write(journal.path().join(".checkpoint-interrupted.staging"), b"{")?;
        assert_eq!(recover(journal.path())?.0, 1);
        assert_eq!(publish(journal.path(), &checkpoint)?, 2);
        assert_eq!(recover(journal.path())?.0, 2);
        std::fs::write(
            journal.path().join("checkpoint-00000000000000000002.json"),
            b"{",
        )?;
        let (generation, _, rejected) = recover(journal.path())?;
        assert_eq!(generation, 1);
        assert_eq!(rejected, vec![2]);
        assert_eq!(publish(journal.path(), &checkpoint)?, 3);
        assert_eq!(recover(journal.path())?.0, 3);
        assert!(journal
            .path()
            .join("checkpoint-00000000000000000001.json")
            .is_file());
        Ok(())
    }

    #[test]
    fn rotation_preserves_the_only_valid_predecessor() -> Result<()> {
        let journal = tempfile::tempdir()?;
        let directory = journal.path();
        let checkpoint = checkpoint()?;
        let last = MAX_GENERATIONS as u64;
        checkpoint.save_new(&generation_path(directory, 1))?;
        for generation in 2..=last {
            fs::write(generation_path(directory, generation), b"{")?;
        }
        assert_eq!(recover(directory)?.0, 1);
        assert!(
            !directory.join(LOCK_NAME).exists(),
            "Legacy recovery wrote a lock file"
        );
        let published = publish(directory, &checkpoint)?;
        assert_eq!(published, last + 1);
        assert_eq!(generations(directory)?.len(), MAX_GENERATIONS);
        assert!(!generation_path(directory, 2).exists());
        assert_eq!(recover(directory)?.0, published);
        fs::write(generation_path(directory, published), b"{")?;
        assert_eq!(recover(directory)?.0, 1);
        Ok(())
    }

    #[test]
    fn disk_full_during_staging_preserves_checkpoints_and_allows_retry() -> Result<()> {
        let journal = tempfile::tempdir()?;
        let directory = journal.path();
        let checkpoint = checkpoint()?;
        full_legacy_journal(directory, &checkpoint)?;
        let before = generations(directory)?;
        let error = publish_with(
            directory,
            |staging| {
                fs::write(staging, b"{")?;
                Err(io::Error::from(io::ErrorKind::StorageFull).into())
            },
            |_| panic!("Rotation ran before publication"),
        )
        .unwrap_err();
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::StorageFull
        );
        assert!(!directory.join(STAGING_NAME).exists());
        assert_eq!(generations(directory)?, before);
        assert_eq!(recover(directory)?.0, MAX_GENERATIONS as u64);
        assert_eq!(publish(directory, &checkpoint)?, MAX_GENERATIONS as u64 + 1);
        assert_eq!(generations(directory)?.len(), MAX_GENERATIONS);
        Ok(())
    }

    #[test]
    #[ignore = "requires a disposable 128 MiB NTFS virtual disk labeled RDM-QA"]
    fn full_ntfs_volume_preserves_checkpoints_and_allows_retry() -> Result<()> {
        use std::{io::Write, os::windows::ffi::OsStrExt, ptr};
        use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetVolumeInformationW};

        let root = PathBuf::from(
            std::env::var_os("RDLM_JOURNAL_QA_VOLUME")
                .context("Set RDLM_JOURNAL_QA_VOLUME to the dedicated QA drive root")?,
        );
        let drive = root.to_str().context("Invalid QA drive root")?.as_bytes();
        assert!(matches!(drive, [b'A'..=b'Z' | b'a'..=b'z', b':', b'\\']));
        let wide: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
        let mut label = [0; 64];
        let mut filesystem = [0; 64];
        if unsafe {
            GetVolumeInformationW(
                wide.as_ptr(),
                label.as_mut_ptr(),
                label.len() as u32,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                filesystem.as_mut_ptr(),
                filesystem.len() as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        assert_eq!(String::from_utf16_lossy(&label).trim_end_matches('\0'), "RDM-QA");
        assert_eq!(String::from_utf16_lossy(&filesystem).trim_end_matches('\0'), "NTFS");
        let space = || -> io::Result<(u64, u64)> {
            let mut total = 0;
            let mut free = 0;
            if unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), ptr::null_mut(), &mut total, &mut free) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok((total, free))
        };

        let (capacity, free) = space()?;
        assert!((32 * 1024 * 1024..=128 * 1024 * 1024).contains(&capacity));
        assert!(free > capacity / 2, "Use a fresh QA volume");
        let journal = tempfile::tempdir_in(&root)?;
        let directory = journal.path();
        let mut checkpoint = checkpoint()?;
        full_legacy_journal(directory, &checkpoint)?;
        // Create the lock before filling the disk so the save reaches staging.
        drop(lock_file(directory, true)?);
        let last = MAX_GENERATIONS as u64;
        let before = generations(directory)?;
        let original = fs::read(generation_path(directory, last))?;
        // Force nonresident checkpoint data even if NTFS has space in the MFT for a new file.
        const METADATA_SIZE: usize = 64 * 1024;
        checkpoint.metadata = vec![0x5a; METADATA_SIZE];

        let filler_path = directory.join("qa-filler.bin");
        let mut filler = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&filler_path)?;
        let buffer = vec![0x5a; 1024 * 1024];
        let mut written = 0;
        loop {
            let (_, free) = space()?;
            if free == 0 {
                break;
            }
            let length = free.min(buffer.len() as u64);
            written += length;
            assert!(written <= capacity, "Filler exceeded the QA volume capacity");
            match filler.write_all(&buffer[..length as usize]) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::StorageFull => break,
                Err(error) => return Err(error.into()),
            }
        }
        filler.sync_all()?;
        drop(filler);
        let free = space()?.1;
        assert!(free < METADATA_SIZE as u64, "QA volume did not fill: {free} bytes free");
        let error = publish(directory, &checkpoint).unwrap_err();
        let io_error = error.downcast_ref::<io::Error>().context("Expected OS disk-full error")?;
        assert_eq!(io_error.kind(), io::ErrorKind::StorageFull, "{error:#}");
        println!("NTFS capacity {capacity} bytes, {free} bytes free, OS disk-full error: {io_error}");
        assert_eq!(generations(directory)?, before);
        assert_eq!(fs::read(generation_path(directory, last))?, original);
        assert_eq!(recover(directory)?.0, last);

        fs::remove_file(filler_path)?;
        assert_eq!(publish(directory, &checkpoint)?, last + 1);
        let (generation, recovered, rejected) = recover(directory)?;
        assert_eq!(generation, last + 1);
        assert!(rejected.is_empty());
        assert_eq!(recovered.metadata, checkpoint.metadata);
        assert_eq!(generations(directory)?.len(), MAX_GENERATIONS);
        assert_eq!(fs::read(generation_path(directory, last))?, original);
        assert!(!directory.join(STAGING_NAME).exists());
        journal.close()?;
        Ok(())
    }

    #[test]
    fn concurrent_writers_publish_distinct_generations_and_retry_cleanup() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let journal = tempfile::tempdir()?;
        let directory = journal.path();
        let checkpoint = checkpoint()?;
        full_legacy_journal(directory, &checkpoint)?;
        let oldest = generation_path(directory, 1);
        let locked = OpenOptions::new()
            .read(true)
            .share_mode(1 | 2)
            .open(&oldest)?;
        let mut published = thread::scope(|scope| -> Result<_> {
            let first = scope.spawn(|| publish(directory, &checkpoint));
            let second = scope.spawn(|| publish(directory, &checkpoint));
            Ok([first.join().unwrap()?, second.join().unwrap()?])
        })?;
        published.sort_unstable();
        let last = MAX_GENERATIONS as u64;
        assert_eq!(published, [last + 1, last + 2]);
        assert_eq!(recover(directory)?.0, last + 2);
        assert!(oldest.exists());
        assert_eq!(generations(directory)?.len(), MAX_GENERATIONS + 1);
        drop(locked);
        assert_eq!(publish(directory, &checkpoint)?, last + 3);
        assert_eq!(generations(directory)?.len(), MAX_GENERATIONS);
        assert!(!oldest.exists());
        Ok(())
    }

    #[test]
    fn killed_writer_recovers_before_publication_and_during_rotation() -> Result<()> {
        let checkpoint = checkpoint()?;
        let last = MAX_GENERATIONS as u64;
        for (phase, expected, count) in [
            ("staging", last, MAX_GENERATIONS),
            ("prune", last + 2, MAX_GENERATIONS + 1),
        ] {
            let journal = tempfile::tempdir()?;
            let directory = journal.path();
            full_legacy_journal(directory, &checkpoint)?;
            if phase == "prune" {
                checkpoint.save_new(&generation_path(directory, last + 1))?;
            }
            let mut child = Command::new(std::env::current_exe()?)
                .args(["--exact", "journal::tests::journal_writer_subprocess"])
                .env("RDLM_JOURNAL_TEST_DIR", directory)
                .env("RDLM_JOURNAL_TEST_PHASE", phase)
                .spawn()?;
            let deadline = Instant::now() + Duration::from_secs(10);
            let marker = directory.join("phase-ready");
            let ready = (|| -> Result<()> {
                while !marker.exists() {
                    if child.try_wait()?.is_some() || Instant::now() >= deadline {
                        bail!("Child did not reach {phase}");
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                Ok(())
            })();
            let killed = child.kill();
            let status = child.wait()?;
            ready?;
            killed?;
            assert!(!status.success());
            assert_eq!(recover(directory)?.0, expected, "{phase}");
            assert_eq!(generations(directory)?.len(), count, "{phase}");
            assert_eq!(directory.join(STAGING_NAME).exists(), phase == "staging");
            assert_eq!(publish(directory, &checkpoint)?, expected + 1, "{phase}");
            assert_eq!(generations(directory)?.len(), MAX_GENERATIONS, "{phase}");
            assert!(!directory.join(STAGING_NAME).exists());
        }
        Ok(())
    }

    #[test]
    fn journal_writer_subprocess() -> Result<()> {
        let Some(directory) = std::env::var_os("RDLM_JOURNAL_TEST_DIR") else {
            return Ok(());
        };
        let directory = Path::new(&directory);
        let phase = std::env::var("RDLM_JOURNAL_TEST_PHASE")?;
        let (_, checkpoint, _) = recover(directory)?;
        let wait_to_be_killed = || -> io::Result<()> {
            fs::write(directory.join("phase-ready"), b"")?;
            thread::sleep(Duration::from_secs(30));
            Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "Parent did not kill the writer",
            ))
        };
        let mut removed = false;
        publish_with(
            directory,
            |staging| {
                if phase == "staging" {
                    fs::write(staging, b"{")?;
                    wait_to_be_killed()?;
                }
                checkpoint.save_new(staging)
            },
            |path| {
                if removed {
                    wait_to_be_killed()?;
                }
                fs::remove_file(path)?;
                removed = true;
                Ok(())
            },
        )?;
        bail!("Writer exited without being killed")
    }
}
