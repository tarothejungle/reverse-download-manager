//! Job execution: probe -> validate -> prepare -> parallel parts, with
//! two-level retries.
//!
//! Level 1 (inside each part): up to `part_max_tries` attempts, 1s apart
//! by default; the attempt counter resets on first received data.
//! Level 2 (this module): on part failure the whole run restarts
//! (`run_once`), up to `max_retries` times, 3s apart by default. Reset-class
//! failures (lost range support, changed ETag/size) discard part progress.
//! Exhausting job retries ends in the
//! persisted `Error` state; explicit cancellation remains `Paused`.

use std::collections::{BTreeMap, HashSet};
use std::io::SeekFrom;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::engine::Inner;
use crate::error::EngineError;
use crate::models::{DownloadItem, DownloadStatus, PartState};
use crate::probe;

const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(500);

pub(super) async fn run_job(
    inner: Arc<Inner>,
    id: u64,
    token: CancellationToken,
    connections: u32,
) {
    let mut retries: u32 = 0;
    inner.ensure_parts_entry(id);

    loop {
        if token.is_cancelled() {
            let _ = inner.save_parts_sync(id);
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
                let _ = inner.save_parts_sync(id);
                inner.set_status(id, DownloadStatus::Paused).await;
                break;
            }
            Err(e) => {
                if token.is_cancelled() {
                    let _ = inner.save_parts_sync(id);
                    inner.set_status(id, DownloadStatus::Paused).await;
                    break;
                }
                if item.form.is_some() {
                    let _ = inner
                        .update_item(id, |i| i.last_error = Some(e.to_string()))
                        .await;
                    inner.set_status(id, DownloadStatus::Error).await;
                    break;
                }
                if matches!(
                    e,
                    EngineError::UnexpectedHtml | EngineError::UnexpectedHtmlDetail(_)
                ) {
                    inner.set_status(id, DownloadStatus::Error).await;
                    let _ = inner
                        .update_item(id, |i| i.last_error = Some(e.to_string()))
                        .await;
                    break;
                }
                // A refused destination name must not be retried against the same bytes.
                if matches!(e, EngineError::DestinationUnavailable(_)) {
                    inner.set_status(id, DownloadStatus::Error).await;
                    let _ = inner
                        .update_item(id, |i| i.last_error = Some(e.to_string()))
                        .await;
                    break;
                }
                let e = if e.needs_reset() {
                    reset_parts(&inner, id).err().unwrap_or(e)
                } else {
                    let _ = inner.save_parts_sync(id);
                    e
                };
                retries += 1;
                if retries > inner.cfg.max_retries {
                    inner.set_status(id, DownloadStatus::Error).await;
                    let _ = inner
                        .update_item(id, |i| i.last_error = Some(e.to_string()))
                        .await;
                    eprintln!("rdm: download {id} failed: {e}");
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

    // 1. Probe (206 semantics). A form answers with the file itself, from the start.
    let (probe, opened) = if let Some(form) = &item.form {
        let body = form.body.as_deref().ok_or(EngineError::FormMissing)?;
        reset_parts(inner, id)?;
        tokio::select! {
            biased;
            _ = token.cancelled() => return Err(EngineError::Cancelled),
            result = probe::submit_form(&inner.client, &item.url, &item.headers, body) => {
                let (probe, response) = result?;
                (probe, Some(response))
            }
        }
    } else {
        tokio::select! {
            biased;
            _ = token.cancelled() => return Err(EngineError::Cancelled),
            result = probe::probe(&inner.client, &item.url, &item.headers) => (result?, None),
        }
    };
    let resolved = if item.resolve_server_name {
        inner
            .resolve_server_name(id, probe.filename.as_deref())
            .await?
    } else {
        item.clone()
    };
    let item = &resolved;
    // 2. Validate before new metadata can bless incompatible stored parts.
    let parts = inner.parts_snapshot(id);
    let mut fresh = parts.is_empty();
    if !fresh {
        if let (Some(stored), Some(current)) = (item.size, probe.size) {
            if stored != current {
                return Err(EngineError::SizeChanged(stored, current));
            }
        }
        if item.etag.is_some() && item.etag != probe.etag {
            // A disappearing validator is not proof that old bytes match.
            return Err(EngineError::EtagChanged);
        }
        // Server lost range support: only a from-scratch download can
        // proceed, because multipart resume can no longer be validated.
        if !probe.resume_ranges {
            let needs_reset = parts.len() > 1
                || parts
                    .values()
                    .any(|p| p.from > 0 || p.current > 0 || p.completed);
            if needs_reset {
                return Err(EngineError::RangeDropped);
            }
        }
    }

    // Check the existing file before creating or extending a destination.
    if !fresh {
        let max_current = parts.values().map(|p| p.current).max().unwrap_or(0);
        let file_len = std::fs::metadata(inner.active_output_path(item))
            .map(|m| m.len())
            .unwrap_or(0);
        if file_len < max_current {
            reset_parts(inner, id)?;
            fresh = true;
        }
    }

    let Some(item) = inner
        .update_item(id, |i| {
            i.size = probe.size;
            i.etag = probe.etag.clone();
            i.last_error = None;
        })
        .await
    else {
        return Err(EngineError::Cancelled);
    };

    prepare_destination(inner, &item, probe.size, fresh)?;
    if fresh {
        inner.replace_parts(id, initial_parts(probe.size));
        inner.save_parts_sync(id)?;
    }

    // Everything already downloaded (e.g. crash right before completion):
    // skip the transfer entirely.
    if inner.parts_snapshot(id).values().all(|p| p.completed) {
        return Ok(());
    }

    // 4. Tasks + supervisor.
    run_parts(inner, &item, id, probe.resume_ranges, token, connections, opened).await
}

/// A fresh single-part layout covering the whole (possibly unknown) size.
/// Zero-size downloads produce no parts, which the "everything completed"
/// check treats as an immediately finished run.
fn initial_parts(size: Option<u64>) -> BTreeMap<i32, PartState> {
    let mut map = BTreeMap::new();
    if let Some(end) = size.and_then(|s| s.checked_sub(1)) {
        map.insert(
            0,
            PartState {
                id: 0,
                from: 0,
                end: Some(end),
                current: 0,
                completed: false,
            },
        );
    } else if size.is_none() {
        map.insert(
            0,
            PartState {
                id: 0,
                from: 0,
                end: None,
                current: 0,
                completed: false,
            },
        );
    }
    map
}

fn prepare_destination(
    inner: &Arc<Inner>,
    item: &DownloadItem,
    size: Option<u64>,
    restart: bool,
) -> Result<(), EngineError> {
    std::fs::create_dir_all(&item.folder).map_err(|e| {
        EngineError::DestinationUnavailable(format!("{}, {e}", item.folder.display()))
    })?;
    let path = inner.active_output_path(item);

    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|e| EngineError::DestinationUnavailable(format!("{}, {e}", path.display())))?;

    if restart {
        match size {
            Some(size) => crate::sparse::allocate(&file, size, inner.cfg.use_sparse_allocation)
                .map_err(EngineError::Io)?,
            None => file.set_len(0).map_err(EngineError::Io)?,
        }
    }
    Ok(())
}

/// Discard incompatible offsets, but let the next probe establish new bounds.
/// Never resize an output from an obsolete item snapshot or hide an I/O error.
fn reset_parts(inner: &Arc<Inner>, id: u64) -> Result<(), EngineError> {
    inner.replace_parts(id, BTreeMap::new());
    inner.save_parts_sync(id)
}

/// What a finished part task reports back.
enum PartEnd {
    Completed,
    Failed(EngineError),
    Cancelled,
    /// A helper connection gave up before taking over any range. `refused`
    /// means the server would not serve it, so no other helper is tried.
    NotNeeded {
        refused: bool,
    },
}

/// What a single transfer attempt (request + streamed write) reports.
enum Attempt {
    /// Reached the cap or EOF with no cap; carries the final write position.
    Completed(u64),
    /// Token fired; part state was saved inside the attempt.
    Cancelled,
    /// Retryable failure; carries the reason and whether any data arrived.
    Failed { reason: String, received_data: bool },
    /// Immediate failure of the whole job run (no part-level retries help).
    Hard(EngineError),
}

async fn run_parts(
    inner: &Arc<Inner>,
    item: &DownloadItem,
    id: u64,
    resume_ranges: bool,
    token: &CancellationToken,
    connections: u32,
    mut opened: Option<reqwest::Response>,
) -> Result<(), EngineError> {
    let threads = connections.max(1) as usize;
    // Splitting produces mid-file ranged requests; only do it when the
    // server is known to honor ranges and the size is known.
    let dynamic = inner.cfg.dynamic_part_creation && resume_ranges && item.size.is_some();

    let mut set: tokio::task::JoinSet<(i32, PartEnd)> = tokio::task::JoinSet::new();
    let mut running: HashSet<i32> = HashSet::new();
    let part_token = token.child_token();
    if dynamic {
        try_split(inner, id, threads, &running, 0);
    }
    // ponytail: one helper handshake at a time; run several if the round trips
    // ever cost more than the slow tail they shorten.
    let mut may_help = dynamic;
    let mut helping = false;
    let helped = Arc::new(Notify::new());

    loop {
        if token.is_cancelled() {
            drain(set).await;
            let _ = inner.save_parts_sync(id);
            return Err(EngineError::Cancelled);
        }

        // Spawn up to `threads` tasks.
        while set.len() < threads {
            let Some(part_id) = spawnable(&inner.parts_snapshot(id), &running) else {
                break;
            };
            running.insert(part_id);
            set.spawn(part_task(
                inner.clone(),
                item.clone(),
                id,
                part_id,
                part_token.clone(),
                opened.take(),
            ));
        }

        if helping && inner.parts_snapshot(id).values().all(|p| p.completed) {
            // Only an unused helper request is left; do not wait for it.
            part_token.cancel();
            drain(set).await;
            return Ok(());
        }

        if may_help && !helping && set.len() < threads {
            if let Some((owner, part)) = plan_help(inner, id, &running) {
                helping = true;
                running.insert(part.id);
                set.spawn(help_task(
                    inner.clone(),
                    item.clone(),
                    id,
                    owner,
                    part,
                    part_token.clone(),
                    helped.clone(),
                ));
            }
        }

        if set.is_empty() {
            if inner.parts_snapshot(id).values().all(|p| p.completed) {
                return Ok(());
            }
            if token.is_cancelled() {
                let _ = inner.save_parts_sync(id);
                return Err(EngineError::Cancelled);
            }
            return Err(EngineError::Storage(
                "no active parts and download incomplete".into(),
            ));
        }

        tokio::select! {
            _ = token.cancelled() => {
                // Tasks observe the token at chunk boundaries; wait for them.
                drain(set).await;
                let _ = inner.save_parts_sync(id);
                return Err(EngineError::Cancelled);
            }
            _ = helped.notified() => helping = false,
            finished = set.join_next() => {
                match finished {
                    Some(Ok((part_id, PartEnd::NotNeeded { refused }))) => {
                        running.remove(&part_id);
                        helping = false;
                        may_help &= !refused;
                    }
                    Some(Ok((part_id, PartEnd::Completed))) => {
                        running.remove(&part_id);
                        let _ = inner.save_parts_sync(id);
                        inner.emit_progress(id);
                        if dynamic {
                            try_split(inner, id, threads, &running, set.len());
                        }
                    }
                    Some(Ok((_, PartEnd::Cancelled))) => {
                        part_token.cancel();
                        drain(set).await;
                        let _ = inner.save_parts_sync(id);
                        return Err(EngineError::Cancelled);
                    }
                    Some(Ok((_, PartEnd::Failed(e)))) => {
                        part_token.cancel();
                        drain(set).await;
                        return Err(e);
                    }
                    Some(Err(join_err)) => {
                        part_token.cancel();
                        drain(set).await;
                        return Err(EngineError::Storage(format!(
                            "part task failed: {join_err}"
                        )));
                    }
                    None => {
                        // All tasks joined; loop back to resummarize state.
                    }
                }
            }
        }
    }
}

/// Finds an uncompleted part that does not have a running task yet.
fn spawnable(parts: &BTreeMap<i32, PartState>, running: &HashSet<i32>) -> Option<i32> {
    parts
        .values()
        .filter(|p| !p.completed && !running.contains(&p.id))
        .map(|p| p.id)
        .next()
}

/// Picks the running part with the most left and the half a helper could take.
/// Nothing changes until the server has accepted the helper's request.
fn plan_help(inner: &Arc<Inner>, id: u64, running: &HashSet<i32>) -> Option<(i32, PartState)> {
    let parts = inner.parts_snapshot(id);
    let owner = parts
        .values()
        .filter(|p| !p.completed && p.end.is_some() && running.contains(&p.id))
        .max_by_key(|p| p.remaining(None))?;
    let remaining = owner.remaining(None);
    if remaining < inner.cfg.min_part_size.max(1) * 2 {
        return None;
    }
    let from = owner.current.max(owner.from) + remaining / 2;
    let part = PartState {
        id: next_part_id(&parts),
        from,
        end: owner.end,
        current: from,
        completed: false,
    };
    Some((owner.id, part))
}

/// Opens the planned range first, then takes it over from its owner. A refused
/// request (expired link, connection limit) therefore costs the download nothing.
async fn help_task(
    inner: Arc<Inner>,
    item: DownloadItem,
    id: u64,
    owner: i32,
    part: PartState,
    token: CancellationToken,
    helped: Arc<Notify>,
) -> (i32, PartEnd) {
    let part_id = part.id;
    let response = match open_range(&inner, &item, part.from, part.end, &token).await {
        Ok(response) => response,
        Err(Attempt::Cancelled) => return (part_id, PartEnd::Cancelled),
        Err(_) => return (part_id, PartEnd::NotNeeded { refused: true }),
    };
    if !inner.hand_over_part(id, owner, part) {
        return (part_id, PartEnd::NotNeeded { refused: false });
    }
    let _ = inner.save_parts_sync(id);
    helped.notify_one();
    part_task(inner, item, id, part_id, token, Some(response)).await
}

/// Splits the largest remaining idle bounded part (both halves at or above
/// `min_part_size`) to fill free connection slots. Parts that already run are
/// only shortened by `hand_over_part`.
fn try_split(
    inner: &Arc<Inner>,
    id: u64,
    threads: usize,
    running: &HashSet<i32>,
    in_flight: usize,
) {
    let idle = inner
        .parts_snapshot(id)
        .values()
        .filter(|p| !p.completed && !running.contains(&p.id))
        .count();
    let mut free = threads.saturating_sub(in_flight + idle);
    let min_size = inner.cfg.min_part_size;

    while free > 0 {
        let snapshot = inner.parts_snapshot(id);
        let candidate = snapshot
            .values()
            .filter(|p| !p.completed && !running.contains(&p.id) && p.end.is_some())
            .map(|p| (p.id, p.remaining(None)))
            .filter(|&(_, remaining)| remaining >= min_size * 2)
            .max_by_key(|&(_, remaining)| remaining);

        let Some((part_id, remaining)) = candidate else {
            break;
        };
        let Some(part) = inner.read_part(id, part_id) else {
            break;
        };

        let start = part.current.max(part.from);
        let split_at = start + remaining / 2;
        let old_end = part.end;

        inner.update_part(id, part_id, |p| p.end = Some(split_at - 1));
        inner.insert_part(
            id,
            PartState {
                id: next_part_id(&snapshot),
                from: split_at,
                end: old_end,
                current: split_at,
                completed: false,
            },
        );

        // Persist the split immediately so a crash keeps consistent ranges.
        let _ = inner.save_parts_sync(id);
        free -= 1;
    }
}

fn next_part_id(parts: &BTreeMap<i32, PartState>) -> i32 {
    parts
        .keys()
        .max()
        .copied()
        .unwrap_or(-1)
        .checked_add(1)
        .unwrap_or(0)
}

async fn part_task(
    inner: Arc<Inner>,
    item: DownloadItem,
    id: u64,
    part_id: i32,
    token: CancellationToken,
    mut opened: Option<reqwest::Response>,
) -> (i32, PartEnd) {
    let mut tries: u32 = 0;
    loop {
        if token.is_cancelled() {
            return (part_id, PartEnd::Cancelled);
        }
        let Some(part) = inner.read_part(id, part_id) else {
            return (
                part_id,
                PartEnd::Failed(EngineError::Storage(format!(
                    "part {part_id} of {id} vanished"
                ))),
            );
        };
        if part.completed {
            return (part_id, PartEnd::Completed);
        }
        let from = part.current.max(part.from);

        let attempt = match opened.take() {
            Some(response) => receive(&inner, &item, id, part_id, from, response, &token).await,
            None => match open_range(&inner, &item, from, part.end, &token).await {
                Ok(response) => receive(&inner, &item, id, part_id, from, response, &token).await,
                Err(attempt) => attempt,
            },
        };
        match attempt {
            Attempt::Completed(pos) => {
                inner.update_part(id, part_id, |p| {
                    p.current = pos;
                    p.completed = true;
                });
                let _ = inner.save_parts_sync(id);
                inner.emit_progress(id);
                return (part_id, PartEnd::Completed);
            }
            Attempt::Cancelled => return (part_id, PartEnd::Cancelled),
            Attempt::Hard(e) => return (part_id, PartEnd::Failed(e)),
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
                        part_id,
                        PartEnd::Failed(EngineError::PartExhausted(part_id, tries, reason)),
                    );
                }
            }
        }
    }
}

