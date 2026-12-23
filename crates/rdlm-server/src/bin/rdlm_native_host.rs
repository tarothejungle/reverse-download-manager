//! Native-messaging host binary: speaks the 4-byte-length stdio protocol on
//! stdin/stdout for browser extensions, forwarding requests to the running
//! instance over the single-instance RPC.

use std::path::PathBuf;
use std::process::Stdio;

use rdlm_server::config::{default_config_dir, load_settings, IntegrationSettings};
use rdlm_server::native;
use tokio::io::stdout;
use tokio::process::{Child, Command};

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let config_dir: PathBuf = std::env::var_os("RDLM_CONFIG_DIR")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(default_config_dir);

    if let Err(e) = run(config_dir).await {
        // Host errors surface in-band when possible; on startup failure the
        // process simply ends (browsers treat that as a host crash).
        eprintln!("rdlm-native-host: {e}");
        std::process::exit(1);
    }
}

async fn run(config_dir: PathBuf) -> Result<(), String> {
    let _settings: IntegrationSettings = load_settings(&config_dir);
    let default_folder = config_dir.join("Downloads");

    let mut input = tokio::io::stdin();
    let mut output = stdout();
    let Some(frame) = native::read_frame(&mut input).await.map_err(|e| e.to_string())? else { return Ok(()); };
    let action = serde_json::from_slice::<native::HostMessage>(&frame).ok().and_then(|message| message.content.action);
    // Passive checks and folder dialogs must not launch the desktop app.
    let wake = if matches!(action.as_deref(), Some("add" | "addWithFolder" | "connect" | "videoChoices" | "queueVideo")) { wake_app(&config_dir) } else { None };
    let dispatcher = native::AppRpcDispatcher {
        config_dir,
        default_folder,
    };
    if let Some(reply) = native::handle_bytes(&dispatcher, &frame).await {
        native::write_frame(&mut output, &reply).await.map_err(|e| e.to_string())?;
    }
    let result = native::serve(&mut input, &mut output, dispatcher).await;

    let _ = wake;
    result.map_err(|e| format!("host loop: {e}"))
}

/// Spawns a detached headless instance if no port file exists; the RPC
/// client retries reading it.
fn wake_app(config_dir: &std::path::Path) -> Option<Child> {
    if !wake_enabled() {
        return None;
    }
    if !needs_wake(config_dir) {
        return None;
    }
    // Sibling binaries. The GUI is preferred when present: it hosts the same
    // servers and shows itself; the
    // headless server is the fallback.
    let exe = std::env::current_exe().ok()?;
    let mut server = exe.with_file_name("rdlm-gui.exe");
    if !server.exists() {
        server = exe.with_file_name("rdlm-server.exe");
    }
    if !server.exists() {
        server = exe.with_file_name("rdlm-server");
    }
    let child = Command::new(server)
        .arg("--background")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(false)
        .spawn()
        .ok()?;
    Some(child)
}

fn wake_enabled() -> bool {
    std::env::var_os("RDLM_NO_WAKE").is_none()
}

fn needs_wake(config_dir: &std::path::Path) -> bool {
    // A crash can leave app.port behind. Only a held OS lock proves ownership.
    if std::fs::create_dir_all(config_dir).is_err() { return false; }
    let Ok(file) = std::fs::OpenOptions::new().write(true).create(true).truncate(false)
        .open(rdlm_server::lock::lock_path(config_dir)) else { return false; };
    if file.try_lock().is_err() { return false; }
    let _ = file.unlock();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_port_does_not_block_wake_but_live_owner_does() {
        let dir = std::env::temp_dir().join(format!("rdlm-wake-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        rdlm_server::lock::write_port(&dir, 1).unwrap();
        assert!(needs_wake(&dir));
        let owner = rdlm_server::lock::acquire(&dir).unwrap();
        assert!(!needs_wake(&dir));
        drop(owner);
        assert!(needs_wake(&dir));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
