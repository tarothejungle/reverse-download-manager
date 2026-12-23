use super::*;
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{
    OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

pub(crate) struct Fixture {
    pub dir: PathBuf,
}

impl Fixture {
    pub fn new(label: &str, body: &str) -> Self {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let temp = std::env::var_os("LOCALAPPDATA")
            .map(|root| PathBuf::from(root).join("Temp/opencode"))
            .unwrap_or_else(std::env::temp_dir);
        let dir = temp.join(format!(
            "rdm-helper-{}-{stamp}-{label} Aplikasi édisi QA [x]",
            std::process::id()
        ));
        std::fs::create_dir_all(dir.join("browser-host")).unwrap();
        let fixture = Self { dir };
        let script = format!(
            r#"param([string]$Action, [string]$InstallDir, [string[]]$Browsers = @(), [switch]$OpenStore)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object Text.UTF8Encoding($false)
[IO.File]::AppendAllText((Join-Path $InstallDir 'starts.txt'), "$PID`n")
[IO.File]::WriteAllText((Join-Path $InstallDir 'arguments.json'), (@{{ action = $Action; installDir = $InstallDir; browsers = @($Browsers); openStore = [bool]$OpenStore }} | ConvertTo-Json))
[IO.File]::WriteAllText((Join-Path $InstallDir 'started.txt'), [string]$PID)
{body}
"#
        );
        // Windows PowerShell 5.1 requires a BOM for non-ASCII script literals.
        let bytes = [b"\xef\xbb\xbf".as_slice(), script.as_bytes()].concat();
        std::fs::write(fixture.helper(), bytes).unwrap();
        fixture
    }

    pub fn waiting(label: &str) -> Self {
        let statuses: Vec<_> = Browser::ALL
            .iter()
            .map(|browser| {
                serde_json::json!({
                    "browser": browser.key(), "executable": null, "ready": false,
                    "nativeSupported": browser.native_supported(), "reason": "Browser QA tidak terdeteksi."
                })
            })
            .collect();
        let body = format!(
            r#"$deadline = [DateTime]::UtcNow.AddSeconds(20)
while (-not (Test-Path -LiteralPath (Join-Path $InstallDir 'release.txt'))) {{
    if ([DateTime]::UtcNow -gt $deadline) {{ exit 9 }}
    Start-Sleep -Milliseconds 20
}}
[Console]::WriteLine('{}')"#,
            serde_json::to_string(&statuses).unwrap()
        );
        Self::new(label, &body)
    }

    fn helper(&self) -> PathBuf {
        self.dir.join("browser-host/browser-integration.ps1")
    }

    pub fn release(&self) {
        std::fs::write(self.dir.join("release.txt"), b"ready").unwrap();
    }

    pub fn starts(&self) -> usize {
        std::fs::read_to_string(self.dir.join("starts.txt"))
            .unwrap()
            .lines()
            .count()
    }

    pub async fn started(&self) -> ProcessProbe {
        let pid = tokio::time::timeout(Duration::from_secs(4), async {
            loop {
                if let Ok(text) = std::fs::read_to_string(self.dir.join("started.txt")) {
                    if let Ok(pid) = text.parse::<u32>() {
                        break pid;
                    }
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("QA helper did not start");
        let probe = ProcessProbe::open(pid);
        assert!(
            probe.alive(),
            "QA helper exited before the test observed it"
        );
        probe
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(crate) struct ProcessProbe(HANDLE);

impl ProcessProbe {
    fn open(pid: u32) -> Self {
        // The PID comes only from this fixture's owned PowerShell helper.
        let handle = unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid) };
        assert!(
            !handle.is_null(),
            "cannot observe QA helper: {}",
            std::io::Error::last_os_error()
        );
        Self(handle)
    }

    pub fn alive(&self) -> bool {
        // The owned handle remains valid until Drop, even after the process exits.
        match unsafe { WaitForSingleObject(self.0, 0) } {
            WAIT_TIMEOUT => true,
            WAIT_OBJECT_0 => false,
            _ => panic!(
                "cannot inspect QA helper: {}",
                std::io::Error::last_os_error()
            ),
        }
    }

    pub async fn stopped(&self) {
        tokio::time::timeout(Duration::from_secs(3), async {
            while self.alive() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("QA helper survived timeout or shutdown");
    }
}

impl Drop for ProcessProbe {
    fn drop(&mut self) {
        // Contain test failures: terminate only the exact fixture process, never a PID search.
        unsafe {
            if WaitForSingleObject(self.0, 0) == WAIT_TIMEOUT {
                TerminateProcess(self.0, 1);
                WaitForSingleObject(self.0, 3000);
            }
            CloseHandle(self.0);
        }
    }
}

#[tokio::test]
async fn copied_installed_helper_is_used_without_source_fallback_or_install_actions() {
    let fixture = Fixture::new("installed", "exit 91");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../installer");
    for file in [
        "browser-integration.ps1",
        "browser-integration-core.ps1",
        "browser-stores.json",
    ] {
        std::fs::copy(source.join(file), fixture.dir.join("browser-host").join(file)).unwrap();
    }
    assert_eq!(helper_path(&fixture.dir).unwrap(), fixture.helper());
    let parent_modules = std::env::var_os("PSModulePath");
    let Outcome::Detected(statuses) =
        run_at(Operation::Detect, &fixture.dir, Duration::from_secs(10))
            .await
            .unwrap()
    else {
        panic!("unexpected installed helper result")
    };
    assert_eq!(statuses.len(), Browser::ALL.len());
    assert_eq!(std::env::var_os("PSModulePath"), parent_modules);
    let files: Vec<_> = std::fs::read_dir(&fixture.dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(files, [std::ffi::OsStr::new("browser-host")]);
}

#[tokio::test]
async fn timeout_kills_the_real_helper_and_an_explicit_retry_can_finish() {
    let fixture = Fixture::waiting("timeout");
    let install = fixture.dir.clone();
    let job =
        tokio::spawn(
            async move { run_at(Operation::Detect, &install, Duration::from_secs(5)).await },
        );
    let process = fixture.started().await;
    let error = job.await.unwrap().unwrap_err();
    assert!(
        error.contains("Waktu pemeriksaan integrasi habis"),
        "{error}"
    );
    process.stopped().await;
    fixture.release();
    assert!(matches!(
        run_at(Operation::Detect, &fixture.dir, Duration::from_secs(10)).await,
        Ok(Outcome::Detected(_))
    ));
    assert_eq!(fixture.starts(), 2);
}

#[tokio::test]
async fn cancelling_a_running_task_kills_its_helper_process() {
    let fixture = Fixture::waiting("abort");
    let install = fixture.dir.clone();
    let job =
        tokio::spawn(
            async move { run_at(Operation::Detect, &install, Duration::from_secs(30)).await },
        );
    let process = fixture.started().await;
    job.abort();
    assert!(job.await.unwrap_err().is_cancelled());
    process.stopped().await;
}

#[tokio::test]
async fn real_helper_errors_are_utf8_bounded_and_malformed_success_is_rejected() {
    let fixture = Fixture::new(
        "stderr",
        "[Console]::Error.WriteLine('Gagal édisi QA: ' + ('é' * 1200)); exit 7",
    );
    assert_eq!(helper_path(&fixture.dir).unwrap(), fixture.helper());
    let error = run_at(Operation::Detect, &fixture.dir, Duration::from_secs(10))
        .await
        .unwrap_err();
    assert!(error.starts_with("Gagal édisi QA: "), "{error}");
    assert_eq!(error.chars().count(), 1000);
    let fixture = Fixture::new("invalid-result", "[Console]::WriteLine('{}')");
    let error = run_at(Operation::Detect, &fixture.dir, Duration::from_secs(10))
        .await
        .unwrap_err();
    assert!(
        error.contains("Hasil helper integrasi tidak valid"),
        "{error}"
    );
}

#[tokio::test]
async fn selected_browser_and_unicode_install_path_reach_the_actual_process_unchanged() {
    let fixture = Fixture::new("arguments", "[Console]::WriteLine('[{\"browser\":\"brave\",\"storeOpened\":true,\"registered\":true}]')");
    assert!(matches!(
        run_at(
            Operation::OpenStore(Browser::Brave),
            &fixture.dir,
            Duration::from_secs(10)
        )
        .await,
        Ok(Outcome::StoreOpened {
            browser: Browser::Brave,
            ..
        })
    ));
    let arguments: serde_json::Value =
        serde_json::from_slice(&std::fs::read(fixture.dir.join("arguments.json")).unwrap())
            .unwrap();
    assert_eq!(arguments["action"], "Install");
    assert_eq!(
        arguments["installDir"],
        fixture.dir.to_string_lossy().as_ref()
    );
    assert_eq!(arguments["browsers"], serde_json::json!(["brave"]));
    assert_eq!(arguments["openStore"], true);
}
