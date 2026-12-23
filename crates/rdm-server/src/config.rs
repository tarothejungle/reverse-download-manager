//! Configuration directory + settings for the integration layer.
//!
//! Defaults:
//! - RDM port 15152; 15151 is reserved because another download manager uses it
//! - `apiEnabled = true`, `apiAuthEnabled = false`
//! - 24-char random alnum API key
//!
//! These are stored in `<config_dir>/settings.json` ; `RDM_CONFIG_DIR` overrides the directory.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IntegrationSettings {
    pub api_enabled: bool,
    pub port: u16,
    pub api_auth_enabled: bool,
    /// Serde serializes as null whenever the stored key is blank, matching
    /// the validity check before use.
    pub api_key: Option<String>,
    /// Default destination for new downloads. `None` →
    /// `<config_dir>/Downloads`.
    pub download_dir: Option<String>,
}

impl Default for IntegrationSettings {
    fn default() -> Self {
        IntegrationSettings {
            api_enabled: true,
            port: 15152,
            api_auth_enabled: false,
            api_key: None,
            download_dir: None,
        }
    }
}

/// Generates a 24-character random alphanumeric key. Entropy: two fresh uuids.
pub fn generate_api_key() -> String {
    const ALPHANUM: &[u8] = b"abcdefghijklmnopqrstuvxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let a = *uuid::Uuid::new_v4().as_bytes();
    let b = *uuid::Uuid::new_v4().as_bytes();
    let mut state = [0u8; 16];
    for i in 0..16 {
        state[i] = a[i] ^ b[i];
    }
    (0..24)
        .map(|i| ALPHANUM[(state[i % 16] ^ b[3 * i % 16]) as usize % ALPHANUM.len()] as char)
        .collect()
}

/// `RDM_CONFIG_DIR` when set, otherwise the per-user data folder.
/// Releases before 0.2.57 were called RDLM; their variable still counts.
pub fn default_config_dir() -> PathBuf {
    for name in ["RDM_CONFIG_DIR", "RDLM_CONFIG_DIR"] {
        if let Some(dir) = std::env::var_os(name).filter(|dir| !dir.is_empty()) {
            return PathBuf::from(dir);
        }
    }
    // Windows: %LOCALAPPDATA%\rdm; Unix: ~/.local/share/rdm
    let base = ["LOCALAPPDATA", "XDG_DATA_HOME"]
        .iter()
        .find_map(std::env::var_os)
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    base.map_or_else(|| PathBuf::from("."), |base| data_dir(&base))
}

/// Data from an RDLM release stays where it is: saved downloads and torrent
/// records hold absolute paths into that folder.
fn data_dir(base: &std::path::Path) -> PathBuf {
    let (current, old) = (base.join("rdm"), base.join("rdlm"));
    if !current.exists() && old.is_dir() {
        return old;
    }
    current
}

pub fn settings_path(config_dir: &std::path::Path) -> PathBuf {
    config_dir.join("settings.json")
}

pub fn load_settings(config_dir: &std::path::Path) -> IntegrationSettings {
    match fs::read_to_string(settings_path(config_dir)) {
        Ok(text) => {
            let mut settings: IntegrationSettings = serde_json::from_str(&text).unwrap_or_default();
            // Move off the reserved port even for configurations from older RDM builds.
            if settings.port == 15151 {
                settings.port = 15152;
            }
            settings
        }
        Err(_) => IntegrationSettings::default(),
    }
}

/// Never take reserved port 15151. If the preferred loopback port is unavailable,
/// let the OS allocate one; native messaging discovers RPC via app.port.
pub async fn bind_integration(port: u16) -> std::io::Result<tokio::net::TcpListener> {
    let preferred = if port == 15151 { 15152 } else { port };
    match tokio::net::TcpListener::bind(("127.0.0.1", preferred)).await {
        Ok(listener) => Ok(listener),
        Err(_) => tokio::net::TcpListener::bind(("127.0.0.1", 0)).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_from_the_old_name_stays_in_use() {
        let base = std::env::temp_dir().join(format!("rdm-data-dir-{}", uuid::Uuid::new_v4()));
        assert_eq!(data_dir(&base), base.join("rdm"));
        fs::create_dir_all(base.join("rdlm")).unwrap();
        assert_eq!(data_dir(&base), base.join("rdlm"));
        fs::create_dir_all(base.join("rdm")).unwrap();
        assert_eq!(data_dir(&base), base.join("rdm"));
        fs::remove_dir_all(&base).unwrap();
    }

    #[tokio::test]
    async fn occupied_port_falls_back_to_loopback() {
        let busy = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let listener = bind_integration(busy.local_addr().unwrap().port())
            .await
            .unwrap();
        assert_ne!(
            listener.local_addr().unwrap().port(),
            busy.local_addr().unwrap().port()
        );
        assert!(listener.local_addr().unwrap().ip().is_loopback());
    }

    #[tokio::test]
    async fn never_binds_reserved_port() {
        assert_eq!(IntegrationSettings::default().port, 15152);
        let listener = bind_integration(15151).await.unwrap();
        assert_ne!(listener.local_addr().unwrap().port(), 15151);
    }
}

pub fn save_settings(
    config_dir: &std::path::Path,
    settings: &IntegrationSettings,
) -> std::io::Result<()> {
    fs::create_dir_all(config_dir)?;
    let text = serde_json::to_string_pretty(settings).expect("settings serialize");
    fs::write(settings_path(config_dir), text)
}
