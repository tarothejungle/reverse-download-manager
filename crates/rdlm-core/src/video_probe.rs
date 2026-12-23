//! Isolated metadata probe for an explicitly supplied yt-dlp executable.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

#[cfg(any(test, not(all(windows, feature = "windows"))))]
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::video_metadata::{parse_metadata, validate_page_url, VideoMetadata};

const MAX_METADATA: u64 = 8 * 1024 * 1024;

#[cfg(all(windows, feature = "windows"))]
pub(crate) fn verify_bundle(executable: &Path) -> Result<Vec<std::fs::File>, String> {
    use std::io::Read;
    let dir = executable.parent().ok_or("Lokasi komponen tidak valid.")?;
    let mut files = Vec::new();
    for line in include_str!("../../../installer/video-tools.sha256").lines() {
        let (expected, name) = line.split_once(' ').ok_or("Manifest video tidak valid.")?;
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1);
        }
        let mut file = options
            .open(dir.join(name))
            .map_err(|_| format!("Komponen {name} belum tersedia."))?;
        let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
        let mut buffer = vec![0; 65536];
        loop {
            let n = file
                .read(&mut buffer)
                .map_err(|_| "Komponen video gagal dibaca.")?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        let actual: String = hash
            .finish()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if actual != expected {
            return Err(format!("Pemeriksaan integritas {name} gagal."));
        }
        files.push(file);
    }
    Ok(files)
}
#[cfg(all(windows, feature = "windows"))]
const TERMINATION_GRACE: Duration = Duration::from_secs(5);

#[cfg(all(windows, feature = "windows"))]
fn termination_confirmation_expired(since: std::time::Instant, now: std::time::Instant) -> bool {
    now.saturating_duration_since(since) >= TERMINATION_GRACE
}

// Keep only validated metadata in the desktop process, never signed stream URLs.
struct RecentVideo {
    page: String,
    at: std::time::Instant,
    data: VideoMetadata,
}

impl RecentVideo {
    fn matches(&self, page: &str, selected: Option<&str>) -> bool {
        self.page == page && self.at.elapsed() < Duration::from_secs(120)
            && selected.is_none_or(|id| crate::video_metadata::select_format(&self.data, id, true).is_ok())
    }
}

static RECENT: std::sync::Mutex<Vec<RecentVideo>> = std::sync::Mutex::new(Vec::new());

fn remember(page: &str, data: &VideoMetadata) {
    // Only cache canonical watch links; pasted URLs can carry private query parameters.
    let Some(id) = page.strip_prefix("https://www.youtube.com/watch?v=") else { return };
    if crate::video_metadata::youtube_page(id).is_err() || data.formats.len() > 256 || data.audio_formats.len() > 256 { return; }
    if let Ok(mut entries) = RECENT.lock() {
        entries.retain(|e| e.page != page && e.at.elapsed() < Duration::from_secs(120));
        if entries.len() >= 8 { entries.remove(0); }
        entries.push(RecentVideo { page: page.into(), at: std::time::Instant::now(), data: data.clone() });
    }
}

pub async fn probe_full(executable: &Path, page: &str) -> Result<VideoMetadata, String> {
    let data = probe_once(executable, page, false).await?;
    remember(page, &data);
    Ok(data)
}

/// Probe a single page. The caller must supply the executable shipped with RDM,
/// not an executable discovered through the user's PATH or configuration.
pub async fn probe(executable: &Path, page_url: &str) -> Result<VideoMetadata, String> {
    probe_for_format(executable, page_url, None).await
}

fn youtube_watch(page: &str) -> bool {
    url::Url::parse(page).is_ok_and(|u| u.scheme() == "https"
        && matches!(u.host_str(), Some("www.youtube.com" | "youtube.com" | "m.youtube.com"))
        && u.path() == "/watch" && u.query_pairs().any(|(k,v)| k == "v" && crate::video_metadata::youtube_page(&v).is_ok()))
}

