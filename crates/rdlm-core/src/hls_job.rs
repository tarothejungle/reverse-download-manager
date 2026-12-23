//! HLS job execution.
//!
//! The playlist is fetched only when no segment state exists yet. Each
//! remaining media segment is downloaded as an independent file under
//! `<db_root>/<id>/<segmentIndex>`, concurrently up to the item's connection
//! count, in segment-index order. Resume trusts completed segments only while
//! their temp file still exists; an incomplete segment restarts from byte 0
//! (`SegmentState::current` is runtime-only). When every segment is
//! complete the files are concatenated in index order into the destination.
//!
//! Retries mirror the HTTP job: per-segment attempts (`part_max_tries`) and
//! job-level retries (`max_retries`); exhaustion exposes Error and retains progress.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

use crate::engine::Inner;
use crate::error::EngineError;
use crate::hls;
use crate::models::{DownloadItem, DownloadStatus, SegmentState};

const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(500);

pub(super) async fn run_job(
    inner: Arc<Inner>,
    id: u64,
    token: CancellationToken,
    connections: u32,
) {
    let mut retries: u32 = 0;
    inner.ensure_segments_entry(id);

    loop {
        if token.is_cancelled() {
            let _ = inner.save_segments_sync(id);
            inner.set_status(id, DownloadStatus::Paused).await;
            break;
        }
        let Some(item) = inner.get_item(id).await else {
            break; // item removed while running
        };

        match run_once(&inner, &item, id, &token, connections).await {
            Ok(()) => {
                if token.is_cancelled() {
                    inner.set_status(id, DownloadStatus::Paused).await;
                    break;
                }
                if let Err(e) = inner.finish(id).await {
                    inner
                        .update_item(id, |i| i.last_error = Some(e.to_string()))
                        .await;
                    inner.set_status(id, DownloadStatus::Error).await;
                }
                break;
            }
            Err(EngineError::Cancelled) => {
                let _ = inner.save_segments_sync(id);
                inner.set_status(id, DownloadStatus::Paused).await;
                break;
            }
            Err(e) => {
                let _ = inner.save_segments_sync(id);
                if token.is_cancelled() {
                    inner.set_status(id, DownloadStatus::Paused).await;
                    break;
                }
                retries += 1;
                if retries > inner.cfg.max_retries {
                    // Job retries exhausted: keep the error on the item.
                    inner
                        .update_item(id, |i| i.last_error = Some(e.to_string()))
                        .await;
                    inner.set_status(id, DownloadStatus::Error).await;
                    eprintln!("rdlm: hls download {id} failed: {e}");
                    break;
                }
                tokio::select! {
                    _ = token.cancelled() => {
                        inner.set_status(id, DownloadStatus::Paused).await;
                        break;
                    }
                    _ = tokio::time::sleep(inner.cfg.job_retry_delay) => {}
                }
            }
        }
    }
}