/// Sends one request for a part and checks that the server honours its range.
async fn open_range(
    inner: &Arc<Inner>,
    item: &DownloadItem,
    from: u64,
    end: Option<u64>,
    token: &CancellationToken,
) -> Result<reqwest::Response, Attempt> {
    if item.form.is_some() {
        return Err(Attempt::Hard(EngineError::FormInterrupted));
    }
    // Range header only for mid-file positions.
    let mut builder = inner.client.get(&item.url);
    for (k, v) in &item.headers {
        if k.eq_ignore_ascii_case("host") || k.eq_ignore_ascii_case("range") {
            continue;
        }
        builder = builder.header(k, v);
    }
    if from > 0 {
        let value = match end {
            Some(e) => format!("bytes={from}-{e}"),
            None => format!("bytes={from}-"),
        };
        builder = builder.header(reqwest::header::RANGE, value);
    }

    let response = tokio::select! {
        biased;
        _ = token.cancelled() => return Err(Attempt::Cancelled),
        result = crate::redirect::send(builder) => result,
    };
    let response = match response {
        Ok(r) => r,
        Err(e) => {
            return Err(Attempt::Failed {
                reason: crate::redirect::reason(e),
                received_data: false,
            })
        }
    };

    let status = response.status().as_u16();
    if let Err(e) = probe::validate_file_response(&response, &item.url) {
        return Err(Attempt::Hard(e));
    }
    if !(200..300).contains(&status) {
        return Err(Attempt::Failed {
            reason: format!("HTTP {status}"),
            received_data: false,
        });
    }
    if from > 0 && status == 200 {
        // The server ignored the range for a mid-file request; writing would
        // corrupt the file. Tell the job to reset parts.
        return Err(Attempt::Hard(EngineError::RangeDropped));
    }
    if from > 0 {
        let expected = format!("bytes {from}-");
        let ok = response
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.trim_start().starts_with(&expected))
            .unwrap_or(false);
        if !ok {
            return Err(Attempt::Failed {
                reason: "unexpected Content-Range".to_owned(),
                received_data: false,
            });
        }
    }
    Ok(response)
}