pub(crate) async fn probe_for_format(executable: &Path, page_url: &str, selected: Option<&str>) -> Result<VideoMetadata, String> {
    validate_page_url(page_url).map_err(str::to_owned)?;
    if let Ok(entries) = RECENT.lock() {
        if let Some(hit) = entries.iter().find(|e| e.matches(page_url, selected)) {
            return Ok(hit.data.clone());
        }
    }
    if cfg!(all(windows, feature = "windows")) && youtube_watch(page_url) {
        match probe_once(executable, page_url, true).await {
            Ok(mut data) if data.formats.iter().any(|f| !f.audio_only) && data.mp3_source().is_some()
                && selected.is_none_or(|id| crate::video_metadata::select_format(&data, id, true).is_ok()) => {
                data.fast_youtube = true;
                remember(page_url, &data);
                return Ok(data);
            }
            Err(e) if e != EXTRACT_FAILED && e != "Format video atau audio tanpa DRM tidak tersedia" => return Err(e),
            _ => {}
        }
    }
    probe_full(executable, page_url).await
}

const EXTRACT_FAILED: &str = "Video tidak dapat diperiksa. Situs mungkin tidak didukung, meminta login, atau membatasi akses.";

pub(crate) async fn probe_once(executable: &Path, page_url: &str, fast: bool) -> Result<VideoMetadata, String> {
    #[cfg(all(windows, feature = "windows", not(test)))]
    let _verified = {
        validate_page_url(page_url).map_err(str::to_owned)?;
        if executable.file_name() != Some(std::ffi::OsStr::new("yt-dlp.exe")) {
            return Err("Komponen video tidak valid.".into());
        }
        verify_bundle(executable)?
    };
    #[cfg(all(windows, feature = "windows"))]
    {
        validate_page_url(page_url).map_err(str::to_owned)?;
        if !executable.is_absolute() || !executable.is_file() {
            return Err(
                "Komponen video belum tersedia. Pasang paket RDM yang menyediakan yt-dlp.".into(),
            );
        }
        let root =
            PathBuf::from(std::env::var_os("SystemRoot").ok_or("Folder Windows tidak tersedia.")?);
        let parent =
            PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Folder lokal tidak tersedia.")?)
                .join("Temp");
        let job = crate::video_job_windows::ManagedVideoJob::new()
            .map_err(|_| "Komponen video gagal disiapkan.")?;
        let scratch =
            private_scratch(&parent).map_err(|_| "Folder sementara privat tidak tersedia.")?;
        let owner = ProbeOwner {
            job,
            owned: Some(scratch.clone()),
        };
        run_managed(
            owner,
            executable,
            page_url,
            &root,
            &scratch,
            Duration::from_secs(60),
            fast,
        )
        .await
    }
    #[cfg(not(all(windows, feature = "windows")))]
    probe_with_timeout(executable, page_url, Duration::from_secs(60)).await
}

#[cfg(any(test, not(all(windows, feature = "windows"))))]
async fn probe_with_timeout(
    executable: &Path,
    page_url: &str,
    timeout: Duration,
) -> Result<VideoMetadata, String> {
    validate_page_url(page_url).map_err(str::to_owned)?;
    if !executable.is_absolute() || !executable.is_file() {
        return Err(
            "Komponen video belum tersedia. Pasang paket RDM yang menyediakan yt-dlp.".into(),
        );
    }
    let mut command = build_command(executable, page_url);
    let mut child = command
        .spawn()
        .map_err(|_| "Komponen video gagal dijalankan.".to_owned())?;
    let stdout = child
        .stdout
        .take()
        .ok_or("Komponen video gagal membaca hasil.")?;
    let work = async {
        let mut bytes = Vec::new();
        stdout
            .take(MAX_METADATA + 1)
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| "Hasil pemeriksaan video gagal dibaca.".to_owned())?;
        if bytes.len() as u64 > MAX_METADATA {
            return Err("Metadata video terlalu besar.".to_owned());
        }
        let status = child
            .wait()
            .await
            .map_err(|_| "Komponen video gagal selesai.".to_owned())?;
        if !status.success() {
            return Err("Video tidak dapat diperiksa. Situs mungkin tidak didukung, meminta login, atau membatasi akses.".to_owned());
        }
        parse_metadata(&bytes).map_err(str::to_owned)
    };
    match tokio::time::timeout(timeout, work).await {
        Ok(Ok(metadata)) => Ok(metadata),
        Ok(Err(error)) => {
            let _ = child.kill().await;
            Err(error)
        }
        Err(_) => {
            let _ = child.kill().await;
            Err("Pemeriksaan video terlalu lama. Coba lagi.".into())
        }
    }
}