async fn run_once(
    inner: &Arc<Inner>,
    item: &DownloadItem,
    id: u64,
    token: &CancellationToken,
    connections: u32,
) -> Result<(), EngineError> {
    if token.is_cancelled() {
        return Err(EngineError::Cancelled);
    }
    inner.update_item(id, |i| i.last_error = None).await;

    // 1. Playlist: fetched only for a fresh item.
    if inner.segments_snapshot(id).is_empty() {
        let playlist = tokio::select! {
            biased;
            _ = token.cancelled() => return Err(EngineError::Cancelled),
            result = hls::fetch_playlist(&inner.client, item) => result?,
        };
        let mut map = std::collections::BTreeMap::new();
        for (position, segment) in playlist.segments.iter().enumerate() {
            let segment_index = playlist.media_sequence + position as i64;
            map.insert(
                segment_index,
                SegmentState {
                    segment_index,
                    link: segment.uri.clone(),
                    duration: segment.duration,
                    completed: false,
                    length: None,
                    current: 0,
                },
            );
        }
        let duration: f64 = playlist.segments.iter().map(|s| s.duration).sum();
        inner.replace_segments(id, map);
        inner
            .update_item(id, |i| {
                // Only positive sums are a known duration.
                i.duration = (duration > 0.0).then_some(duration);
            })
            .await;
        let _ = inner.save_segments_sync(id);
    }

    // 2. Completed segments are only valid while their temp file exists.
    let temp_dir = inner.hls_temp_dir(id);
    let mut invalidated = false;
    for segment in inner.segments_snapshot(id).values() {
        if segment.completed && !temp_dir.join(segment.segment_index.to_string()).exists() {
            inner.update_segment(id, segment.segment_index, |s| s.completed = false);
            invalidated = true;
        }
    }
    if invalidated {
        let _ = inner.save_segments_sync(id);
    }

    if inner.segments_snapshot(id).values().all(|s| s.completed) {
        // A crash may leave every segment saved but no assembled destination.
        return assemble(inner, item, id, &temp_dir, token).await;
    }

    std::fs::create_dir_all(&temp_dir)
        .map_err(|e| EngineError::DestinationUnavailable(format!("{}, {e}", temp_dir.display())))?;

    // 3. Download the remaining segments.
    download_segments(inner, item, id, &temp_dir, token, connections).await?;

    // 4. Concatenate in segment order.
    assemble(inner, item, id, &temp_dir, token).await
}

/// What a finished segment task reports back.
enum SegmentEnd {
    Completed,
    Failed(EngineError),
    Cancelled,
}

/// What a single segment attempt reports.
enum Attempt {
    Completed(u64),
    Cancelled,
    Failed { reason: String, received_data: bool },
    Hard(EngineError),
}

async fn download_segments(
    inner: &Arc<Inner>,
    item: &DownloadItem,
    id: u64,
    temp_dir: &PathBuf,
    token: &CancellationToken,
    connections: u32,
) -> Result<(), EngineError> {
    let threads = connections.max(1) as usize;
    let mut set: tokio::task::JoinSet<(i64, SegmentEnd)> = tokio::task::JoinSet::new();
    let mut running: HashSet<i64> = HashSet::new();
    let segment_token = token.child_token();

    loop {
        if token.is_cancelled() {
            drain(set).await;
            let _ = inner.save_segments_sync(id);
            return Err(EngineError::Cancelled);
        }

        while set.len() < threads {
            let Some(segment_index) = next_segment(inner, id, &running) else {
                break;
            };
            running.insert(segment_index);
            set.spawn(segment_task(
                inner.clone(),
                item.clone(),
                id,
                segment_index,
                temp_dir.clone(),
                segment_token.clone(),
            ));
        }

        if set.is_empty() {
            if inner.segments_snapshot(id).values().all(|s| s.completed) {
                return Ok(());
            }
            if token.is_cancelled() {
                let _ = inner.save_segments_sync(id);
                return Err(EngineError::Cancelled);
            }
            return Err(EngineError::Storage(
                "no active segments and download incomplete".into(),
            ));
        }

        tokio::select! {
            _ = token.cancelled() => {
                drain(set).await;
                let _ = inner.save_segments_sync(id);
                return Err(EngineError::Cancelled);
            }
            finished = set.join_next() => {
                match finished {
                    Some(Ok((segment_index, SegmentEnd::Completed))) => {
                        running.remove(&segment_index);
                        let _ = inner.save_segments_sync(id);
                        inner.emit_progress(id);
                    }
                    Some(Ok((_, SegmentEnd::Cancelled))) => {
                        segment_token.cancel();
                        drain(set).await;
                        let _ = inner.save_segments_sync(id);
                        return Err(EngineError::Cancelled);
                    }
                    Some(Ok((_, SegmentEnd::Failed(e)))) => {
                        segment_token.cancel();
                        drain(set).await;
                        return Err(e);
                    }
                    Some(Err(join_err)) => {
                        segment_token.cancel();
                        drain(set).await;
                        return Err(EngineError::Storage(format!(
                            "segment task failed: {join_err}"
                        )));
                    }
                    None => {}
                }
            }
        }
    }
}

