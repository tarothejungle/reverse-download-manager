//! Single-instance coordination:
//!
//! - `<config_dir>/app.lock` — an exclusively-locked marker file; acquiring
//!   it fails when another instance runs.
//! - `<config_dir>/app.port` — the port of this instance's single-instance
//!   RPC server, written after bind and deleted on exit.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub fn lock_path(config_dir: &Path) -> PathBuf {
    config_dir.join("app.lock")
}

pub fn port_path(config_dir: &Path) -> PathBuf {
    config_dir.join("app.port")
}

#[derive(Debug)]
pub struct InstanceLock {
    _file: fs::File,
    path: PathBuf,
}

#[derive(Debug)]
pub enum LockError {
    /// Another instance is running (the lock is held elsewhere).
    InUse,
    Io(io::Error),
}

impl std::fmt::Display for LockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LockError::InUse => write!(
                f,
                "another instance is running (lock {path:?})",
                path = self_in_use()
            ),
            LockError::Io(e) => write!(f, "instance lock: {e}"),
        }
    }
}

fn self_in_use() -> String {
    "app.lock".to_owned()
}

impl std::error::Error for LockError {}

/// Acquires the single-instance lock, creating `config_dir` as needed.
pub fn acquire(config_dir: &Path) -> Result<InstanceLock, LockError> {
    fs::create_dir_all(config_dir).map_err(LockError::Io)?;
    let path = lock_path(config_dir);
    // Existing markers may be left after a crash. File existence does not
    // establish ownership; acquire the OS lock exactly once on either path.
    let file = match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            fs::OpenOptions::new()
                .write(true)
                .open(&path)
                .map_err(LockError::Io)?
        }
        Err(e) => return Err(LockError::Io(e)),
    };
    file.try_lock().map_err(|_| LockError::InUse)?;
    Ok(InstanceLock { _file: file, path })
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        let _ = self._file.unlock();
        let _ = fs::remove_file(&self.path);
    }
}

/// Persists the RPC port.
pub fn write_port(config_dir: &Path, port: u16) -> io::Result<()> {
    fs::create_dir_all(config_dir)?;
    fs::write(port_path(config_dir), port.to_string())
}

/// Reads the RPC port of a running instance.
pub fn read_port(config_dir: &Path) -> io::Result<Option<u16>> {
    match fs::read_to_string(port_path(config_dir)) {
        Ok(text) => Ok(text.trim().parse().ok()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub fn remove_port(config_dir: &Path) {
    let _ = fs::remove_file(port_path(config_dir));
}