pub(crate) fn isolated_command(executable: &Path, fast: bool) -> Command {
    let mut cmd = Command::new(executable);
    // Child tools must not be resolved from the user's executable search path.
    cmd.env("PATH", "");
    cmd.args([
        "--ignore-config",
        "--no-plugin-dirs",
        "--no-cookies",
        "--no-cache-dir",
        "--no-remote-components",
        "--no-js-runtimes",
    ]);
    // Never fall back to a runtime from the user's PATH.
    if fast {
        cmd.args(["--extractor-args", "youtube:player_client=visionos,android_vr;skip=translated_subs"]);
    } else if let Some(parent) = executable.parent() {
        let runtime = parent.join(if cfg!(windows) { "qjs.exe" } else { "qjs" });
        if runtime.is_file() {
            let mut runtime_arg = std::ffi::OsString::from("quickjs:");
            runtime_arg.push(runtime);
            cmd.arg("--js-runtimes").arg(runtime_arg);
        }
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    // Avoid an inherited working directory containing untrusted extractor plugins.
    if let Some(parent) = executable.parent() {
        cmd.current_dir(parent);
    }
    cmd
}

#[cfg(any(test, not(all(windows, feature = "windows"))))]
fn build_command(executable: &Path, page_url: &str) -> Command {
    build_probe(executable, page_url, false)
}

fn build_probe(executable: &Path, page_url: &str, fast: bool) -> Command {
    let mut cmd = isolated_command(executable, fast);
    cmd.args([
        "--no-playlist",
        "--dump-single-json",
        "--simulate",
        "--",
        page_url,
    ]);
    cmd
}

#[cfg(all(windows, feature = "windows"))]
pub(crate) fn private_scratch(parent: &Path) -> std::io::Result<PathBuf> {
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG},
            SECURITY_ATTRIBUTES,
        },
        Storage::FileSystem::CreateDirectoryW,
    };
    if !parent.is_absolute() || !parent.symlink_metadata()?.is_dir() {
        return Err(std::io::Error::other("invalid scratch parent"));
    }
    let mut bytes = [0u8; 16];
    // SAFETY: the output buffer covers the entire requested random string.
    if unsafe {
        BCryptGenRandom(
            null_mut(),
            bytes.as_mut_ptr(),
            16,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    } != 0
    {
        return Err(std::io::Error::other("scratch randomness unavailable"));
    }
    let path = parent.join(format!("rdm-probe-{:032x}", u128::from_le_bytes(bytes)));
    let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let policy: Vec<_> = "D:P(A;OICI;FA;;;OW)(A;OICI;FA;;;SY)\0"
        .encode_utf16()
        .collect();
    let mut descriptor = null_mut();
    // SAFETY: policy is terminated; Windows allocates the descriptor on success.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            policy.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    // SAFETY: both buffers outlive creation. Never adopt an existing directory.
    let ok = unsafe { CreateDirectoryW(wide.as_ptr(), &attributes) };
    let error = std::io::Error::last_os_error();
    unsafe {
        LocalFree(descriptor);
    }
    if ok == 0 {
        return Err(error);
    }
    Ok(path)
}

