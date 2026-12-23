//! Single-slot review inbox. Submitting a source never reads metadata or opens a session.

use std::path::{Component, Path};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

pub const MAX_SOURCE_BYTES: usize = 32767;
pub const MAX_REVIEW_BODY_BYTES: usize = 128 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TorrentReviewRequest {
    pub source: String,
}

impl TorrentReviewRequest {
    /// Syntax only: no canonicalization, existence checks, DNS, or metadata parsing.
    pub fn validate(&self) -> Result<(), ReviewError> {
        let source = &self.source;
        if source.is_empty()
            || source.len() > MAX_SOURCE_BYTES
            || source.trim() != source
            || source.chars().any(char::is_control)
        {
            return Err(ReviewError::InvalidSource);
        }
        if source.starts_with("https://") {
            let url = url::Url::parse(source).map_err(|_| ReviewError::InvalidSource)?;
            if url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
                || url.fragment().is_some()
                || source.chars().any(char::is_whitespace)
            {
                return Err(ReviewError::InvalidSource);
            }
            return Ok(());
        }
        if source.starts_with("magnet:?") {
            if source.len() > 16 * 1024 || source.chars().any(char::is_whitespace) {
                return Err(ReviewError::InvalidSource);
            }
            let url = url::Url::parse(source).map_err(|_| ReviewError::InvalidSource)?;
            let mut hashes = url.query_pairs().filter_map(|(key, value)| {
                (key == "xt").then(|| value.strip_prefix("urn:btih:").map(str::to_owned)).flatten()
            });
            let hash = hashes.next().ok_or(ReviewError::InvalidSource)?;
            let valid = (hash.len() == 40 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
                || (hash.len() == 32 && hash.bytes().all(|byte| {
                    byte.is_ascii_alphabetic() || (b'2'..=b'7').contains(&byte)
                }));
            if !valid || hashes.next().is_some() || url.fragment().is_some() {
                return Err(ReviewError::InvalidSource);
            }
            return Ok(());
        }
        let path = Path::new(source);
        if !path.is_absolute()
            || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("torrent"))
            || path.components().any(|part| matches!(part, Component::ParentDir))
        {
            return Err(ReviewError::InvalidSource);
        }
        #[cfg(windows)]
        {
            // A local disk path is not a UNC share, device, named pipe, or alternate stream.
            if !matches!(path.components().next(), Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), std::path::Prefix::Disk(_)))
                || path.components().any(|part| matches!(part, Component::Normal(value)
                    if value.to_string_lossy().contains(':')))
            {
                return Err(ReviewError::InvalidSource);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewError {
    InvalidSource,
    InboxFull,
    Unavailable,
}

impl ReviewError {
    pub fn code(self) -> &'static str {
        match self {
            Self::InvalidSource => "invalidTorrentSource",
            Self::InboxFull => "torrentReviewInboxFull",
            Self::Unavailable => "torrentReviewUnavailable",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::InvalidSource => "Gunakan path .torrent lokal absolut, URL HTTPS tanpa kredensial, atau magnet v1 yang valid. Kirim hanya field source.",
            Self::InboxFull => "Satu sumber torrent masih menunggu tinjauan. Pakai atau buang kiriman itu di GUI RDM dahulu.",
            Self::Unavailable => "Tinjauan torrent memerlukan GUI RDM yang terbuka dan tidak sedang ditutup. Mode headless tidak menerima torrent.",
        }
    }
}

impl std::fmt::Display for ReviewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code(), self.message())
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewReceipt {
    pub status: &'static str,
    pub network_started: bool,
}

#[derive(Default)]
struct State {
    pending: Option<TorrentReviewRequest>,
    closed: bool,
}

#[derive(Clone)]
pub struct TorrentReviewSender(Arc<Mutex<State>>);

/// The GUI retains the slot until an explicit use/discard, not until its next poll.
pub struct TorrentReviewInbox(Arc<Mutex<State>>);

impl TorrentReviewInbox {
    pub fn new() -> (TorrentReviewSender, Self) {
        let state = Arc::new(Mutex::new(State::default()));
        (TorrentReviewSender(state.clone()), Self(state))
    }

    pub fn pending(&self) -> Option<TorrentReviewRequest> {
        self.0.lock().ok().filter(|state| !state.closed).and_then(|state| state.pending.clone())
    }

    pub fn sender(&self) -> TorrentReviewSender {
        TorrentReviewSender(self.0.clone())
    }

    pub fn take(&mut self) -> Option<TorrentReviewRequest> {
        self.0.lock().ok().filter(|state| !state.closed).and_then(|mut state| state.pending.take())
    }

    pub fn close(&self) {
        close(&self.0);
    }
}

