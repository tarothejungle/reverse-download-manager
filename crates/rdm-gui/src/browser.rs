//! The desktop and installer share the same browser detection and store checks.

use crate::language::tr;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Browser {
    Chrome,
    Edge,
    Brave,
    Opera,
}

impl Browser {
    pub const ALL: [Self; 4] = [Self::Chrome, Self::Edge, Self::Brave, Self::Opera];

    pub fn key(self) -> &'static str {
        match self {
            Self::Chrome => "chrome",
            Self::Edge => "edge",
            Self::Brave => "brave",
            Self::Opera => "opera",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Chrome => "Chrome",
            Self::Edge => "Edge",
            Self::Brave => "Brave",
            Self::Opera => "Opera",
        }
    }

    pub fn native_supported(self) -> bool {
        self != Self::Opera
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub browser: Browser,
    pub executable: Option<PathBuf>,
    pub ready: bool,
    pub native_supported: bool,
    pub reason: String,
}

impl Status {
    pub fn detected(&self) -> bool {
        self.executable
            .as_ref()
            .is_some_and(|path| !path.as_os_str().is_empty())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Detect,
    OpenStore(Browser),
}

#[derive(Debug)]
pub enum Outcome {
    Detected(Vec<Status>),
    StoreOpened { browser: Browser, registered: bool },
}

fn parse_result(operation: Operation, bytes: &[u8]) -> Result<Outcome, String> {
    let invalid = || tr("Hasil helper integrasi tidak valid. Pasang ulang RDM.", "Invalid response from the integration helper. Reinstall RDM.").to_owned();
    match operation {
        Operation::Detect => {
            let statuses: Vec<Status> = serde_json::from_slice(bytes).map_err(|_| invalid())?;
            if statuses.len() != Browser::ALL.len()
                || Browser::ALL.iter().any(|browser| {
                    statuses
                        .iter()
                        .filter(|status| status.browser == *browser)
                        .count()
                        != 1
                })
                || statuses.iter().any(|status| {
                    (status.ready && !status.detected())
                        || status.native_supported != status.browser.native_supported()
                        || status.reason.trim().is_empty()
                })
            {
                return Err(invalid());
            }
            Ok(Outcome::Detected(statuses))
        }
        Operation::OpenStore(browser) => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Installed {
                browser: Browser,
                store_opened: bool,
                registered: bool,
            }
            let results: Vec<Installed> = serde_json::from_slice(bytes).map_err(|_| invalid())?;
            let [result] = results.as_slice() else {
                return Err(invalid());
            };
            if result.browser != browser
                || !result.store_opened
                || result.registered != browser.native_supported()
            {
                return Err(invalid());
            }
            Ok(Outcome::StoreOpened {
                browser,
                registered: result.registered,
            })
        }
    }
}

fn helper_path(install_dir: &Path) -> Result<PathBuf, String> {
    let installed = install_dir.join("browser-host/browser-integration.ps1");
    if installed.is_file() {
        return Ok(installed);
    }
    #[cfg(debug_assertions)]
    {
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../installer/browser-integration.ps1");
        if source.is_file() {
            return Ok(source);
        }
    }
    Err(tr("Helper integrasi browser tidak ditemukan. Pasang ulang RDM.", "Browser integration helper missing. Reinstall RDM.").into())
}

/// The folder the browsers still look in, if RDM was moved or renamed since it was
/// registered. A copy whose original still exists is left alone.
#[cfg(windows)]
fn moved_from(install_dir: &Path) -> Option<PathBuf> {
    if !install_dir.join("rdm-native-host.exe").is_file() {
        return None;
    }
    ["chrome", "edge", "firefox"].iter().find_map(|family| {
        let manifest = install_dir.join(format!("browser-host/com.rdm.native_host.{family}.json"));
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(manifest).ok()?).ok()?;
        let host = Path::new(manifest["path"].as_str()?);
        if host.exists() {
            return None;
        }
        host.parent().map(Path::to_path_buf)
    })
}