/// Lowest-index incomplete segment without a running task.
fn next_segment(inner: &Arc<Inner>, id: u64, running: &HashSet<i64>) -> Option<i64> {
    inner
        .segments_snapshot(id)
        .values()
        .filter(|s| !s.completed && !running.contains(&s.segment_index))
        .map(|s| s.segment_index)
        .next()
}

async fn segment_task(
    inner: Arc<Inner>,
    item: DownloadItem,
    id: u64,
    segment_index: i64,
    temp_dir: PathBuf,
    token: CancellationToken,
) -> (i64, SegmentEnd) {
    let mut tries: u32 = 0;
    loop {
        if token.is_cancelled() {
            return (segment_index, SegmentEnd::Cancelled);
        }
        let Some(segment) = inner.read_segment(id, segment_index) else {
            return (
                segment_index,
                SegmentEnd::Failed(EngineError::Storage(format!(
                    "segment {segment_index} of {id} vanished"
                ))),
            );
        };
        if segment.completed {
            return (segment_index, SegmentEnd::Completed);
        }

        match run_attempt(
            &inner,
            &item,
            id,
            segment_index,
            &segment.link,
            &temp_dir,
            &token,
        )
        .await
        {
            Attempt::Completed(written) => {
                inner.update_segment(id, segment_index, |s| {
                    s.completed = true;
                    s.length = Some(written);
                    s.current = written;
                });
                let _ = inner.save_segments_sync(id);
                inner.emit_progress(id);
                return (segment_index, SegmentEnd::Completed);
            }
            Attempt::Cancelled => return (segment_index, SegmentEnd::Cancelled),
            Attempt::Hard(e) => return (segment_index, SegmentEnd::Failed(e)),
            Attempt::Failed {
                reason,
                received_data,
            } => {
                // Reset the attempt counter when data flowed.
                if received_data {
                    tries = 0;
                }
                if wait_for_retry(&inner.cfg, &token, &mut tries).await {
                    return (
                        segment_index,
                        SegmentEnd::Failed(EngineError::SegmentExhausted(
                            segment_index,
                            tries,
                            reason,
                        )),
                    );
                }
            }
        }
    }
}