impl Drop for TorrentReviewInbox {
    fn drop(&mut self) {
        self.close();
    }
}

impl TorrentReviewSender {
    pub fn submit(&self, request: TorrentReviewRequest) -> Result<ReviewReceipt, ReviewError> {
        request.validate()?;
        let mut state = self.0.lock().map_err(|_| ReviewError::Unavailable)?;
        if state.closed {
            return Err(ReviewError::Unavailable);
        }
        if state.pending.is_some() {
            return Err(ReviewError::InboxFull);
        }
        state.pending = Some(request);
        Ok(ReviewReceipt { status: "pendingReview", network_started: false })
    }

    pub fn close(&self) {
        close(&self.0);
    }
}

fn close(state: &Mutex<State>) {
    if let Ok(mut state) = state.lock() {
        state.closed = true;
        state.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(source: &str) -> TorrentReviewRequest {
        TorrentReviewRequest { source: source.into() }
    }

    #[test]
    fn source_validation_is_strict_and_does_not_require_an_existing_file() {
        let local = std::env::temp_dir().join("missing-review-fixture.torrent");
        for source in [
            local.to_str().unwrap(),
            "https://127.0.0.1:1/metadata-without-extension?token=private",
            "magnet:?xt=urn:btih:0123456789012345678901234567890123456789",
            "magnet:?xt=urn:btih:ABCDEFGHIJKLMNOPQRSTUVWXYZ234567&dn=Fixture%20file",
        ] {
            request(source).validate().unwrap();
        }
        for source in [
            "", " ", "relative.torrent", "file:///C:/fixture.torrent", "http://localhost/file.torrent",
            "https://user:password@example.test/file", "https://example.test/file#fragment",
            "https://example.test/a b", "https://example.test/a\n", "magnet:?xt=invalid",
            "magnet:?xt=urn:btih:000", "magnet:?xt=urn:btih:0123456789012345678901234567890123456789&xt=urn:btih:0123456789012345678901234567890123456789",
        ] {
            assert_eq!(request(source).validate(), Err(ReviewError::InvalidSource), "{source:?}");
        }
        let long = format!("https://example.test/{}", "a".repeat(MAX_SOURCE_BYTES));
        assert_eq!(request(&long).validate(), Err(ReviewError::InvalidSource));
        for body in [r#"{"source":"https://example.test/file","startDownload":true}"#,
            r#"{"source":"https://example.test/file","headers":{"Cookie":"private"}}"#,
            r#"{"source":"https://example.test/a","source":"https://example.test/b"}"#] {
            assert!(serde_json::from_str::<TorrentReviewRequest>(body).is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn local_source_rejects_remote_device_stream_and_traversal_paths() {
        for source in [r"\\server\share\fixture.torrent", r"\\.\pipe\fixture.torrent",
            r"\\?\C:\fixture.torrent", r"C:\QA\..\fixture.torrent", r"C:\QA\file:stream.torrent"] {
            assert_eq!(request(source).validate(), Err(ReviewError::InvalidSource));
        }
    }

    #[test]
    fn polling_does_not_free_the_slot_and_close_or_drop_rejects_late_submissions() {
        let (sender, mut inbox) = TorrentReviewInbox::new();
        let first = request("https://example.test/first");
        let receipt = sender.submit(first.clone()).unwrap();
        assert_eq!(serde_json::to_value(receipt).unwrap(), serde_json::json!({"status":"pendingReview", "networkStarted":false}));
        for _ in 0..3 {
            assert_eq!(inbox.pending(), Some(first.clone()));
            assert!(matches!(sender.submit(request("https://example.test/second")), Err(ReviewError::InboxFull)));
        }
        assert_eq!(inbox.take(), Some(first));
        sender.submit(request("https://example.test/second")).unwrap();
        inbox.close();
        assert!(inbox.pending().is_none() && inbox.take().is_none());
        assert!(matches!(sender.submit(request("https://example.test/late")), Err(ReviewError::Unavailable)));
        let (sender, inbox) = TorrentReviewInbox::new();
        drop(inbox);
        assert!(matches!(sender.submit(request("https://example.test/late")), Err(ReviewError::Unavailable)));
    }

    #[test]
    fn concurrent_submissions_admit_exactly_one_source() {
        let (sender, inbox) = TorrentReviewInbox::new();
        let barrier = Arc::new(std::sync::Barrier::new(16));
        let joins: Vec<_> = (0..16).map(|index| {
            let sender = sender.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                sender.submit(request(&format!("https://example.test/{index}"))).is_ok()
            })
        }).collect();
        assert_eq!(joins.into_iter().map(|join| join.join().unwrap()).filter(|admitted| *admitted).count(), 1);
        assert!(inbox.pending().is_some());
    }
}
