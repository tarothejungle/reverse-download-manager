//! Reverse download manager — download engine.
//!
//! HTTP multipart downloads plus unencrypted HLS media playlists, with
//! these semantics:
//!
//! - **Probe** with `Range: bytes=0-255` GET; resume is only assumed when the
//!   server answers `206` with a parseable `Content-Range` total, not
//!   merely `Accept-Ranges`.
//! - **Multipart offsets**: each part owns `[from, end]` and writes at
//!   `current` into a single destination file.
//! - **Two-level retries**: parts retry up to 10 attempts (1s apart,
//!   counter reset on first progress), jobs retry up to
//!   `EngineConfig::max_retries` (3 by default, 3s apart). A failed
//!   range/etag/size validation loses progress by design.
//! - **Dynamic part splitting**: when a slot frees, the largest remaining
//!   part is split so both halves stay >= `min_part_size` (default 512 KiB).
//! - **Persistence**: per-item and per-part JSON files, temp-write +
//!   atomic-replace (rb storage crate).
//! - **Windows sparse allocation** when enabled.
//! - **HLS**: media playlist fetched once (content-type gate with a 2 MiB
//!   lenient fallback), `.ts` segments only, encryption rejected, segments
//!   downloaded concurrently into `<db_root>/<id>/<index>` and merged in
//!   order; completed segments survive pause/resume while their temp file
//!   exists. Master playlists are not expanded.
//!
//! Out of scope: scheduling, speed limiting, proxy/DNS options, and
//! master-playlist variant selection.

mod db;
mod engine;
mod error;
mod hls;
mod hls_job;
mod http_job;
mod models;
mod probe;
mod queue;
mod redirect;
mod settings;
mod sparse;
mod storage;
#[cfg(all(windows, feature = "windows"))]
#[allow(dead_code)] // Not connected to production transfers yet.
mod video_job_windows;
#[cfg(windows)]
#[allow(dead_code)] // Used by the experimental Windows process launcher.
mod video_windows_command;
#[cfg(windows)]
#[allow(dead_code)] // Used by the experimental Windows process launcher.
mod video_windows_environment;
#[allow(dead_code)] // Lifecycle is not connected to production transfers yet.
mod video_lifecycle;
pub mod video_metadata;
pub mod video_output;
pub mod video_probe;
pub mod video_transfer;

pub use engine::{ConflictPolicy, DownloadEngine, EngineEvent, NewDownload, OwnedProgress};
pub use error::{AddError, EngineError};
pub use models::{DownloadItem, DownloadKind, DownloadStatus, FormRequest, PartState, SegmentState};
pub use queue::{QueueSettings, QueueSnapshot};
pub use settings::EngineConfig;