/// Streams a checked response into the file from `from` onwards. The end is
/// read again for every write, because a helper may take over the tail.
async fn receive(
    inner: &Arc<Inner>,
    item: &DownloadItem,
    id: u64,
    part_id: i32,
    from: u64,
    mut response: reqwest::Response,
    token: &CancellationToken,
) -> Attempt {
    // Exclusive end when known, else the item's full size.
    let cap = || -> Option<u64> {
        let end = inner.read_part(id, part_id).and_then(|p| p.end);
        end.map(|e| e + 1).or(item.size)
    };
    // `hand_over_part` keeps this much clear of the owner, so one write can
    // never reach into the helper's range.
    let max_write = inner.cfg.min_part_size.clamp(1, 1 << 30) as usize;

    let path = inner.active_output_path(item);
    let mut file = match tokio::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .await
    {
        Ok(f) => f,
        Err(e) => {
            return Attempt::Hard(EngineError::DestinationUnavailable(format!(
                "{}, {e}",
                path.display()
            )));
        }
    };

    let mut pos = from;
    let mut last_emit = Instant::now();
    let mut received_data = false;
    let mut bytes = tokio_util::bytes::Bytes::new();

    loop {
        if bytes.is_empty() {
            let chunk = tokio::select! {
                biased;
                _ = token.cancelled() => {
                    inner.update_part(id, part_id, |p| p.current = pos);
                    let _ = inner.save_parts_sync(id);
                    return Attempt::Cancelled;
                }
                chunk = response.chunk() => chunk,
            };
            bytes = match chunk {
                Ok(Some(bytes)) => bytes,
                Ok(None) => break, // clean EOF
                Err(e) => {
                    return Attempt::Failed {
                        reason: crate::error::request_reason(&e).into(),
                        received_data,
                    };
                }
            };
        }
        let piece = bytes.split_to(bytes.len().min(max_write));
        if piece.is_empty() {
            continue;
        }

        // Trim when we would run past the cap (a full 200 body on a bounded
        // part, or an over-eager server).
        let cap_now = cap();
        let mut data: &[u8] = &piece;
        if let Some(cap) = cap_now {
            let needed = cap.saturating_sub(pos);
            if data.len() as u64 > needed {
                data = &data[..needed as usize];
            }
        }
        if data.is_empty() {
            pos = cap_now.unwrap_or(pos);
            break;
        }

        if let Err(e) = file.seek(SeekFrom::Start(pos)).await {
            return Attempt::Failed {
                reason: e.to_string(),
                received_data,
            };
        }
        if let Err(e) = file.write_all(data).await {
            return Attempt::Failed {
                reason: e.to_string(),
                received_data,
            };
        }
        // Drain Tokio's pending blocking write before publishing resume offsets.
        if let Err(e) = file.flush().await {
            return Attempt::Failed {
                reason: e.to_string(),
                received_data,
            };
        }
        pos += data.len() as u64;
        received_data = true;
        inner.update_part(id, part_id, |p| p.current = pos);

        let now = Instant::now();
        if now.duration_since(last_emit) >= PROGRESS_EMIT_INTERVAL {
            last_emit = now;
            inner.emit_progress(id);
            let _ = inner.save_parts_sync(id);
        }

        if let Some(done) = cap() {
            if pos >= done {
                break;
            }
        }
    }

    if let Some(done) = cap() {
        if pos < done {
            inner.update_part(id, part_id, |p| p.current = pos);
            let _ = inner.save_parts_sync(id);
            return Attempt::Failed {
                reason: format!("body ended at {pos} before {done}"),
                received_data,
            };
        }
    }
    Attempt::Completed(pos)
}

/// Part-level attempt pacing: sleeps `part_try_delay` (cancel-aware).
/// Returns true when attempts are exhausted.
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

async fn drain(mut set: tokio::task::JoinSet<(i32, PartEnd)>) {
    while let Some(_next) = set.join_next().await {}
}
