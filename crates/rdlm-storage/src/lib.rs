//! Transactional JSON persistence.
//!
//! Each save:
//!
//! 1. Serialize to text.
//! 2. Write to `<name>.tmp`.
//! 3. Atomically move the tmp file over the target name
//!    (`MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)` on
//!    Windows, plain `rename` on Unix which replaces atomically).
//!
//! One file per record.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;

/// A directory-backed key/value JSON store. Keys are file names.
#[derive(Debug, Clone)]
pub struct JsonStore {
    dir: PathBuf,
}

impl JsonStore {
    pub fn new(dir: impl Into<PathBuf>) -> io::Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        Ok(JsonStore { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Serialize `value`, write to `<name>.tmp`, then atomically replace
    /// `<name>`.
    pub fn save<T: Serialize>(&self, name: &str, value: &T) -> io::Result<()> {
        let text = serde_json::to_string(value)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        self.save_text(name, &text)
    }

    pub fn save_text(&self, name: &str, text: &str) -> io::Result<()> {
        let tmp = self.dir.join(format!("{name}.tmp"));
        fs::write(&tmp, text)?;
        atomic_replace_file(&tmp, &self.path(name))
    }

    /// Returns `Ok(None)` when the file does not exist.
    pub fn load<T: DeserializeOwned>(&self, name: &str) -> io::Result<Option<T>> {
        let text = match fs::read_to_string(self.path(name)) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    pub fn read_text(&self, name: &str) -> io::Result<Option<String>> {
        match fs::read_to_string(self.path(name)) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn exists(&self, name: &str) -> bool {
        self.path(name).exists()
    }

    pub fn delete(&self, name: &str) -> io::Result<()> {
        match fs::remove_file(self.path(name)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }
}

/// Move `from` over `to`, replacing `to` atomically when it already exists.
/// Used e.g. to promote `<name>.rdlm` to `<name>` on completion.
pub fn atomic_replace_file(from: &Path, to: &Path) -> io::Result<()> {
    atomic_replace_impl(from, to)
}

#[cfg(windows)]
fn atomic_replace_impl(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let from_w: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to_w: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();

    // SAFETY: both buffers are correctly NUL-terminated UTF-16 paths and stay
    // valid for the duration of the call.
    let ok = unsafe {
        MoveFileExW(
            from_w.as_ptr(),
            to_w.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
fn atomic_replace_impl(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!("rdlm-store-test-{}", std::process::id()));
        let store = JsonStore::new(&dir).unwrap();
        store.save("a.json", &serde_json::json!({"v": 7})).unwrap();
        let v: serde_json::Value = store.load("a.json").unwrap().unwrap();
        assert_eq!(v["v"], 7);
        store.save_text("a.json", "not json").unwrap();
        assert!(
            store.load::<serde_json::Value>("a.json").is_err(),
            "loading invalid JSON must fail"
        );
        // overwrite works
        store.save("a.json", &serde_json::json!({"v": 8})).unwrap();
        let v: serde_json::Value = store.load("a.json").unwrap().unwrap();
        assert_eq!(v["v"], 8);
        store.delete("a.json").unwrap();
        assert!(store.load::<serde_json::Value>("a.json").unwrap().is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
