//! Construct a video transfer command without invoking a shell.
//!
//! Transfer execution requires process-tree cancellation and an isolated
//! staging directory owned by the caller.

use std::path::Path;
use std::process::Stdio;

use tokio::process::Command;

use crate::video_metadata::{select_format, validate_page_url, VideoMetadata};
use crate::video_probe::isolated_command;

/// Build a transfer into an existing empty staging directory. The caller must
/// control that directory throughout the transfer and must validate and publish
/// the completed file separately. No caller-provided text becomes an option or
/// output template.
#[cfg_attr(not(all(windows, feature = "windows")), allow(dead_code))]
fn prepare_transfer(
    executable: &Path,
    ffmpeg: &Path,
    staging_dir: &Path,
    page_url: &str,
    metadata: &VideoMetadata,
    format_id: &str,
) -> Result<Command, String> {
    validate_page_url(page_url).map_err(str::to_owned)?;
    if !executable.is_absolute() || !executable.is_file() {
        return Err("Komponen video belum tersedia".into());
    }
    if !staging_dir.is_absolute() || !staging_dir.is_dir() {
        return Err("Folder sementara video tidak tersedia".into());
    }
    if std::fs::read_dir(staging_dir)
        .map_err(|_| "Folder sementara video tidak dapat dibaca")?
        .next()
        .is_some()
    {
        return Err("Folder sementara video tidak kosong".into());
    }
    let ffmpeg_available = ffmpeg.is_absolute() && ffmpeg.is_file();
    let selector = select_format(metadata, format_id, ffmpeg_available).map_err(str::to_owned)?;
    let mut cmd = isolated_command(executable, metadata.fast_youtube);
    cmd.args([
        "--no-playlist",
        "--no-overwrites",
        "--no-progress",
        "--no-simulate",
        "--format",
    ])
    .arg(selector)
    .arg("--paths")
    .arg(staging_dir)
    .arg("--output")
    .arg("video.%(ext)s");
    if format_id == crate::video_metadata::MP3 {
        cmd.args(["--extract-audio", "--audio-format", "mp3", "--audio-quality", "0"]);
    } else if metadata
        .formats
        .iter()
        .any(|f| f.id == format_id && !f.has_audio)
    {
        cmd.args(["--merge-output-format", "mkv"]);
    }
    // ffmpeg is passed explicitly even for combined formats when available.
    // Do not allow fallback to an unrelated executable in the user's PATH.
    if ffmpeg_available {
        cmd.arg("--ffmpeg-location").arg(ffmpeg);
    } else {
        cmd.arg("--ffmpeg-location").arg(staging_dir);
    }
    cmd.args(["--", page_url]);
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    Ok(cmd)
}

/// One transfer bound to its staging path. The caller must establish component
/// trust and retain exclusive control of the directory until publication or
/// confirmed cancellation has completed. A path alone does not guarantee this.
#[cfg(all(windows, feature = "windows"))]
#[allow(dead_code)] // Queue integration requires private staging and verified components.
pub(crate) struct ManagedTransfer {
    job: crate::video_job_windows::ManagedVideoJob,
    staging_dir: std::path::PathBuf,
}

#[cfg(all(windows, feature = "windows"))]
#[allow(dead_code)]
impl ManagedTransfer {
    pub(crate) fn finish_owned(&self, root: &Path, scratch: &Path) {
        if self.staging_dir == root.join("output") && self.cancel().is_ok() {
            let _ = self.job.cleanup_once(|| {
                let work = std::fs::remove_dir_all(scratch);
                std::fs::remove_dir_all(root).and(work)
            });
        }
    }
    pub(crate) fn new(staging_dir: &Path) -> std::io::Result<Self> {
        Ok(Self {
            job: crate::video_job_windows::ManagedVideoJob::new()?,
            staging_dir: staging_dir.to_owned(),
        })
    }

