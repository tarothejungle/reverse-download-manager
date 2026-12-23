//! Publish a completed staged video without replacing an existing file.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::process::ExitStatus;

/// Locate a completed result only after the extractor has exited successfully.
///
/// The caller must own the staging directory and ensure that the extractor and
/// all its descendants have terminated before calling this function. The result
/// is not proof of media integrity, and the directory must remain unchanged
/// until publication is finished.
pub fn completed_staged_name(
    staging_directory: &Path,
    status: ExitStatus,
) -> Result<std::ffi::OsString, String> {
    if !status.success() {
        return Err("Unduhan video gagal. Hasil sementara tidak digunakan.".into());
    }
    completed_staged_name_after_success(staging_directory)
}

/// Caller must have independently confirmed successful process completion and
/// group quiescence, and must retain exclusive control of the staging directory.
pub(crate) fn completed_staged_name_after_success(
    staging_directory: &Path,
) -> Result<std::ffi::OsString, String> {
    if !staging_directory.is_absolute() {
        return Err("Folder sementara video tidak valid".into());
    }
    let mut entries = std::fs::read_dir(staging_directory)
        .map_err(|_| "Folder sementara video tidak dapat dibaca")?;
    let entry = entries
        .next()
        .ok_or("Hasil video tidak ditemukan")?
        .map_err(|_| "Hasil video tidak dapat diperiksa")?;
    if entries.next().is_some() {
        return Err("Hasil video sementara tidak lengkap atau tidak jelas".into());
    }
    let name = entry.file_name();
    let Some(name_str) = name.to_str() else {
        return Err("Nama hasil video tidak valid".into());
    };
    let Some(extension) = name_str.strip_prefix("video.") else {
        return Err("Nama hasil video tidak valid".into());
    };
    if extension.is_empty()
        || extension.len() > 12
        || !extension.bytes().all(|byte| byte.is_ascii_alphanumeric())
        || ["part", "ytdl", "tmp"]
            .iter()
            .any(|reserved| extension.eq_ignore_ascii_case(reserved))
    {
        return Err("Nama hasil video tidak valid".into());
    }
    let metadata =
        std::fs::symlink_metadata(entry.path()).map_err(|_| "Hasil video tidak dapat diperiksa")?;
    if !metadata.file_type().is_file() || metadata.len() == 0 {
        return Err("Hasil video kosong atau bukan file biasa".into());
    }
    Ok(name)
}

pub fn suggested_stem(title: &str) -> String {
    // Leave room for the extension and conflict numbering on Windows.
    let mut units = 0;
    let title: String = title.chars()
        .filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take_while(|c| { units += c.len_utf16(); units <= 220 })
        .collect();
    let name = crate::engine::sanitize_name(&title);
    if reserved_name(&name) { format!("_{name}") } else { name }
}

fn reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end_matches(' ').to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && (b'1'..=b'9').contains(&stem.as_bytes()[3]))
}