/// Runs at startup, off the UI thread. Costs three small file reads unless RDM moved.
#[cfg(windows)]
pub fn repair_after_move() {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(install_dir) = exe.parent() else { return };
    let Some(old_dir) = moved_from(install_dir) else { return };
    let result = helper_path(install_dir).and_then(|helper| {
        powershell(&helper, "Relocate", install_dir)
            .arg("-OldDir")
            .arg(old_dir)
            .output()
            .map_err(|e| e.to_string())
    });
    match result {
        Ok(output) if output.status.success() => {}
        Ok(output) => eprintln!("rdm-gui: {}", String::from_utf8_lossy(&output.stderr)),
        Err(e) => eprintln!("rdm-gui: {e}"),
    }
}

#[cfg(windows)]
fn powershell(helper: &Path, action: &str, install_dir: &Path) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let windows = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let mut command = std::process::Command::new(
        windows.join("System32/WindowsPowerShell/v1.0/powershell.exe"),
    );
    command
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(helper)
        .args(["-Action", action])
        .arg("-InstallDir")
        .arg(install_dir)
        // Indirect children of PowerShell 7 otherwise inherit its incompatible module paths.
        .env_remove("PSModulePath")
        .creation_flags(0x08000000);
    command
}

#[cfg(windows)]
fn helper_command(
    operation: Operation,
    install_dir: &Path,
    helper: &Path,
) -> tokio::process::Command {
    let action = if operation == Operation::Detect {
        "Detect"
    } else {
        "Install"
    };
    let mut command = tokio::process::Command::from(powershell(helper, action, install_dir));
    command.kill_on_drop(true);
    if let Operation::OpenStore(browser) = operation {
        command.args(["-Browsers", browser.key(), "-OpenStore"]);
    }
    command
}

pub async fn run(operation: Operation) -> Result<Outcome, String> {
    #[cfg(windows)]
    {
        let exe =
            std::env::current_exe().map_err(|e| tr_format!("Lokasi RDM tidak ditemukan: {e}", "RDM path missing: {e}"))?;
        let install_dir = exe.parent().ok_or(tr("Folder RDM tidak ditemukan.", "RDM folder missing."))?;
        run_at(operation, install_dir, std::time::Duration::from_secs(30)).await
    }
    #[cfg(not(windows))]
    {
        let _ = operation;
        Err(tr("Integrasi browser ini khusus Windows.", "Browser integration requires Windows.").into())
    }
}

#[cfg(windows)]
pub(crate) async fn run_at(
    operation: Operation,
    install_dir: &Path,
    timeout: std::time::Duration,
) -> Result<Outcome, String> {
    let helper = helper_path(install_dir)?;
    let output = tokio::time::timeout(
        timeout,
        helper_command(operation, install_dir, &helper).output(),
    )
    .await
    .map_err(|_| tr("Waktu pemeriksaan integrasi habis. Coba cek browser lagi.", "Integration check timed out. Check browsers again.").to_owned())?
    .map_err(|e| tr_format!("Helper integrasi tidak bisa dijalankan: {e}", "Could not start the integration helper: {e}"))?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        let error: String = error.trim().chars().take(1000).collect();
        return Err(if error.is_empty() {
            tr("Helper integrasi gagal. Coba cek browser atau pasang ulang RDM.", "Integration helper failed. Check browsers again or reinstall RDM.").into()
        } else {
            error
        });
    }
    parse_result(operation, &output.stdout)
}