#[cfg(all(windows, feature = "windows"))]
struct ProbeOwner {
    job: crate::video_job_windows::ManagedVideoJob,
    owned: Option<PathBuf>,
}

#[cfg(all(windows, feature = "windows"))]
impl Drop for ProbeOwner {
    fn drop(&mut self) {
        use crate::video_lifecycle::Phase;
        let Ok(mut phase) = self.job.cancel() else {
            return;
        };
        let Some(path) = self.owned.take() else {
            return;
        };
        let since = std::time::Instant::now();
        while phase == Phase::Terminating {
            if termination_confirmation_expired(since, std::time::Instant::now()) {
                return;
            }
            let Ok(next) = self.job.poll() else { return };
            phase = next;
            if phase == Phase::Terminating {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let _ = self.job.cleanup_once(|| std::fs::remove_dir_all(path));
    }
}

#[cfg(all(test, windows, feature = "windows"))]
async fn probe_managed(
    executable: &Path,
    page_url: &str,
    system_root: &Path,
    scratch: &Path,
    timeout: Duration,
) -> Result<VideoMetadata, String> {
    let owner = ProbeOwner {
        job: crate::video_job_windows::ManagedVideoJob::new().unwrap(),
        owned: None,
    };
    run_managed(owner, executable, page_url, system_root, scratch, timeout, false).await
}

#[cfg(all(windows, feature = "windows"))]
async fn run_managed(
    mut owner: ProbeOwner,
    executable: &Path,
    page_url: &str,
    system_root: &Path,
    scratch: &Path,
    timeout: Duration,
    fast: bool,
) -> Result<VideoMetadata, String> {
    use crate::video_lifecycle::{Outcome, Phase};
    use std::io::Read;
    use std::os::windows::ffi::OsStrExt;
    use std::time::Instant;

    validate_page_url(page_url).map_err(str::to_owned)?;
    if !executable.is_absolute() || !executable.is_file() {
        return Err("Komponen video belum tersedia.".into());
    }
    let command = build_probe(executable, page_url, fast);
    let args: Vec<Vec<u16>> = command
        .as_std()
        .get_args()
        .map(|arg| arg.encode_wide().collect())
        .collect();
    let args: Vec<&[u16]> = args.iter().map(Vec::as_slice).collect();
    let stdout = owner
        .job
        .start_with_stdout(executable, &args, system_root, scratch)
        .map_err(|_| "Komponen video gagal dijalankan.")?;
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout
            .take(MAX_METADATA + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes);
        let _ = tx.send(result);
    });
    let deadline = Instant::now() + timeout;
    let mut output = None;
    let mut failure = None;
    let mut terminating_since = None;
    loop {
        if output.is_none() && failure.is_none() {
            match rx.try_recv() {
                Ok(Ok(bytes)) if bytes.len() as u64 <= MAX_METADATA => output = Some(bytes),
                Ok(Ok(_)) => failure = Some("Metadata video terlalu besar."),
                Ok(Err(_)) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    failure = Some("Hasil pemeriksaan video gagal dibaca.");
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if failure.is_none() && Instant::now() >= deadline {
            failure = Some("Pemeriksaan video terlalu lama. Coba lagi.");
        }
        if failure.is_some() {
            let since = *terminating_since.get_or_insert_with(Instant::now);
            if termination_confirmation_expired(since, Instant::now()) {
                owner.owned = None;
                return Err("Penghentian proses video belum terkonfirmasi; folder sementara tidak boleh digunakan ulang.".into());
            }
            owner.job.cancel().map_err(|_| {
                owner.owned = None;
                "Proses video gagal dihentikan; folder sementara tidak boleh digunakan ulang."
            })?;
        }
        let phase = owner.job.poll().map_err(|_| {
            owner.owned = None;
            "Status proses video tidak diketahui; folder sementara tidak boleh digunakan ulang."
        })?;
        match phase {
            Phase::Finished(Outcome::Cancelled) => return Err(failure.unwrap_or("Pemeriksaan video dibatalkan.").into()),
            Phase::Finished(Outcome::Failed) => return Err(EXTRACT_FAILED.into()),
            Phase::ReadyToPublish if output.is_some() && failure.is_none() => {
                return parse_metadata(output.as_ref().unwrap()).map_err(str::to_owned);
            }
            _ => {}
        }
        // Short runtime checks may finish between two ordinary UI ticks.
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

/// Construct an executable location relative to RDM, without PATH lookup.
pub fn bundled_executable(program_dir: &Path) -> PathBuf {
    program_dir.join("video-tools").join(if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(all(windows, feature = "windows"))]
    #[test]
    fn termination_confirmation_timeout_is_bounded() {
        let start = std::time::Instant::now();
        assert!(!termination_confirmation_expired(start, start));
        assert!(!termination_confirmation_expired(
            start,
            start + TERMINATION_GRACE - Duration::from_millis(1)
        ));
        assert!(termination_confirmation_expired(
            start,
            start + TERMINATION_GRACE
        ));
    }

    fn fake_executable() -> PathBuf {
        use std::sync::OnceLock;
        static FIXTURE: OnceLock<PathBuf> = OnceLock::new();
        FIXTURE
            .get_or_init(|| {
                let dir =
                    std::env::temp_dir().join(format!("rdlm-video-test-{}", std::process::id()));
                std::fs::create_dir_all(&dir).unwrap();
                let binary = dir.join(if cfg!(windows) {
                    "video-probe-fake.exe"
                } else {
                    "video-probe-fake"
                });
                let source = std::env::var_os("RDM_PROBE_FIXTURE_EXE")
                    .expect("set RDM_PROBE_FIXTURE_EXE inside isolated test environment");
                std::fs::copy(source, &binary).unwrap();
                binary
            })
            .clone()
    }

    #[test]
    fn recent_video_requires_matching_page_format_and_age() {
        let page = "https://www.youtube.com/watch?v=jNQXAC9IVRw";
        let data = parse_metadata(br#"{"formats":[{"format_id":"18","vcodec":"avc","acodec":"aac"}]}"#).unwrap();
        let mut entry = RecentVideo { page: page.into(), at: std::time::Instant::now(), data };
        assert!(entry.matches(page, Some("18")));
        assert!(!entry.matches(page, Some("136")));
        assert!(!entry.matches("https://www.youtube.com/watch?v=YE7VzlLtp-4", None));
        entry.at -= Duration::from_secs(121);
        assert!(!entry.matches(page, None));
    }

    #[test]
    fn quick_probe_is_limited_to_youtube_watch_pages() {
        let page = "https://www.youtube.com/watch?v=jNQXAC9IVRw";
        assert!(youtube_watch(page));
        assert!(!youtube_watch("https://www.youtube.com.example/watch?v=jNQXAC9IVRw"));
        assert!(!youtube_watch("https://www.youtube.com/watch?v=bad"));
        let cmd = build_probe(Path::new("yt-dlp.exe"), page, true);
        let args: Vec<_> = cmd.as_std().get_args().collect();
        assert!(args.iter().any(|s| *s == "--extractor-args"));
        assert!(!args.iter().any(|s| *s == "--js-runtimes"));
    }

    #[test]
    fn command_disables_user_configuration_and_ends_options_before_url() {
        let cmd = build_command(
            Path::new("/fixture/yt-dlp"),
            "https://example.invalid/watch?v=1",
        );
        let args: Vec<_> = cmd
            .as_std()
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(cmd
            .as_std()
            .get_envs()
            .any(|(key, value)| key == "PATH" && value == Some(std::ffi::OsStr::new(""))));
        for flag in [
            "--ignore-config",
            "--no-plugin-dirs",
            "--no-cookies",
            "--no-cache-dir",
            "--no-remote-components",
            "--no-js-runtimes",
            "--no-playlist",
            "--simulate",
        ] {
            assert!(args.iter().any(|arg| arg == flag), "missing {flag}");
        }
        assert_eq!(
            &args[args.len() - 2..],
            ["--", "https://example.invalid/watch?v=1"]
        );
    }

    #[test]
    fn command_only_enables_runtime_from_bundle_directory() {
        let parent = std::env::temp_dir().join(format!(
            "rdlm-video-runtime-command-test-{}",
            std::process::id()
        ));
        std::fs::create_dir(&parent).unwrap();
        let binary = parent.join(if cfg!(windows) {
            "yt-dlp.exe"
        } else {
            "yt-dlp"
        });
        let runtime = parent.join(if cfg!(windows) { "qjs.exe" } else { "qjs" });
        std::fs::write(&runtime, b"fixture, never executed").unwrap();
        let cmd = build_command(&binary, "https://example.invalid/watch");
        let args: Vec<_> = cmd
            .as_std()
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let index = args.iter().position(|arg| arg == "--js-runtimes").unwrap();
        assert_eq!(args[index + 1], format!("quickjs:{}", runtime.display()));
        std::fs::remove_file(runtime).unwrap();
        std::fs::remove_dir(parent).unwrap();
    }

    #[tokio::test]
    async fn rejects_invalid_input_before_starting_any_process() {
        let missing = Path::new("missing.exe");
        assert!(probe(missing, "file:///private")
            .await
            .unwrap_err()
            .contains("HTTP(S)"));
        assert!(probe(missing, "https://example.invalid/")
            .await
            .unwrap_err()
            .contains("belum tersedia"));
    }

    #[cfg(all(windows, feature = "windows"))]
    #[tokio::test]
    #[ignore = "run fixture executables only in an isolated Windows Sandbox"]
    async fn owned_probe_cleans_only_its_private_directory() {
        let binary = fake_executable();
        let parent = PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let root = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let sentinel = parent.join("keep");
        std::fs::write(&sentinel, b"unchanged").unwrap();
        for endpoint in ["ok", "error", "descendant"] {
            let scratch = private_scratch(&parent).unwrap();
            let owner = ProbeOwner {
                job: crate::video_job_windows::ManagedVideoJob::new().unwrap(),
                owned: Some(scratch.clone()),
            };
            let result = run_managed(
                owner,
                &binary,
                &format!("https://example.invalid/{endpoint}"),
                &root,
                &scratch,
                Duration::from_secs(3),
                false,
            )
            .await;
            assert_eq!(result.is_ok(), endpoint == "ok", "{result:?}");
            assert!(!scratch.exists());
            assert_eq!(std::fs::read(&sentinel).unwrap(), b"unchanged");
        }
        assert_eq!(
            probe(&binary, "https://example.invalid/ok")
                .await
                .unwrap()
                .title,
            "Fixture"
        );
    }

    #[tokio::test]
    #[ignore = "run fixture executables only in an isolated Windows Sandbox"]
    async fn subprocess_probe_handles_output_failure_size_and_timeout() {
        let binary = fake_executable();
        let result = probe_with_timeout(
            &binary,
            "https://example.invalid/ok",
            Duration::from_secs(5),
        )
        .await
        .unwrap();
        assert_eq!(result.title, "Fixture");
        assert_eq!(result.formats[0].id, "1");
        let error = probe_with_timeout(
            &binary,
            "https://example.invalid/error",
            Duration::from_secs(5),
        )
        .await
        .unwrap_err();
        assert!(!error.contains("sensitive-error-contents"));
        let error = probe_with_timeout(
            &binary,
            "https://example.invalid/oversized",
            Duration::from_secs(5),
        )
        .await
        .unwrap_err();
        assert!(error.contains("terlalu besar"));
        let error = probe_with_timeout(
            &binary,
            "https://example.invalid/timeout",
            Duration::from_millis(200),
        )
        .await
        .unwrap_err();
        assert!(error.contains("terlalu lama"));
    }

    #[cfg(all(windows, feature = "windows"))]
    #[tokio::test]
    #[ignore = "run fixture executables only in an isolated Windows Sandbox"]
    async fn managed_probe_handles_output_failure_size_and_timeout() {
        let binary = fake_executable();
        let scratch = PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let system_root = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let probe = |url: &'static str, timeout| {
            probe_managed(&binary, url, &system_root, &scratch, timeout)
        };
        let result = probe("https://example.invalid/ok", Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(result.title, "Fixture");
        assert_eq!(result.formats[0].id, "1");
        let error = probe("https://example.invalid/error", Duration::from_secs(5))
            .await
            .unwrap_err();
        assert!(!error.contains("sensitive-error-contents"));
        let error = probe("https://example.invalid/oversized", Duration::from_secs(5))
            .await
            .unwrap_err();
        assert!(error.contains("terlalu besar"));
        let error = probe(
            "https://example.invalid/timeout",
            Duration::from_millis(200),
        )
        .await
        .unwrap_err();
        assert!(error.contains("terlalu lama"));
    }

    #[cfg(all(windows, feature = "windows"))]
    #[tokio::test]
    #[ignore = "run fixture executables only in an isolated Windows Sandbox"]
    async fn managed_probe_timeout_stops_descendant() {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::Foundation::{WAIT_FAILED, WAIT_OBJECT_0};
        use windows_sys::Win32::System::Threading::{
            OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
        };

        let binary = fake_executable();
        let scratch = PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let system_root = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let watch_child = async {
            let marker = scratch.join("probe-child-pid");
            for _ in 0..150 {
                if let Ok(pid) = std::fs::read_to_string(&marker) {
                    if let Ok(pid) = pid.parse::<u32>() {
                        // SAFETY: a successful OpenProcess returns a new owned handle.
                        let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
                        assert!(!raw.is_null(), "could not open live child process");
                        return unsafe { OwnedHandle::from_raw_handle(raw) };
                    }
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("child did not start");
        };
        let (error, handle) = tokio::join!(
            probe_managed(
                &binary,
                "https://example.invalid/descendant",
                &system_root,
                &scratch,
                Duration::from_secs(4),
            ),
            watch_child,
        );
        let error = error.unwrap_err();
        assert!(error.contains("terlalu lama"));
        // SAFETY: handle remains owned and valid through the wait.
        let result = unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) };
        assert_ne!(result, WAIT_FAILED);
        assert_eq!(result, WAIT_OBJECT_0);
    }

    #[cfg(all(windows, feature = "windows"))]
    #[tokio::test]
    #[ignore = "run fixture executables only in an isolated Windows Sandbox"]
    async fn dropping_managed_probe_requests_descendant_termination() {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
        };

        let binary = fake_executable();
        let scratch = PathBuf::from(std::env::var_os("RDM_JOB_FIXTURE_DIR").unwrap());
        let system_root = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let marker = scratch.join("probe-child-pid");
        let probe_scratch = scratch.clone();
        let task = tokio::spawn(async move {
            probe_managed(
                &binary,
                "https://example.invalid/descendant",
                &system_root,
                &probe_scratch,
                Duration::from_secs(30),
            )
            .await
        });
        let mut child = None;
        for _ in 0..250 {
            if let Ok(pid) = std::fs::read_to_string(&marker) {
                if let Ok(pid) = pid.parse::<u32>() {
                    // SAFETY: successful OpenProcess returns an owned handle.
                    let raw = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
                    assert!(!raw.is_null());
                    child = Some(unsafe { OwnedHandle::from_raw_handle(raw) });
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let child = child.expect("child did not start");
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        // SAFETY: child is an owned live process handle.
        assert_eq!(
            unsafe { WaitForSingleObject(child.as_raw_handle(), 10000) },
            WAIT_OBJECT_0
        );
        assert!(scratch.is_dir());
    }
}
