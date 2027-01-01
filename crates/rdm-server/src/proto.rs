//! Wire-format models for the integration surface (camelCase field
//! names, `type` polymorphic discriminator `"http"` / `"hls"`).
//!
//! `hls`-typed credentials are mapped to the HLS engine; only unencrypted
//! media playlists with `.ts` segments are supported (no master playlists).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// One incoming download credential. The `type` field is the `"http"` /
/// `"hls"` discriminator.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadCredentials {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict_policy: Option<String>,
    #[serde(rename = "type")]
    pub kind: String,
    pub link: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    /// URL-encoded body when the file answers a submitted form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_page: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_name: Option<String>,
}

impl DownloadCredentials {
    pub fn download_kind(&self) -> Result<rdm_core::DownloadKind, &'static str> {
        let url = url::Url::parse(&self.link).map_err(|_| "Sumber HTTP/HLS harus berupa URL HTTP/HTTPS yang valid.")?;
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
            return Err("Sumber HTTP/HLS harus berupa URL HTTP/HTTPS. Magnet dan file torrent lokal memakai jalur tinjauan torrent.");
        }
        if self.kind.eq_ignore_ascii_case("http") {
            Ok(rdm_core::DownloadKind::Http)
        } else if self.kind.eq_ignore_ascii_case("hls") {
            Ok(rdm_core::DownloadKind::Hls)
        } else {
            Err("Tipe unduhan harus http atau hls. Torrent memakai jalur tinjauan terpisah.")
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddOptions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default)]
    pub silent_add: bool,
    #[serde(default)]
    pub silent_start: bool,
}

/// Envelope accepted by `POST /add`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddDownloadsFromIntegration {
    pub items: Vec<DownloadCredentials>,
    #[serde(default)]
    pub options: AddOptions,
}

/// `POST /add` accepts either the envelope or a legacy bare array of
/// credentials.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AddDownloadsRequest {
    Envelope(AddDownloadsFromIntegration),
    /// Legacy callers send a bare array; defaults apply
    /// (silentAdd = false, silentStart = false).
    Bare(Vec<DownloadCredentials>),
}

impl AddDownloadsRequest {
    pub fn into_parts(self) -> (Vec<DownloadCredentials>, AddOptions) {
        match self {
            AddDownloadsRequest::Envelope(env) => (env.items, env.options),
            AddDownloadsRequest::Bare(items) => (items, AddOptions::default()),
        }
    }
}

/// Body of `POST /start-headless-download`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewDownloadTask {
    pub download_source: DownloadCredentials,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_id: Option<i64>,
    #[serde(default)]
    pub start_download: bool,
    #[serde(default)]
    pub start_queue: bool,
}

/// Response element of `GET /queues`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiQueueModel {
    pub id: i64,
    pub name: String,
}

/// Single-instance `showDownload` reply element.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowDownloadIpc {
    pub name: String,
    pub folder: String,
    pub id: u64,
    pub percent: Option<i64>,
    pub status: String,
}
