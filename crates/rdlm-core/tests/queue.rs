mod support;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use rdlm_core::{DownloadEngine, DownloadKind, DownloadStatus, EngineConfig, NewDownload};
use support::{generate_test_bytes, temp_dir, Gate, HlsServer, Mode, TestServer};

async fn add(engine: &DownloadEngine, url: &str, folder: &std::path::Path, name: &str) -> u64 {
    engine
        .add(NewDownload {
            url: url.into(),
            folder: folder.into(),
            name: Some(name.into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Http,
            start: true,
        })
        .await
        .unwrap()
}

async fn idle(engine: &DownloadEngine) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let queue = engine.queue().await;
            if queue.active.is_empty() && queue.settings.order.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

async fn until(mut ready: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while !ready() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("fixture did not reach its gate");
}

fn hls_source(dir: &std::path::Path) -> Vec<u8> {
    std::fs::create_dir_all(dir).unwrap();
    let mut playlist = String::from("#EXTM3U\n");
    let mut output = Vec::new();
    for n in 0..4 {
        let mut bytes = support::ts_bytes(64 * 1024);
        bytes[4] = n;
        std::fs::write(dir.join(format!("seg-{n}.ts")), &bytes).unwrap();
        playlist.push_str(&format!("#EXTINF:1,\nseg-{n}.ts\n"));
        output.extend(bytes);
    }
    playlist.push_str("#EXT-X-ENDLIST\n");
    std::fs::write(dir.join("playlist.m3u8"), playlist).unwrap();
    output
}

#[tokio::test]
async fn fifo_reorder_pause_remove_and_refill_share_one_slot() {
    let dir = temp_dir("queue-fifo");
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = generate_test_bytes(128 * 1024);
    let source = dir.join("source.bin");
    std::fs::write(&source, &bytes).unwrap();
    let gate = Gate::new_closed();
    let server = TestServer::start_gated(&source, gate.clone());
    let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
    engine.configure_queue(1, 1).await.unwrap();
    let a = add(&engine, &server.url, &dir.join("files"), "a.bin").await;
    let b = add(&engine, &server.url, &dir.join("files"), "b.bin").await;
    let c = add(&engine, &server.url, &dir.join("files"), "c.bin").await;
    assert_eq!(engine.queue().await.active, vec![a]);
    assert_eq!(engine.item(b).await.unwrap().status, DownloadStatus::Queued);
    assert!(!engine.start(b).await.unwrap());
    engine.reorder_queue(vec![a, c, b]).await.unwrap();
    assert!(engine.reorder_queue(vec![a, b, b]).await.is_err());
    assert!(engine.pause_checked(b).await.unwrap());
    engine.remove(b, false).await.unwrap();
    assert_eq!(engine.queue().await.settings.order, vec![a, c]);
    engine.pause_checked(a).await.unwrap();
    engine.wait_until_idle(a).await;
    assert_eq!(engine.queue().await.active, vec![c]);
    gate.open();
    idle(&engine).await;
    assert_eq!(std::fs::read(dir.join("files/c.bin")).unwrap(), bytes);
    assert_eq!(engine.item(a).await.unwrap().status, DownloadStatus::Paused);
    engine.shutdown().await;
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn simultaneous_starts_respect_limit_and_lowering_does_not_abort() {
    let dir = temp_dir("queue-parallel");
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("source.bin");
    std::fs::write(&source, generate_test_bytes(128 * 1024)).unwrap();
    let gate = Gate::new_closed();
    let server = TestServer::start_gated(&source, gate.clone());
    let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
    engine.configure_queue(2, 1).await.unwrap();
    let mut tasks = tokio::task::JoinSet::new();
    for n in 0..8 {
        let engine = engine.clone();
        let url = server.url.clone();
        let folder = dir.join("files");
        tasks.spawn(async move { add(&engine, &url, &folder, &format!("{n}.bin")).await });
    }
    while let Some(result) = tasks.join_next().await {
        result.unwrap();
    }
    assert_eq!(engine.queue().await.active.len(), 2);
    assert_eq!(engine.queue().await.settings.order.len(), 8);
    engine.configure_queue(1, 1).await.unwrap();
    assert_eq!(engine.queue().await.active.len(), 2);
    gate.open();
    idle(&engine).await;
    assert!(engine
        .items()
        .await
        .iter()
        .all(|i| i.status == DownloadStatus::Completed));
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn restart_preserves_order_and_limits_without_starting_transfers() {
    let dir = temp_dir("queue-restart");
    let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
    engine.configure_queue(1, 2).await.unwrap();
    engine.pause_queue().await;
    let a = add(&engine, "http://127.0.0.1:1/a", &dir.join("files"), "a.bin").await;
    let b = add(&engine, "http://127.0.0.1:1/b", &dir.join("files"), "b.bin").await;
    engine.reorder_queue(vec![b, a]).await.unwrap();
    engine.set_connections(b, Some(3)).await.unwrap();
    drop(engine);
    let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
    let queue = engine.queue().await;
    assert!(!queue.running);
    assert!(queue.active.is_empty());
    assert_eq!(queue.settings.order, vec![b, a]);
    assert_eq!(queue.settings.max_active, 1);
    assert_eq!(queue.settings.default_threads, 2);
    assert_eq!(engine.item(b).await.unwrap().threads, Some(3));
    assert_eq!(engine.item(b).await.unwrap().status, DownloadStatus::Paused);
    assert!(!dir.join("files/b.bin").exists());
    assert!(engine.configure_queue(0, 1).await.is_err());
    assert!(engine.set_connections(b, Some(33)).await.is_err());
    engine.remove(a, false).await.unwrap();
    engine.remove(b, false).await.unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn failed_job_releases_slot_for_next_job() {
    let dir = temp_dir("queue-failure");
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("source.bin");
    let bytes = generate_test_bytes(4096);
    std::fs::write(&source, &bytes).unwrap();
    let server = TestServer::start(&source);
    let engine = DownloadEngine::new(
        &dir,
        EngineConfig {
            max_retries: 0,
            ..EngineConfig::default()
        },
    )
    .unwrap();
    engine.configure_queue(1, 1).await.unwrap();
    engine.pause_queue().await;
    let bad = add(
        &engine,
        "http://127.0.0.1:1/a",
        &dir.join("files"),
        "bad.bin",
    )
    .await;
    let good = add(&engine, &server.url, &dir.join("files"), "good.bin").await;
    engine.start_queue().await.unwrap();
    idle(&engine).await;
    assert_eq!(
        engine.item(bad).await.unwrap().status,
        DownloadStatus::Error
    );
    assert_eq!(
        engine.item(good).await.unwrap().status,
        DownloadStatus::Completed
    );
    assert_eq!(std::fs::read(dir.join("files/good.bin")).unwrap(), bytes);
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn queue_write_failure_does_not_change_memory_or_admit_worker() {
    let dir = temp_dir("queue-storage-error");
    let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
    engine.configure_queue(1, 1).await.unwrap();
    engine.pause_queue().await;
    let id = engine
        .add(NewDownload {
            url: "http://127.0.0.1:1/file".into(),
            folder: dir.join("files"),
            name: Some("out.bin".into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Http,
            start: false,
        })
        .await
        .unwrap();
    std::fs::create_dir(dir.join("queue.json.tmp")).unwrap();
    assert!(engine.start(id).await.is_err());
    assert!(engine.configure_queue(2, 2).await.is_err());
    let queue = engine.queue().await;
    assert!(queue.settings.order.is_empty());
    assert!(queue.active.is_empty());
    assert_eq!(queue.settings.max_active, 1);
    assert_eq!(
        engine.item(id).await.unwrap().status,
        DownloadStatus::Paused
    );
    std::fs::remove_dir(dir.join("queue.json.tmp")).unwrap();
    engine.remove(id, false).await.unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn restored_stale_and_duplicate_ids_are_pruned_before_admission() {
    let dir = temp_dir("queue-stale");
    let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
    engine.pause_queue().await;
    let id = add(&engine, "http://127.0.0.1:1/a", &dir.join("files"), "a.bin").await;
    engine.shutdown().await;
    drop(engine);
    let path = dir.join("queue.json");
    let mut stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    stored["order"] = serde_json::json!([u64::MAX, id, id]);
    std::fs::write(&path, serde_json::to_vec(&stored).unwrap()).unwrap();
    let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
    // A failed reconciliation must not admit even the valid ID.
    std::fs::create_dir(dir.join("queue.json.tmp")).unwrap();
    assert!(engine.start_queue().await.is_err());
    let queue = engine.queue().await;
    assert!(!queue.running);
    assert!(queue.active.is_empty());
    assert_eq!(queue.settings.order, vec![u64::MAX, id, id]);
    std::fs::remove_dir(dir.join("queue.json.tmp")).unwrap();
    engine.start_queue().await.unwrap();
    assert_eq!(engine.queue().await.settings.order, vec![id]);
    engine.shutdown().await;
    engine.remove(id, false).await.unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn pause_cancels_stalled_http_headers_and_refills_the_shared_slot() {
    for probe in [true, false] {
        let dir = temp_dir("queue-http-headers");
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.bin");
        let bytes = generate_test_bytes(64 * 1024);
        std::fs::write(&source, &bytes).unwrap();
        let gate = Gate::new_closed();
        let stalled = TestServer::start_with_mode(
            &source,
            Mode::StallHeaders {
                gate: gate.clone(),
                probe,
            },
        );
        let healthy = TestServer::start(&source);
        let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
        engine.configure_queue(1, 1).await.unwrap();
        let first = add(&engine, &stalled.url, &dir.join("files"), "first.bin").await;
        let second = add(&engine, &healthy.url, &dir.join("files"), "second.bin").await;
        tokio::time::timeout(Duration::from_secs(2), async {
            while if probe {
                stalled.request_count() == 0
            } else {
                stalled.part_request_count() == 0
            } {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(engine.queue().await.active, vec![first]);
        assert_eq!(healthy.part_request_count(), 0);
        engine.pause_checked(first).await.unwrap();
        let paused =
            tokio::time::timeout(Duration::from_millis(500), engine.wait_until_idle(first)).await;
        // Always release the fixture, even on the pre-fix failing path.
        gate.open();
        engine.wait_until_idle(first).await;
        idle(&engine).await;
        assert_eq!(
            engine.item(first).await.unwrap().status,
            DownloadStatus::Paused
        );
        assert_eq!(
            engine.item(second).await.unwrap().status,
            DownloadStatus::Completed
        );
        assert_eq!(std::fs::read(dir.join("files/second.bin")).unwrap(), bytes);
        engine.shutdown().await;
        std::fs::remove_dir_all(dir).unwrap();
        assert!(
            paused.is_ok(),
            "pause must not wait for server headers (probe={probe})"
        );
    }
}

#[tokio::test]
async fn shutdown_cancels_stalled_hls_playlist_and_segment_headers() {
    for path in ["/playlist.m3u8", "/seg.ts"] {
        let dir = temp_dir("queue-hls-headers");
        let source = dir.join("source");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(
            source.join("playlist.m3u8"),
            "#EXTM3U\n#EXTINF:1,\nseg.ts\n#EXT-X-ENDLIST\n",
        )
        .unwrap();
        std::fs::write(source.join("seg.ts"), support::ts_bytes(64 * 1024)).unwrap();
        let gate = Gate::new_closed();
        let server = HlsServer::start_header_gated(&source, path, gate.clone());
        let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
        let id = engine
            .add(NewDownload {
                url: server.url.clone(),
                folder: dir.join("files"),
                name: Some("out.ts".into()),
                headers: BTreeMap::new(),
                kind: DownloadKind::Hls,
                start: true,
            })
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while server.request_count(path) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        let stopped = tokio::time::timeout(Duration::from_millis(500), engine.shutdown()).await;
        gate.open();
        engine.shutdown().await;
        assert_eq!(
            engine.item(id).await.unwrap().status,
            DownloadStatus::Paused
        );
        assert_eq!(engine.queue().await.settings.order, vec![id]);
        assert!(engine.queue().await.active.is_empty());
        assert!(!dir.join("files/out.ts").exists());
        std::fs::remove_dir_all(dir).unwrap();
        assert!(
            stopped.is_ok(),
            "shutdown must cancel stalled HLS headers at {path}"
        );
    }
}

#[tokio::test]
async fn completion_queue_save_failure_stops_admission_and_does_not_retry_terminal_items() {
    let dir = temp_dir("queue-terminal-storage");
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("source.bin");
    let bytes = generate_test_bytes(128 * 1024);
    std::fs::write(&source, &bytes).unwrap();
    let gate = Gate::new_closed();
    let server = TestServer::start_gated(&source, gate.clone());
    let engine = DownloadEngine::new(
        &dir,
        EngineConfig {
            append_ext_to_incomplete: true,
            ..EngineConfig::default()
        },
    )
    .unwrap();
    engine.configure_queue(1, 1).await.unwrap();
    engine.pause_queue().await;
    let first = add(&engine, &server.url, &dir.join("files"), "first.bin").await;
    let second = add(&engine, &server.url, &dir.join("files"), "second.bin").await;
    engine.start_queue().await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while server.part_request_count() == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    std::fs::create_dir(dir.join("files/first.bin")).unwrap();
    std::fs::create_dir(dir.join("queue.json.tmp")).unwrap();
    gate.open();
    engine.wait_until_idle(first).await;
    let queue = engine.queue().await;
    assert!(!queue.running);
    assert!(queue.active.is_empty());
    assert_eq!(queue.settings.order, vec![first, second]);
    assert_eq!(
        engine.item(first).await.unwrap().status,
        DownloadStatus::Error
    );
    assert_eq!(
        server.part_request_count(),
        1,
        "a failed queue commit must block refill"
    );
    assert_eq!(
        std::fs::read(dir.join("files/first.rdlm.bin")).unwrap(),
        bytes
    );
    std::fs::remove_dir(dir.join("queue.json.tmp")).unwrap();
    std::fs::remove_dir(dir.join("files/first.bin")).unwrap();
    engine.start_queue().await.unwrap();
    idle(&engine).await;
    let first_status = engine.item(first).await.unwrap().status;
    assert_eq!(
        engine.item(second).await.unwrap().status,
        DownloadStatus::Completed
    );
    assert_eq!(std::fs::read(dir.join("files/second.bin")).unwrap(), bytes);
    engine.shutdown().await;
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(
        first_status,
        DownloadStatus::Error,
        "repairing the queue must not silently retry a terminal failure"
    );
}

#[tokio::test]
async fn shutdown_closes_admission_against_late_starts() {
    let dir = temp_dir("queue-shutdown-sealed");
    let engine = DownloadEngine::new(
        &dir,
        EngineConfig {
            max_retries: 0,
            ..EngineConfig::default()
        },
    )
    .unwrap();
    let id = engine
        .add(NewDownload {
            url: "http://127.0.0.1:1/file".into(),
            folder: dir.join("files"),
            name: Some("out.bin".into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Http,
            start: false,
        })
        .await
        .unwrap();
    engine.shutdown().await;
    let restarted = engine.start(id).await;
    engine.shutdown().await;
    engine.remove(id, false).await.unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert!(
        restarted.is_err(),
        "shutdown must reject new admission from existing clients"
    );
}

#[tokio::test]
async fn connection_write_failure_keeps_previous_override_in_memory_and_on_disk() {
    let dir = temp_dir("queue-connection-storage");
    let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
    engine.pause_queue().await;
    let id = add(&engine, "http://127.0.0.1:1/a", &dir.join("files"), "a.bin").await;
    engine.set_connections(id, Some(2)).await.unwrap();
    let tmp = dir.join("list").join(format!("{id}.json.tmp"));
    std::fs::create_dir(&tmp).unwrap();
    assert!(engine.set_connections(id, Some(3)).await.is_err());
    assert_eq!(engine.item(id).await.unwrap().threads, Some(2));
    assert_eq!(engine.db().load_item(id).unwrap().unwrap().threads, Some(2));
    std::fs::remove_dir(tmp).unwrap();
    engine.shutdown().await;
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn mixed_http_hls_admission_applies_real_connection_defaults_and_overrides() {
    let dir = temp_dir("queue-mixed-connections");
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = generate_test_bytes(512 * 1024);
    let source = dir.join("source.bin");
    std::fs::write(&source, &bytes).unwrap();
    let first_gate = Gate::new_closed();
    let last_gate = Gate::new_closed();
    let hls_gate = Gate::new_closed();
    let first_server = TestServer::start_gated(&source, first_gate.clone());
    let last_server = TestServer::start_gated(&source, last_gate.clone());
    let hls_bytes = hls_source(&dir.join("hls"));
    let hls_server = HlsServer::start_gated(dir.join("hls"), hls_gate.clone());
    let engine = DownloadEngine::new(
        &dir,
        EngineConfig {
            min_part_size: 32 * 1024,
            ..EngineConfig::default()
        },
    )
    .unwrap();
    engine.configure_queue(1, 2).await.unwrap();
    engine.pause_queue().await;
    let first = add(&engine, &first_server.url, &dir.join("files"), "first.bin").await;
    let hls = engine
        .add(NewDownload {
            url: hls_server.url.clone(),
            folder: dir.join("files"),
            name: Some("merged.ts".into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Hls,
            start: true,
        })
        .await
        .unwrap();
    let last = add(&engine, &last_server.url, &dir.join("files"), "last.bin").await;
    engine.set_connections(hls, Some(3)).await.unwrap();
    engine.set_connections(last, Some(1)).await.unwrap();
    engine.start_queue().await.unwrap();
    until(|| first_server.part_request_count() == 2).await;
    assert_eq!(engine.queue().await.active, vec![first]);
    assert_eq!(hls_server.request_count("playlist.m3u8"), 0);
    assert_eq!(last_server.request_count(), 0);
    assert_eq!(engine.db().load_parts(first).unwrap().unwrap().len(), 2);
    assert!(engine.set_connections(first, Some(4)).await.is_err());
    engine.configure_queue(1, 4).await.unwrap();
    assert_eq!(first_server.part_request_count(), 2);
    first_gate.open();
    until(|| {
        hls_server
            .requests()
            .iter()
            .filter(|p| p.ends_with(".ts"))
            .count()
            == 3
    })
    .await;
    assert_eq!(engine.queue().await.active, vec![hls]);
    assert_eq!(hls_server.request_count("seg-3.ts"), 0);
    assert_eq!(last_server.request_count(), 0);
    hls_gate.open();
    until(|| last_server.part_request_count() == 1).await;
    assert_eq!(engine.queue().await.active, vec![last]);
    assert_eq!(engine.db().load_parts(last).unwrap().unwrap().len(), 1);
    last_gate.open();
    idle(&engine).await;
    assert_eq!(std::fs::read(dir.join("files/first.bin")).unwrap(), bytes);
    assert_eq!(
        std::fs::read(dir.join("files/merged.ts")).unwrap(),
        hls_bytes
    );
    assert_eq!(std::fs::read(dir.join("files/last.bin")).unwrap(), bytes);
    engine.shutdown().await;
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn queue_pause_immediate_restart_retains_fifo_without_duplicate_workers() {
    let dir = temp_dir("queue-pause-restart");
    let hls_bytes = hls_source(&dir.join("hls"));
    let source = dir.join("source.bin");
    let bytes = generate_test_bytes(64 * 1024);
    std::fs::write(&source, &bytes).unwrap();
    let gate = Gate::new_closed();
    let hls_server = HlsServer::start_gated(dir.join("hls"), gate.clone());
    let http_server = TestServer::start(&source);
    let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
    engine.configure_queue(1, 2).await.unwrap();
    let first = engine
        .add(NewDownload {
            url: hls_server.url.clone(),
            folder: dir.join("files"),
            name: Some("merged.ts".into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Hls,
            start: true,
        })
        .await
        .unwrap();
    let second = add(&engine, &http_server.url, &dir.join("files"), "next.bin").await;
    until(|| {
        hls_server.request_count("seg-0.ts") == 1 && hls_server.request_count("seg-1.ts") == 1
    })
    .await;
    for requests in 2..=4 {
        engine.pause_queue().await;
        engine.start_queue().await.unwrap();
        until(|| {
            hls_server.request_count("seg-0.ts") == requests
                && hls_server.request_count("seg-1.ts") == requests
        })
        .await;
        assert_eq!(engine.queue().await.active, vec![first]);
        assert_eq!(engine.queue().await.settings.order, vec![first, second]);
        assert_eq!(http_server.request_count(), 0);
    }
    gate.open();
    idle(&engine).await;
    assert_eq!(
        std::fs::read(dir.join("files/merged.ts")).unwrap(),
        hls_bytes
    );
    assert_eq!(std::fs::read(dir.join("files/next.bin")).unwrap(), bytes);
    engine.shutdown().await;
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn http_retry_keeps_admitted_connections_and_next_job_uses_new_default() {
    let dir = temp_dir("queue-frozen-retry");
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("source.bin");
    let bytes = generate_test_bytes(512 * 1024);
    std::fs::write(&source, &bytes).unwrap();
    let retry_gate = Gate::new_closed();
    let body_gate = Gate::new_closed();
    let next_gate = Gate::new_closed();
    let probes = Arc::new(AtomicUsize::new(0));
    let retry_server = TestServer::start_gated_with_mode(
        &source,
        Mode::RetryProbe {
            gate: retry_gate.clone(),
            probes: probes.clone(),
        },
        body_gate.clone(),
    );
    let next_server = TestServer::start_gated(&source, next_gate.clone());
    let engine = DownloadEngine::new(
        &dir,
        EngineConfig {
            min_part_size: 32 * 1024,
            max_retries: 1,
            part_max_tries: 1,
            job_retry_delay: Duration::from_millis(10),
            ..EngineConfig::default()
        },
    )
    .unwrap();
    engine.configure_queue(1, 2).await.unwrap();
    let first = add(&engine, &retry_server.url, &dir.join("files"), "retry.bin").await;
    let second = add(&engine, &next_server.url, &dir.join("files"), "next.bin").await;
    until(|| probes.load(Ordering::SeqCst) == 2).await;
    let failed_requests = retry_server.part_request_count();
    assert!(failed_requests > 0);
    assert_eq!(engine.queue().await.active, vec![first]);
    engine.configure_queue(1, 1).await.unwrap();
    retry_gate.open();
    // Both retry transfers must start before either gated body can finish.
    until(|| retry_server.part_request_count() == failed_requests + 2).await;
    assert_eq!(next_server.request_count(), 0);
    body_gate.open();
    until(|| next_server.part_request_count() == 1).await;
    assert_eq!(engine.queue().await.active, vec![second]);
    assert_eq!(engine.db().load_parts(second).unwrap().unwrap().len(), 1);
    next_gate.open();
    idle(&engine).await;
    assert_eq!(std::fs::read(dir.join("files/retry.bin")).unwrap(), bytes);
    assert_eq!(std::fs::read(dir.join("files/next.bin")).unwrap(), bytes);
    engine.shutdown().await;
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn failed_removal_keeps_item_metadata_and_output_until_storage_is_repaired() {
    let dir = temp_dir("queue-remove-storage");
    let engine = DownloadEngine::new(&dir, EngineConfig::default()).unwrap();
    engine.pause_queue().await;
    let id = add(&engine, "http://127.0.0.1:1/a", &dir.join("files"), "a.bin").await;
    let output = dir.join("files/a.bin");
    std::fs::write(&output, b"keep my output").unwrap();
    let blocker = dir.join("segments").join(format!("{id}.json"));
    std::fs::create_dir(&blocker).unwrap();
    assert!(engine.remove(id, true).await.is_err());
    let memory_survived = engine.item(id).await.is_some();
    let disk_survived = engine.db().load_item(id).unwrap().is_some();
    assert_eq!(std::fs::read(&output).unwrap(), b"keep my output");
    std::fs::remove_dir(blocker).unwrap();
    engine.remove(id, true).await.unwrap();
    assert!(!output.exists());
    engine.shutdown().await;
    std::fs::remove_dir_all(dir).unwrap();
    assert!(
        memory_survived && disk_survived,
        "failed removal must preserve metadata in memory AND on disk"
    );
}