    pub(crate) fn poll(&self) -> std::io::Result<crate::video_lifecycle::Phase> {
        self.job.poll()
    }

    pub(crate) fn cancel(&self) -> std::io::Result<crate::video_lifecycle::Phase> {
        self.job.cancel()
    }

    pub(crate) fn publish(
        &self,
        destination: &Path,
        name: &std::ffi::OsStr,
    ) -> std::io::Result<Result<std::path::PathBuf, String>> {
        self.job
            .publish_staged(&self.staging_dir, destination, name)
    }

    pub(crate) fn start(
        &self,
        executable: &Path,
        ffmpeg: &Path,
        system_root: &Path,
        scratch: &Path,
        page_url: &str,
        metadata: &VideoMetadata,
        format_id: &str,
    ) -> Result<(), String> {
        use std::os::windows::ffi::OsStrExt;

        let command = prepare_transfer(
            executable,
            ffmpeg,
            &self.staging_dir,
            page_url,
            metadata,
            format_id,
        )?;
        let arguments: Vec<Vec<u16>> = command
            .as_std()
            .get_args()
            .map(|arg| arg.encode_wide().collect())
            .collect();
        let arguments: Vec<&[u16]> = arguments.iter().map(Vec::as_slice).collect();
        // Detached console tools still require valid standard handles.
        let mut stdout = self.job
            .start_with_stdout(executable, &arguments, system_root, scratch)
            .map_err(|_| "Komponen video gagal dijalankan.".to_owned())?;
        std::thread::Builder::new().spawn(move || {
            let _ = std::io::copy(&mut stdout, &mut std::io::sink());
        }).map_err(|_| "Keluaran komponen video gagal disiapkan.")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Fixture(std::path::PathBuf);
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "rdlm-video-command-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&root).unwrap();
            std::fs::create_dir(root.join("stage")).unwrap();
            std::fs::write(root.join("yt-dlp.exe"), b"not executed").unwrap();
            std::fs::write(root.join("ffmpeg.exe"), b"not executed").unwrap();
            Self(root)
        }
        fn command(&self, url: &str, format: &str) -> Result<Command, String> {
            let metadata = crate::video_metadata::parse_metadata(br#"{"formats":[{"format_id":"v","vcodec":"avc","acodec":"none"},{"format_id":"a","vcodec":"none","acodec":"aac","ext":"m4a"}]}"#).unwrap();
            prepare_transfer(
                &self.0.join("yt-dlp.exe"),
                &self.0.join("ffmpeg.exe"),
                &self.0.join("stage"),
                url,
                &metadata,
                format,
            )
        }

        fn install_fixture(&self) {
            let source = std::env::var_os("RDM_TRANSFER_FIXTURE_EXE")
                .expect("set RDM_TRANSFER_FIXTURE_EXE inside isolated test environment");
            std::fs::copy(source, self.0.join("yt-dlp.exe")).unwrap();
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[cfg(all(windows, feature = "windows"))]
    #[test]
    fn managed_transfer_rejects_invalid_url_before_process_creation() {
        use crate::video_lifecycle::{Outcome, Phase};

        let f = Fixture::new();
        let metadata = crate::video_metadata::parse_metadata(
            br#"{"formats":[{"format_id":"v","vcodec":"avc","acodec":"aac"}]}"#,
        )
        .unwrap();
        let job = ManagedTransfer::new(&f.0.join("stage")).unwrap();
        let result = job.start(
            &f.0.join("yt-dlp.exe"),
            &f.0.join("ffmpeg.exe"),
            Path::new("unused"),
            &f.0,
            "file:///private",
            &metadata,
            "v",
        );
        assert!(result.is_err());
        assert_eq!(job.poll().unwrap(), Phase::Starting);
        assert_eq!(job.cancel().unwrap(), Phase::Finished(Outcome::Cancelled));
        assert!(std::fs::read_dir(f.0.join("stage"))
            .unwrap()
            .next()
            .is_none());
    }

    #[cfg(all(windows, feature = "windows"))]
    #[test]
    #[ignore = "run fixture executables only in an isolated Windows Sandbox"]
    fn managed_pipeline_publishes_only_after_group_quiescence() {
        use crate::video_lifecycle::{Outcome, Phase};
        use std::ffi::OsStr;
        use std::time::{Duration, Instant};

        let f = Fixture::new();
        f.install_fixture();
        let stage = f.0.join("stage");
        let scratch = f.0.join("scratch");
        let destination = f.0.join("destination");
        std::fs::create_dir(&scratch).unwrap();
        std::fs::create_dir(&destination).unwrap();
        let metadata = crate::video_metadata::parse_metadata(br#"{"formats":[{"format_id":"v","vcodec":"avc","acodec":"none"},{"format_id":"a","vcodec":"none","acodec":"aac"}]}"#).unwrap();
        let system_root = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let job = ManagedTransfer::new(&stage).unwrap();
        job.start(
            &f.0.join("yt-dlp.exe"),
            &f.0.join("ffmpeg.exe"),
            &system_root,
            &scratch,
            "https://example.invalid/watch",
            &metadata,
            "v",
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while job.poll().unwrap() != Phase::ReadyToPublish && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(job.poll().unwrap(), Phase::ReadyToPublish);
        std::fs::write(destination.join("occupied.mp4"), b"existing").unwrap();
        assert!(job
            .publish(&destination, OsStr::new("occupied.mp4"))
            .unwrap()
            .is_err());
        assert_eq!(
            std::fs::read(destination.join("occupied.mp4")).unwrap(),
            b"existing"
        );
        assert_eq!(job.poll().unwrap(), Phase::ReadyToPublish);
        let result = job
            .publish(&destination, OsStr::new("result.mp4"))
            .unwrap()
            .unwrap();
        assert_eq!(std::fs::read(result).unwrap(), b"fixture video");
        assert_eq!(job.poll().unwrap(), Phase::Finished(Outcome::Succeeded));
    }

    #[cfg(all(windows, feature = "windows"))]
    #[test]
    #[ignore = "run fixture executables only in an isolated Windows Sandbox"]
    fn managed_transfer_cancel_after_quiescence_does_not_publish() {
        use crate::video_lifecycle::{Outcome, Phase};
        use std::ffi::OsStr;
        use std::time::{Duration, Instant};

        let f = Fixture::new();
        f.install_fixture();
        let stage = f.0.join("stage");
        let scratch = f.0.join("scratch");
        let destination = f.0.join("destination");
        std::fs::create_dir(&scratch).unwrap();
        std::fs::create_dir(&destination).unwrap();
        let metadata = crate::video_metadata::parse_metadata(br#"{"formats":[{"format_id":"v","vcodec":"avc","acodec":"none"},{"format_id":"a","vcodec":"none","acodec":"aac"}]}"#).unwrap();
        let system_root = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let job = ManagedTransfer::new(&stage).unwrap();
        job.start(
            &f.0.join("yt-dlp.exe"),
            &f.0.join("ffmpeg.exe"),
            &system_root,
            &scratch,
            "https://example.invalid/watch",
            &metadata,
            "v",
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while job.poll().unwrap() != Phase::ReadyToPublish && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(job.poll().unwrap(), Phase::ReadyToPublish);
        assert_eq!(job.cancel().unwrap(), Phase::Finished(Outcome::Cancelled));
        assert!(job.publish(&destination, OsStr::new("result.mp4")).is_err());
        assert!(!destination.join("result.mp4").exists());
        assert_eq!(
            std::fs::read(stage.join("video.mp4")).unwrap(),
            b"fixture video"
        );
    }

    #[cfg(all(windows, feature = "windows"))]
    #[test]
    #[ignore = "run fixture executables only in an isolated Windows Sandbox"]
    fn managed_pipeline_rejects_failed_process_with_final_looking_output() {
        use crate::video_job_windows::ManagedVideoJob;
        use crate::video_lifecycle::{Outcome, Phase};
        use std::os::windows::ffi::OsStrExt;
        use std::time::{Duration, Instant};

        let f = Fixture::new();
        f.install_fixture();
        let scratch = f.0.join("scratch");
        std::fs::create_dir(&scratch).unwrap();
        let cmd = f
            .command("https://example.invalid/failure-after-output", "v")
            .unwrap();
        let args: Vec<Vec<u16>> = cmd
            .as_std()
            .get_args()
            .map(|arg| arg.encode_wide().collect())
            .collect();
        let args: Vec<&[u16]> = args.iter().map(Vec::as_slice).collect();
        let system_root = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let job = ManagedVideoJob::new().unwrap();
        job.start(&f.0.join("yt-dlp.exe"), &args, &system_root, &scratch)
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while job.poll().unwrap() != Phase::Finished(Outcome::Failed) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(job.poll().unwrap(), Phase::Finished(Outcome::Failed));
        assert!(f.0.join("stage/video.mp4").exists());
        let destination = f.0.join("destination");
        std::fs::create_dir(&destination).unwrap();
        assert!(job
            .publish_staged(
                &f.0.join("stage"),
                &destination,
                std::ffi::OsStr::new("result.mp4")
            )
            .is_err());
        assert!(!destination.join("result.mp4").exists());
    }

    #[test]
    fn mp3_extracts_audio_while_original_keeps_its_codec() {
        let fixture = Fixture::new();
        for id in [crate::video_metadata::MP3, "a"] {
            let cmd = fixture.command("https://example.invalid/watch", id).unwrap();
            let args: Vec<_> = cmd.as_std().get_args().map(|arg| arg.to_str().unwrap()).collect();
            assert!(args.contains(&"bestaudio[format_id=a]"));
            assert!(!args.contains(&"--merge-output-format"));
            assert_eq!(args.contains(&"--extract-audio"), id == crate::video_metadata::MP3);
            assert_eq!(args.windows(2).any(|p| p == ["--audio-format", "mp3"]), id == crate::video_metadata::MP3);
        }
    }

    #[test]
    fn command_uses_only_validated_selector_and_owned_staging() {
        let f = Fixture::new();
        let cmd = f.command("https://example.invalid/watch?v=1", "v").unwrap();
        let args: Vec<_> = cmd
            .as_std()
            .get_args()
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        for flag in [
            "--ignore-config",
            "--no-plugin-dirs",
            "--no-cookies",
            "--no-cache-dir",
            "--no-remote-components",
            "--no-playlist",
            "--no-overwrites",
            "--no-simulate",
        ] {
            assert!(args.iter().any(|arg| arg == flag), "missing {flag}");
        }
        assert!(args
            .windows(2)
            .any(|pair| pair == ["--format", "best*[format_id=v]+best*[format_id=a]"]));
        assert!(cmd
            .as_std()
            .get_envs()
            .any(|(key, value)| key == "PATH" && value == Some(std::ffi::OsStr::new(""))));
        assert!(args
            .windows(2)
            .any(|pair| pair == ["--output", "video.%(ext)s"]));
        assert_eq!(
            &args[args.len() - 2..],
            ["--", "https://example.invalid/watch?v=1"]
        );
        assert!(f.command("https://example.invalid/", "v+a").is_err());
        assert!(f.command("file:///private", "v").is_err());
    }

    #[test]
    fn refuses_reused_staging_and_missing_ffmpeg_for_separate_audio() {
        let f = Fixture::new();
        std::fs::remove_file(f.0.join("ffmpeg.exe")).unwrap();
        assert!(f
            .command("https://example.invalid/", "v")
            .unwrap_err()
            .contains("ffmpeg"));
        std::fs::write(f.0.join("stage/existing"), b"keep").unwrap();
        assert!(f
            .command("https://example.invalid/", "v")
            .unwrap_err()
            .contains("tidak kosong"));
        assert_eq!(std::fs::read(f.0.join("stage/existing")).unwrap(), b"keep");
    }

    #[tokio::test]
    #[ignore = "run fixture executables only in an isolated Windows Sandbox"]
    async fn prepared_command_reaches_isolated_fixture_and_stages_expected_bytes() {
        let f = Fixture::new();
        f.install_fixture();
        let status = f
            .command("https://example.invalid/watch", "v")
            .unwrap()
            .status()
            .await
            .unwrap();
        assert!(status.success());
        assert_eq!(
            std::fs::read(f.0.join("stage/video.mp4")).unwrap(),
            b"fixture video"
        );
        assert!(!f.0.join("video.mp4").exists());
    }

    #[tokio::test]
    #[ignore = "run fixture executables only in an isolated Windows Sandbox"]
    async fn fixture_pipeline_keeps_existing_destination_until_user_selects_new_name() {
        use crate::video_output::{completed_staged_name, publish_no_replace};
        use std::ffi::OsStr;
        let f = Fixture::new();
        f.install_fixture();
        let stage = f.0.join("stage");
        let out = f.0.join("destination");
        std::fs::create_dir(&out).unwrap();
        std::fs::write(out.join("existing.mp4"), b"existing data").unwrap();
        let status = f
            .command("https://example.invalid/watch", "v")
            .unwrap()
            .status()
            .await
            .unwrap();
        assert!(status.success());
        let staged = completed_staged_name(&stage, status).unwrap();
        assert_eq!(staged, "video.mp4");
        assert!(publish_no_replace(
            &stage,
            OsStr::new("video.mp4"),
            &out,
            OsStr::new("existing.mp4")
        )
        .is_err());
        assert_eq!(
            std::fs::read(out.join("existing.mp4")).unwrap(),
            b"existing data"
        );
        assert_eq!(
            std::fs::read(stage.join("video.mp4")).unwrap(),
            b"fixture video"
        );
        let result =
            publish_no_replace(&stage, OsStr::new("video.mp4"), &out, OsStr::new("new.mp4"))
                .unwrap();
        assert_eq!(std::fs::read(result).unwrap(), b"fixture video");
    }

    #[tokio::test]
    #[ignore = "run fixture executables only in an isolated Windows Sandbox"]
    async fn failed_fixture_produces_only_partial_stage_and_never_publishes() {
        use crate::video_output::{completed_staged_name, publish_no_replace};
        use std::ffi::OsStr;
        let f = Fixture::new();
        f.install_fixture();
        let out = f.0.join("destination");
        std::fs::create_dir(&out).unwrap();
        let status = f
            .command("https://example.invalid/failure", "v")
            .unwrap()
            .status()
            .await
            .unwrap();
        assert!(!status.success());
        assert!(completed_staged_name(&f.0.join("stage"), status).is_err());
        assert!(publish_no_replace(
            &f.0.join("stage"),
            OsStr::new("video.mp4"),
            &out,
            OsStr::new("video.mp4")
        )
        .is_err());
        assert!(!out.join("video.mp4").exists());
        assert_eq!(
            std::fs::read(f.0.join("stage/video.mp4.part")).unwrap(),
            b"incomplete"
        );
    }

    #[tokio::test]
    #[ignore = "run fixture executables only in an isolated Windows Sandbox"]
    async fn failed_process_with_final_looking_file_is_not_accepted() {
        let f = Fixture::new();
        f.install_fixture();
        let stage = f.0.join("stage");
        let status = f
            .command("https://example.invalid/failure-after-output", "v")
            .unwrap()
            .status()
            .await
            .unwrap();
        assert!(!status.success());
        assert_eq!(
            std::fs::read(stage.join("video.mp4")).unwrap(),
            b"incomplete"
        );
        assert!(crate::video_output::completed_staged_name(&stage, status).is_err());
    }
}