#[cfg(all(test, windows))]
pub(crate) mod process_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn statuses() -> serde_json::Value {
        serde_json::json!(Browser::ALL.iter().map(|browser| {
            serde_json::json!({
                "browser": browser.key(), "executable": null, "ready": false,
                "nativeSupported": browser.native_supported(), "reason": "Browser tidak terdeteksi."
            })
        }).collect::<Vec<_>>())
    }

    #[test]
    fn detection_requires_every_browser_once_and_preserves_unicode_paths() {
        let mut value = statuses();
        value[0]["executable"] = serde_json::json!(r"C:\Aplikasi édisi QA\chrome.exe");
        value[0]["ready"] = serde_json::json!(true);
        let Outcome::Detected(detected) =
            parse_result(Operation::Detect, &serde_json::to_vec(&value).unwrap()).unwrap()
        else {
            panic!()
        };
        assert_eq!(
            detected[0].executable.as_deref(),
            Some(Path::new(r"C:\Aplikasi édisi QA\chrome.exe"))
        );
        assert!(detected[0].detected());
        assert!(!detected[3].detected());
        for invalid in [
            serde_json::json!([]),
            serde_json::json!([value[0], value[1], value[2]]),
            serde_json::json!([value[0], value[0], value[2], value[3]]),
            serde_json::json!([value]),
        ] {
            assert!(
                parse_result(Operation::Detect, &serde_json::to_vec(&invalid).unwrap()).is_err()
            );
        }
    }

    #[test]
    fn detection_rejects_ready_without_a_browser_and_untyped_flags() {
        for (field, invalid) in [
            ("ready", serde_json::json!(true)),
            ("ready", serde_json::json!("false")),
            ("browser", serde_json::json!("firefox")),
            ("nativeSupported", serde_json::json!(false)),
            ("reason", serde_json::json!("")),
        ] {
            let mut value = statuses();
            value[0][field] = invalid;
            assert!(
                parse_result(Operation::Detect, &serde_json::to_vec(&value).unwrap()).is_err(),
                "{field}"
            );
        }
    }

    #[test]
    fn store_result_must_match_only_the_explicitly_selected_browser() {
        for browser in Browser::ALL {
            let value = serde_json::json!([{"browser": browser.key(), "storeOpened": true, "registered": browser.native_supported()}]);
            assert!(
                matches!(parse_result(Operation::OpenStore(browser), &serde_json::to_vec(&value).unwrap()),
                Ok(Outcome::StoreOpened { browser: selected, .. }) if selected == browser)
            );
        }
        for invalid in [
            serde_json::json!([]),
            serde_json::json!([{"browser": "edge", "storeOpened": true, "registered": true}]),
            serde_json::json!([{"browser": "chrome", "storeOpened": false, "registered": true}]),
            serde_json::json!([{"browser": "chrome", "storeOpened": true, "registered": false}]),
        ] {
            assert!(parse_result(
                Operation::OpenStore(Browser::Chrome),
                &serde_json::to_vec(&invalid).unwrap()
            )
            .is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_move_is_detected_only_when_the_registered_host_is_gone() {
        let root = tempfile::tempdir().unwrap();
        let (old, new) = (root.path().join("RDLM"), root.path().join("RDM"));
        std::fs::create_dir_all(new.join("browser-host")).unwrap();
        std::fs::write(new.join("rdm-native-host.exe"), "").unwrap();
        assert_eq!(moved_from(&new), None, "never registered");
        let manifest = new.join("browser-host/com.rdm.native_host.chrome.json");
        let register = |dir: &Path| {
            let json = serde_json::json!({ "path": dir.join("rdm-native-host.exe") });
            std::fs::write(&manifest, json.to_string()).unwrap();
        };
        register(&new);
        assert_eq!(moved_from(&new), None, "still in place");
        register(&old);
        assert_eq!(moved_from(&new), Some(old.clone()), "renamed");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("rdm-native-host.exe"), "").unwrap();
        assert_eq!(moved_from(&new), None, "a copy leaves the original registered");
    }

    #[cfg(windows)]
    #[test]
    fn helper_arguments_keep_paths_separate_and_remove_only_the_child_module_path() {
        let install = Path::new(r"C:\Aplikasi édisi QA");
        let helper = install.join("browser-host/browser-integration.ps1");
        for operation in [Operation::Detect, Operation::OpenStore(Browser::Brave)] {
            let command = helper_command(operation, install, &helper);
            let command = command.as_std();
            let args: Vec<_> = command.get_args().collect();
            assert!(args.contains(&install.as_os_str()));
            assert!(args.contains(&helper.as_os_str()));
            assert_eq!(
                args.contains(&std::ffi::OsStr::new("-OpenStore")),
                operation != Operation::Detect
            );
            assert!(command.get_envs().any(|(key, value)| key
                .to_string_lossy()
                .eq_ignore_ascii_case("PSModulePath")
                && value.is_none()));
            assert_eq!(command.get_envs().count(), 1);
        }
    }

    #[cfg(all(windows, debug_assertions))]
    #[tokio::test]
    async fn real_helper_detection_has_no_install_or_store_action() {
        let Outcome::Detected(statuses) = run(Operation::Detect).await.unwrap() else {
            panic!()
        };
        assert_eq!(statuses.len(), 4);
        assert!(statuses
            .iter()
            .all(|status| !status.ready || status.detected()));
    }
}