/// One request + streamed write for a segment. Always starts at byte 0: the
/// temp file is truncated, never appended to.
async fn run_attempt(
    inner: &Arc<Inner>,
    item: &DownloadItem,
    id: u64,
    segment_index: i64,
    link: &str,
    temp_dir: &PathBuf,
    token: &CancellationToken,
) -> Attempt {
    let url = match hls::resolve_url(&item.url, link) {
        Ok(url) => url,
        Err(e) => return Attempt::Hard(e),
    };

    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some()
        || (item.url.starts_with("https:") && url.scheme() != "https") {
        return Attempt::Hard(EngineError::HlsUnsupported("Alamat segmen tidak aman.".into()));
    }
    let mut request = inner.client.get(url.clone());
    if url.scheme() == "https" && reqwest::Url::parse(&item.url).is_ok_and(|base| base.origin() == url.origin()) {
        for (name, value) in &item.headers {
            if name.eq_ignore_ascii_case("user-agent") {
                request = request.header(name, value);
            } else if name.eq_ignore_ascii_case("referer") {
                if let Ok(source) = reqwest::Url::parse(value) {
                    if source.scheme() == "https" {
                        request = request.header(name, format!("{}/", source.origin().ascii_serialization()));
                    }
                }
            }
        }
    }
    let response = tokio::select! {
        biased;
        _ = token.cancelled() => return Attempt::Cancelled,
        result = request.send() => result,
    };
    let mut response = match response {
        Ok(r) => r,
        Err(e) => {
            return Attempt::Failed {
                reason: crate::error::request_reason(&e).into(),
                received_data: false,
            }
        }
    };

    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Attempt::Failed {
            reason: format!("status {status}"),
            received_data: false,
        };
    }

    let path = temp_dir.join(segment_index.to_string());
    let mut file = match tokio::fs::File::create(&path).await {
        Ok(f) => f,
        Err(e) => {
            return Attempt::Hard(EngineError::DestinationUnavailable(format!(
                "{}, {e}",
                path.display()
            )));
        }
    };

    let mut written: u64 = 0;
    let invalid = || Attempt::Hard(EngineError::HlsUnsupported(format!(
        "Segmen {} bukan MPEG-TS yang valid atau terpotong.", segment_index + 1
    )));
    let mut last_emit = Instant::now();
    let mut received_data = false;

    loop {
        let chunk = tokio::select! {
            biased;
            _ = token.cancelled() => {
                inner.update_segment(id, segment_index, |s| s.current = written);
                let _ = inner.save_segments_sync(id);
                return Attempt::Cancelled;
            }
            chunk = response.chunk() => chunk,
        };
        let bytes = match chunk {
            Ok(Some(bytes)) => bytes,
            Ok(None) => break, // clean EOF
            Err(e) => {
                return Attempt::Failed {
                    reason: e.to_string(),
                    received_data,
                };
            }
        };
        if bytes.is_empty() {
            continue;
        }

        // A network chunk may start in the middle of a 188-byte packet.
        let offset = (written % 188) as usize;
        for sync in ((188 - offset) % 188..bytes.len()).step_by(188) {
            if bytes[sync] != 0x47 { return invalid(); }
        }
        for control in ((191 - offset) % 188..bytes.len()).step_by(188) {
            if bytes[control] & 0x30 == 0 { return invalid(); }
        }
        if let Err(e) = file.write_all(&bytes).await {
            return Attempt::Failed {
                reason: e.to_string(),
                received_data,
            };
        }
        // Cooperative cancellation must wait for any pending blocking write.
        if let Err(e) = file.flush().await {
            return Attempt::Failed {
                reason: e.to_string(),
                received_data,
            };
        }
        written += bytes.len() as u64;
        received_data = true;
        inner.update_segment(id, segment_index, |s| s.current = written);

        let now = Instant::now();
        if now.duration_since(last_emit) >= PROGRESS_EMIT_INTERVAL {
            last_emit = now;
            inner.emit_progress(id);
            let _ = inner.save_segments_sync(id);
        }
    }

    if let Err(e) = file.flush().await {
        return Attempt::Failed {
            reason: e.to_string(),
            received_data,
        };
    }

    if written == 0 || written % 188 != 0 { return invalid(); }
    Attempt::Completed(written)
}

/// Segment-level attempt pacing (same knobs as HTTP parts). Returns true when
/// attempts are exhausted.
async fn wait_for_retry(
    cfg: &crate::settings::EngineConfig,
    token: &CancellationToken,
    tries: &mut u32,
) -> bool {
    *tries += 1;
    if *tries >= cfg.part_max_tries {
        return true;
    }
    tokio::select! {
        _ = token.cancelled() => { *tries = cfg.part_max_tries; true }
        _ = tokio::time::sleep(cfg.part_try_delay) => false,
    }
}

/// Concatenates the segment files in ascending index order into the
/// destination used by the engine (`active_output_path`).
async fn assemble(
    inner: &Arc<Inner>,
    item: &DownloadItem,
    id: u64,
    temp_dir: &PathBuf,
    token: &CancellationToken,
) -> Result<(), EngineError> {
    let output = inner.active_output_path(item);
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            EngineError::DestinationUnavailable(format!("{}, {e}", parent.display()))
        })?;
    }

    let mut destination = tokio::fs::File::create(&output)
        .await
        .map_err(|e| EngineError::DestinationUnavailable(format!("{}, {e}", output.display())))?;

    for segment in inner.segments_snapshot(id).values() {
        if token.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        let part_path = temp_dir.join(segment.segment_index.to_string());
        let mut source = tokio::fs::File::open(&part_path).await.map_err(|e| {
            EngineError::DestinationUnavailable(format!("{}, {e}", part_path.display()))
        })?;
        tokio::io::copy(&mut source, &mut destination)
            .await
            .map_err(EngineError::Io)?;
    }

    destination.flush().await.map_err(EngineError::Io)?;
    Ok(())
}

async fn drain(mut set: tokio::task::JoinSet<(i64, SegmentEnd)>) {
    while let Some(_next) = set.join_next().await {}
}