/// Publish an already-finished regular file from a private staging directory.
///
/// Both directories must be on the same volume and support hard links. The
/// link operation fails if the destination already exists, including if a
/// different process created it after the user selected the destination.
/// This function never deletes either file; the staging owner cleans up later.
pub fn publish_no_replace(
    staging_directory: &Path,
    staged_name: &OsStr,
    destination_directory: &Path,
    destination_name: &OsStr,
) -> Result<PathBuf, String> {
    fn single_name(name: &OsStr) -> bool {
        let mut parts = Path::new(name).components();
        if !matches!(parts.next(), Some(Component::Normal(_))) || parts.next().is_some() {
            return false;
        }
        let Some(name) = name.to_str() else {
            return false;
        };
        if name.is_empty()
            || name.ends_with(['.', ' '])
            || name.chars().any(|c| {
                c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            })
        {
            return false;
        }
        !reserved_name(name)
    }
    if !staging_directory.is_absolute()
        || !destination_directory.is_absolute()
        || !single_name(staged_name)
        || !single_name(destination_name)
    {
        return Err("Lokasi file video tidak valid".into());
    }
    let source = staging_directory.join(staged_name);
    let source_metadata = std::fs::symlink_metadata(&source)
        .map_err(|_| "Hasil video tidak ditemukan di folder sementara".to_owned())?;
    if !source_metadata.file_type().is_file() {
        return Err("Hasil video bukan file biasa".into());
    }
    let target = destination_directory.join(destination_name);
    std::fs::hard_link(&source, &target).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            "File tujuan sudah ada. Pilih nama lain.".to_owned()
        } else {
            "Hasil video tidak dapat dipindahkan tanpa menimpa file. Periksa folder dan sistem file.".to_owned()
        }
    })?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "rdlm-video-output-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&path).unwrap();
            std::fs::create_dir(path.join("stage")).unwrap();
            std::fs::create_dir(path.join("out")).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn exit_status(success: bool) -> ExitStatus {
        #[cfg(windows)]
        {
            use std::os::windows::process::ExitStatusExt;
            ExitStatus::from_raw(if success { 0 } else { 1 })
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            ExitStatus::from_raw(if success { 0 } else { 1 << 8 })
        }
    }

    #[test]
    fn completed_result_requires_success_one_nonempty_regular_video_file() {
        let f = Fixture::new();
        let stage = f.0.join("stage");
        assert!(completed_staged_name(&stage, exit_status(true)).is_err());
        for name in [
            "video.part",
            "video.ytdl",
            "video.tmp",
            "video.mp4.part",
            "other.mp4",
            "video.",
            "video.PART",
        ] {
            let path = stage.join(name);
            std::fs::write(&path, b"incomplete").unwrap();
            assert!(
                completed_staged_name(&stage, exit_status(true)).is_err(),
                "{name}"
            );
            std::fs::remove_file(path).unwrap();
        }
        let source = stage.join("video.mp4");
        std::fs::write(&source, []).unwrap();
        assert!(completed_staged_name(&stage, exit_status(true)).is_err());
        std::fs::write(&source, b"fixture").unwrap();
        assert!(completed_staged_name(&stage, exit_status(false)).is_err());
        assert_eq!(
            completed_staged_name(&stage, exit_status(true)).unwrap(),
            "video.mp4"
        );
        std::fs::write(stage.join("video.mp4.part"), b"partial").unwrap();
        assert!(completed_staged_name(&stage, exit_status(true)).is_err());
        assert_eq!(std::fs::read(source).unwrap(), b"fixture");
        assert!(!f.0.join("out").join("video.mp4").exists());
    }

    #[test]
    fn publishes_without_overwriting_and_leaves_staged_file() {
        let f = Fixture::new();
        let source = f.0.join("stage").join("video.mp4");
        let target = f.0.join("out").join("hasil.mp4");
        std::fs::write(&source, b"video baru").unwrap();
        std::fs::write(&target, b"file lama").unwrap();
        assert!(publish_no_replace(
            &f.0.join("stage"),
            OsStr::new("video.mp4"),
            &f.0.join("out"),
            OsStr::new("hasil.mp4")
        )
        .is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"file lama");
        assert_eq!(std::fs::read(&source).unwrap(), b"video baru");
        let published = publish_no_replace(
            &f.0.join("stage"),
            OsStr::new("video.mp4"),
            &f.0.join("out"),
            OsStr::new("baru.mp4"),
        )
        .unwrap();
        assert_eq!(std::fs::read(published).unwrap(), b"video baru");
        assert_eq!(std::fs::read(source).unwrap(), b"video baru");
    }

    #[test]
    fn rejects_paths_and_non_regular_output_without_creating_destination() {
        let f = Fixture::new();
        for name in [
            "../escape.mp4",
            ".",
            "nested/file.mp4",
            "",
            "video:stream",
            "CON.mp4",
            "LPT1.txt",
            "file. ",
            "evil\\file",
        ] {
            assert!(publish_no_replace(
                &f.0.join("stage"),
                OsStr::new(name),
                &f.0.join("out"),
                OsStr::new("file.mp4")
            )
            .is_err());
            assert!(publish_no_replace(
                &f.0.join("stage"),
                OsStr::new("file.mp4"),
                &f.0.join("out"),
                OsStr::new(name)
            )
            .is_err());
        }
        std::fs::create_dir(f.0.join("stage").join("directory")).unwrap();
        assert!(publish_no_replace(
            &f.0.join("stage"),
            OsStr::new("directory"),
            &f.0.join("out"),
            OsStr::new("file.mp4")
        )
        .is_err());
        assert!(!f.0.join("out").join("file.mp4").exists());
    }

    #[test]
    fn competing_publications_never_replace_the_winner() {
        use std::sync::{Arc, Barrier};
        let f = Fixture::new();
        let stage = f.0.join("stage");
        let out = f.0.join("out");
        std::fs::write(stage.join("one.mp4"), b"one").unwrap();
        std::fs::write(stage.join("two.mp4"), b"two").unwrap();
        let barrier = Arc::new(Barrier::new(2));
        let threads: Vec<_> = ["one.mp4", "two.mp4"]
            .into_iter()
            .map(|name| {
                let barrier = barrier.clone();
                let stage = stage.clone();
                let out = out.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    publish_no_replace(&stage, OsStr::new(name), &out, OsStr::new("result.mp4"))
                })
            })
            .collect();
        let results: Vec<_> = threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .collect();
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        let content = std::fs::read(out.join("result.mp4")).unwrap();
        assert!(content == b"one" || content == b"two");
        assert_eq!(std::fs::read(stage.join("one.mp4")).unwrap(), b"one");
        assert_eq!(std::fs::read(stage.join("two.mp4")).unwrap(), b"two");
    }
}
