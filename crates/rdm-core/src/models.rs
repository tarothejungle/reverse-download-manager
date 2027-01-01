//! Persisted models (serde-compatible, stable field names).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Terminal statuses are persisted; `Downloading` is runtime-only and items
/// found in that state on boot are treated as paused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    Paused,
    Queued,
    Downloading,
    Completed,
    Error,
}

impl DownloadStatus {
    pub fn is_terminal(self) -> bool {
        matches!(self, DownloadStatus::Completed | DownloadStatus::Error)
    }
}

/// Downloader selected for an item: HTTP multipart or HLS media playlist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadKind {
    #[default]
    Http,
    Hls,
    Video,
}

impl DownloadKind {
    /// Mirrors the integration layer's default: links ending in `.m3u8`
    /// (case-insensitive) are treated as HLS, everything else as HTTP.
    pub fn infer(url: &str) -> Self {
        let path = url.split(['?', '#']).next().unwrap_or(url);
        if path.to_ascii_lowercase().ends_with(".m3u8") {
            DownloadKind::Hls
        } else {
            DownloadKind::Http
        }
    }
}

/// Marks a download that answers a submitted form (POST, URL-encoded).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FormRequest {
    /// Form fields can hold passwords or tokens, so they are never written to disk.
    #[serde(skip)]
    pub body: Option<std::sync::Arc<str>>,
}

/// One download item. Holds the persisted fields.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloadItem {
    pub id: u64,
    pub url: String,
    #[serde(default)]
    pub kind: DownloadKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_format: Option<String>,
    #[serde(skip)]
    pub video_bytes: u64,
    /// Extra request headers (case preserved as supplied).
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<FormRequest>,
    pub folder: PathBuf,
    pub name: String,
    /// Resolve a missing caller name once, before creating any output.
    #[serde(default)]
    pub resolve_server_name: bool,
    #[serde(default)]
    pub number_server_name_conflicts: bool,
    /// Total size once known; `None` for unknown-size downloads (and for
    /// HLS items until the segments are merged).
    pub size: Option<u64>,
    /// Total media duration in seconds (HLS only).
    #[serde(default)]
    pub duration: Option<f64>,
    /// Validator used on resume: a different ETag after a restart resets
    /// parts.
    #[serde(default)]
    pub etag: Option<String>,
    pub status: DownloadStatus,
    #[serde(default)]
    pub last_error: Option<String>,
    /// Per-item connection override; falls back to the queue default at admission.
    #[serde(default)]
    pub threads: Option<u32>,
    #[serde(default)]
    pub created_at_ms: u64,
    #[serde(default)]
    pub completed_at_ms: Option<u64>,
}

/// One download part with a byte range `[from, end]` (inclusive `end`) and
/// resumed at `current`. `end == None` means "stream until EOF" (unknown
/// size).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PartState {
    pub id: i32,
    pub from: u64,
    #[serde(default)]
    pub end: Option<u64>,
    pub current: u64,
    pub completed: bool,
}

impl PartState {
    pub(crate) fn remaining(&self, size_hint: Option<u64>) -> u64 {
        match self.end {
            Some(end) => (end + 1).saturating_sub(self.current.max(self.from)),
            None => match size_hint {
                Some(total) => total.saturating_sub(self.current.max(self.from)),
                None => u64::MAX,
            },
        }
    }
}

/// One HLS media segment. Segments are independent
/// files keyed by `segment_index` (playlist media sequence + position), so
/// resume only needs the completed flag and the downloaded length. `current`
/// is runtime-only.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SegmentState {
    pub segment_index: i64,
    /// Segment URI exactly as it appears in the playlist (resolved against
    /// the playlist URL or used as-is when absolute).
    pub link: String,
    pub duration: f64,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub length: Option<u64>,
    #[serde(skip)]
    pub current: u64,
}
