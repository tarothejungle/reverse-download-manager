//! End-to-end engine tests against a local HTTP test server.

mod support;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use rdm_core::{
    ConflictPolicy, DownloadEngine, DownloadKind, DownloadStatus, EngineConfig, NewDownload,
};
use support::{generate_test_bytes, temp_dir, TestServer};

fn test_config(max_retries: u32) -> EngineConfig {
    EngineConfig {
        min_part_size: 64 * 1024, // small so splitting is exercised
        default_threads: 4,
        max_retries,
        use_sparse_allocation: true,
        append_ext_to_incomplete: false,
        part_try_delay: Duration::from_millis(20),
        job_retry_delay: Duration::from_millis(30),
        ..EngineConfig::default()
    }
}

#[tokio::test]
async fn http_resume_changed_size_without_etag_restarts_cleanly() {
    let dir = temp_dir("http-size-changed");
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = generate_test_bytes(8192);
    let src = dir.join("source.bin");
    std::fs::write(&src, &bytes).unwrap();
    let server = TestServer::start_with_mode(&src, support::Mode::NoEtag);
    let engine = DownloadEngine::new(&dir, test_config(1)).unwrap();
    let id = engine
        .add(NewDownload {
            url: server.url.clone(),
            folder: dir.join("files"),
            name: Some("out.bin".into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Http,
            start: false,
        })
        .await
        .unwrap();
    drop(engine);
    seed_completed_http_state(&dir, id, 4096, None, Some(4096));
    let engine = DownloadEngine::new(&dir, test_config(1)).unwrap();
    engine.start(id).await.unwrap();
    engine.wait_until_idle(id).await;
    assert_eq!(
        engine.item(id).await.unwrap().status,
        DownloadStatus::Completed
    );
    assert_eq!(engine.item(id).await.unwrap().etag, None);
    assert_file_bytes(&dir.join("files/out.bin"), &bytes);
    cleanup_download_file(&engine, id, dir).await;
}

#[tokio::test]
async fn http_resume_shrunk_size_without_etag_restarts_cleanly() {
    check_completed_http_recovery(
        "http-size-shrunk",
        8192,
        4096,
        None,
        support::Mode::NoEtag,
        8192,
    )
    .await;
}

#[tokio::test]
async fn http_resume_changed_etag_restarts_cleanly() {
    check_completed_http_recovery(
        "http-etag-changed",
        4096,
        4096,
        Some("\"old\""),
        support::Mode::Normal,
        4096,
    )
    .await;
}

#[tokio::test]
async fn http_resume_missing_etag_does_not_reuse_old_bytes() {
    check_completed_http_recovery(
        "http-etag-missing",
        4096,
        4096,
        Some("\"old\""),
        support::Mode::NoEtag,
        4096,
    )
    .await;
}

#[tokio::test]
async fn http_recovery_redownloads_truncated_completed_output() {
    check_completed_http_recovery(
        "http-output-truncated",
        4096,
        4096,
        Some("\"rdm-test\""),
        support::Mode::Normal,
        2048,
    )
    .await;
}

#[tokio::test]
async fn http_incompatible_metadata_is_not_committed_before_reset() {
    let dir = temp_dir("http-reset-restart");
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = generate_test_bytes(8192);
    let src = dir.join("source.bin");
    std::fs::write(&src, &bytes).unwrap();
    let server = TestServer::start_with_mode(&src, support::Mode::NoEtag);
    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    let id = add_paused_http(&engine, &dir, &server.url).await;
    drop(engine);
    seed_completed_http_state(&dir, id, 4096, None, Some(4096));

    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    engine.start(id).await.unwrap();
    engine.wait_until_idle(id).await;
    let item = engine.db().load_item(id).unwrap().unwrap();
    assert_eq!(item.status, DownloadStatus::Error);
    assert!(item.last_error.is_some());
    assert_eq!(
        item.size,
        Some(4096),
        "new metadata must not bless old parts"
    );
    assert!(engine.db().load_parts(id).unwrap().unwrap().is_empty());
    drop(engine);

    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    engine.start(id).await.unwrap();
    engine.wait_until_idle(id).await;
    let item = engine.item(id).await.unwrap();
    assert_eq!(item.status, DownloadStatus::Completed);
    assert_eq!(item.last_error, None);
    assert_file_bytes(&dir.join("files/out.bin"), &bytes);
    cleanup_download_file(&engine, id, dir).await;
}

#[tokio::test]
async fn http_exhausted_part_retries_persist_error_and_allow_restart() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let dir = temp_dir("http-part-exhausted");
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = generate_test_bytes(4096);
    let src = dir.join("source.bin");
    std::fs::write(&src, &bytes).unwrap();
    let fail = Arc::new(AtomicBool::new(true));
    let server = TestServer::start_with_mode(&src, support::Mode::FailParts(fail.clone()));
    let mut cfg = test_config(1);
    cfg.part_max_tries = 2;
    let engine = DownloadEngine::new(&dir, cfg.clone()).unwrap();
    let id = add_paused_http(&engine, &dir, &server.url).await;
    engine.start(id).await.unwrap();
    engine.wait_until_idle(id).await;
    let item = engine.db().load_item(id).unwrap().unwrap();
    assert_eq!(item.status, DownloadStatus::Error);
    assert!(item.last_error.unwrap().contains("HTTP 503"));
    assert_eq!(
        server.part_request_count(),
        4,
        "two attempts in each of two job runs"
    );
    drop(engine);

    fail.store(false, Ordering::SeqCst);
    let engine = DownloadEngine::new(&dir, cfg).unwrap();
    assert_eq!(engine.item(id).await.unwrap().status, DownloadStatus::Error);
    engine.start(id).await.unwrap();
    engine.wait_until_idle(id).await;
    assert_eq!(
        engine.item(id).await.unwrap().status,
        DownloadStatus::Completed
    );
    assert_eq!(engine.item(id).await.unwrap().last_error, None);
    assert_file_bytes(&dir.join("files/out.bin"), &bytes);
    cleanup_download_file(&engine, id, dir).await;
}

#[tokio::test]
async fn http_pause_during_part_retry_remains_paused() {
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;

    let dir = temp_dir("http-pause-retry");
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("source.bin");
    std::fs::write(&src, generate_test_bytes(4096)).unwrap();
    let server = TestServer::start_with_mode(
        &src,
        support::Mode::FailParts(Arc::new(AtomicBool::new(true))),
    );
    let mut cfg = test_config(0);
    cfg.part_try_delay = Duration::from_secs(5);
    let engine = DownloadEngine::new(&dir, cfg).unwrap();
    let id = add_paused_http(&engine, &dir, &server.url).await;
    engine.start(id).await.unwrap();
    tokio::time::timeout(Duration::from_secs(3), async {
        while server.part_request_count() == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    // Ensure the response has reached the part's retry wait, not its send.
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(engine.pause(id).await);
    tokio::time::timeout(Duration::from_secs(3), engine.wait_until_idle(id))
        .await
        .unwrap();
    assert_eq!(
        engine.item(id).await.unwrap().status,
        DownloadStatus::Paused
    );
    assert_eq!(
        engine.db().load_item(id).unwrap().unwrap().status,
        DownloadStatus::Paused
    );
    cleanup_download_file(&engine, id, dir).await;
}

#[tokio::test]
async fn http_pause_before_worker_first_poll_remains_paused() {
    let dir = temp_dir("http-pause-before-poll");
    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    let id = add_paused_http(&engine, &dir, "http://127.0.0.1:1/file.bin").await;
    engine.start(id).await.unwrap();
    // On this current-thread runtime, neither uncontended API call yields.
    assert!(engine.pause(id).await);
    engine.wait_until_idle(id).await;
    assert_eq!(
        engine.item(id).await.unwrap().status,
        DownloadStatus::Paused
    );
    assert!(!dir.join("files/out.bin").exists());
    cleanup_download_file(&engine, id, dir).await;
}

#[tokio::test]
async fn http_finalize_failure_preserves_incomplete_output() {
    let dir = temp_dir("http-finalize-error");
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = generate_test_bytes(4096);
    let src = dir.join("source.bin");
    std::fs::write(&src, &bytes).unwrap();
    let server = TestServer::start(&src);
    let mut cfg = test_config(0);
    cfg.append_ext_to_incomplete = true;
    let engine = DownloadEngine::new(&dir, cfg).unwrap();
    let id = engine
        .add(NewDownload {
            url: server.url.clone(),
            folder: dir.join("files"),
            name: Some("out.bin".into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Http,
            start: false,
        })
        .await
        .unwrap();
    std::fs::create_dir_all(dir.join("files/out.bin")).unwrap();
    std::fs::write(dir.join("files/out.bin/keep.txt"), b"KEEP").unwrap();
    engine.start(id).await.unwrap();
    engine.wait_until_idle(id).await;
    let item = engine.item(id).await.unwrap();
    assert_eq!(item.status, DownloadStatus::Error);
    assert!(item.last_error.is_some());
    assert_eq!(
        std::fs::read(dir.join("files/out.rdm.bin")).unwrap(),
        bytes
    );
    assert_eq!(
        std::fs::read(dir.join("files/out.bin/keep.txt")).unwrap(),
        b"KEEP"
    );
    let transfers = server.part_request_count();
    std::fs::rename(dir.join("files/out.bin"), dir.join("blocked-destination")).unwrap();
    engine.start(id).await.unwrap();
    engine.wait_until_idle(id).await;
    let item = engine.item(id).await.unwrap();
    assert_eq!(item.status, DownloadStatus::Completed);
    assert_eq!(item.last_error, None);
    assert_file_bytes(&dir.join("files/out.bin"), &bytes);
    assert!(!dir.join("files/out.rdm.bin").exists());
    assert_eq!(
        server.part_request_count(),
        transfers,
        "finalization retry must reuse downloaded bytes"
    );
    assert_eq!(
        std::fs::read(dir.join("blocked-destination/keep.txt")).unwrap(),
        b"KEEP"
    );
    engine.remove(id, false).await.unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn http_recovery_redownloads_missing_completed_output() {
    let dir = temp_dir("http-missing-completed-output");
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = generate_test_bytes(4096);
    let src = dir.join("source.bin");
    std::fs::write(&src, &bytes).unwrap();
    let server = TestServer::start(&src);
    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    let id = engine
        .add(NewDownload {
            url: server.url.clone(),
            folder: dir.join("files"),
            name: Some("out.bin".into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Http,
            start: false,
        })
        .await
        .unwrap();
    drop(engine);
    let item_path = dir.join("list").join(format!("{id}.json"));
    let mut item: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&item_path).unwrap()).unwrap();
    item["size"] = serde_json::json!(bytes.len());
    std::fs::write(item_path, serde_json::to_vec(&item).unwrap()).unwrap();
    std::fs::write(
        dir.join("parts").join(format!("{id}.json")),
        serde_json::to_vec(&vec![rdm_core::PartState {
            id: 0,
            from: 0,
            end: Some(bytes.len() as u64 - 1),
            current: bytes.len() as u64,
            completed: true,
        }])
        .unwrap(),
    )
    .unwrap();
    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    engine.start(id).await.unwrap();
    engine.wait_until_idle(id).await;
    assert_eq!(
        engine.item(id).await.unwrap().status,
        DownloadStatus::Completed
    );
    assert_eq!(std::fs::read(dir.join("files/out.bin")).unwrap(), bytes);
    cleanup_download_file(&engine, id, dir).await;
}

#[tokio::test]
async fn http_terminal_failure_reports_error() {
    let dir = temp_dir("http-terminal-error");
    // Fixed low port that Windows does not hand out for ephemeral binds, so
    // the connection is refused deterministically even while this suite runs
    // many loopback fixtures in parallel.
    let url = "http://127.0.0.1:1/file.bin".to_string();
    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    let id = engine
        .add(NewDownload {
            url,
            folder: dir.join("files"),
            name: Some("out.bin".into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Http,
            start: true,
        })
        .await
        .unwrap();
    engine.wait_until_idle(id).await;
    let item = engine.item(id).await.unwrap();
    assert_eq!(item.status, DownloadStatus::Error);
    assert!(item.last_error.is_some());
    cleanup_download_file(&engine, id, dir).await;
}

#[tokio::test]
async fn conflict_numbering_preserves_files_and_reserves_pending_names() {
    use rdm_core::ConflictPolicy;
    let dir = temp_dir("conflict-numbered");
    let folder = dir.join("files");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("archive.zip"), b"KEEP").unwrap();
    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    let req = NewDownload {
        url: "https://example.com/archive.zip".into(),
        folder: folder.clone(),
        name: Some("archive.zip".into()),
        headers: BTreeMap::new(),
        kind: DownloadKind::Http,
        start: false,
    };
    assert!(matches!(
        engine.add(req.clone()).await,
        Err(rdm_core::AddError::FileExists(_))
    ));
    let first = engine
        .add_with_policy(req.clone(), ConflictPolicy::Numbered)
        .await
        .unwrap();
    let second = engine
        .add_with_policy(req, ConflictPolicy::Numbered)
        .await
        .unwrap();
    assert_eq!(engine.item(first).await.unwrap().name, "archive (1).zip");
    assert_eq!(engine.item(second).await.unwrap().name, "archive (2).zip");
    assert_eq!(std::fs::read(folder.join("archive.zip")).unwrap(), b"KEEP");
    engine.remove(first, false).await.unwrap();
    cleanup_download_file(&engine, second, dir).await;
}

#[tokio::test]
async fn explicit_replace_downloads_fresh_bytes() {
    use rdm_core::ConflictPolicy;
    let dir = temp_dir("conflict-replace");
    let folder = dir.join("files");
    std::fs::create_dir_all(&folder).unwrap();
    let bytes = generate_test_bytes(128 * 1024);
    let src = dir.join("source.bin");
    std::fs::write(&src, &bytes).unwrap();
    let server = TestServer::start(&src);
    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    let req = NewDownload {
        url: server.url.clone(),
        folder: folder.clone(),
        name: Some("out.bin".into()),
        headers: BTreeMap::new(),
        kind: DownloadKind::Http,
        start: false,
    };
    let old = engine.add(req.clone()).await.unwrap();
    std::fs::write(folder.join("out.bin"), b"OLD").unwrap();
    let id = engine
        .add_with_policy(NewDownload { start: true, ..req }, ConflictPolicy::Replace)
        .await
        .unwrap();
    engine.wait_until_idle(id).await;
    assert!(engine.item(old).await.is_none());
    assert_eq!(
        engine.item(id).await.unwrap().status,
        DownloadStatus::Completed
    );
    assert_eq!(std::fs::read(folder.join("out.bin")).unwrap(), bytes);
    cleanup_download_file(&engine, id, dir).await;
}

#[tokio::test]
async fn login_html_is_not_completed_as_a_file() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/file.bin", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        // Old engine probes then downloads; fixed engine rejects during probe.
        listener.set_nonblocking(true).unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < until {
            if let Ok((mut stream, _)) = listener.accept() {
                stream
                    .set_read_timeout(Some(Duration::from_secs(1)))
                    .unwrap();
                let mut request = [0; 4096];
                let _ = stream.read(&mut request);
                let body = b"<!doctype html><html><title>Google Drive: Sign-in</title></html>";
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(body);
            } else {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    });
    let dir = temp_dir("login-html");
    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    let id = engine
        .add(NewDownload {
            url,
            folder: dir.join("files"),
            name: Some("archive.zip".into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Http,
            start: true,
        })
        .await
        .unwrap();
    engine.wait_until_idle(id).await;
    assert_ne!(
        engine.item(id).await.unwrap().status,
        DownloadStatus::Completed,
        "HTML login response must not be marked as completed archive"
    );
    assert!(!dir.join("files/archive.zip").exists());
    cleanup_download_file(&engine, id, dir).await;
    server.join().unwrap();
}

#[tokio::test]
async fn session_headers_stay_in_memory_not_database() {
    let dir = temp_dir("session-private");
    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    let mut headers = BTreeMap::new();
    headers.insert("Cookie".into(), "session=TEST_SECRET_COOKIE".into());
    headers.insert("Authorization".into(), "Bearer TEST_SECRET_TOKEN".into());
    let id = engine
        .add(NewDownload {
            url: "https://example.com/file.bin".into(),
            folder: dir.join("files"),
            name: Some("file.bin".into()),
            headers,
            kind: DownloadKind::Http,
            start: false,
        })
        .await
        .unwrap();
    assert_eq!(
        engine
            .item(id)
            .await
            .unwrap()
            .headers
            .get("Cookie")
            .unwrap(),
        "session=TEST_SECRET_COOKIE"
    );
    fn check(path: &std::path::Path) {
        for entry in std::fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                check(&path);
            } else {
                let text = std::fs::read_to_string(path).unwrap_or_default();
                assert!(
                    !text.contains("TEST_SECRET"),
                    "credential persisted on disk"
                );
            }
        }
    }
    check(&dir);
    cleanup_download_file(&engine, id, dir).await;
}

#[tokio::test]
async fn authenticated_file_download_uses_session_on_probe_and_transfer() {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}/download", server.server_addr());
    let expected = generate_test_bytes(512 * 1024);
    let body = expected.clone();
    let worker = std::thread::spawn(move || {
        for _ in 0..2 {
            let request = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            let authorized = request
                .headers()
                .iter()
                .any(|h| h.field.equiv("Cookie") && h.value.as_str() == "session=valid")
                && request.headers().iter().any(|h| {
                    h.field.equiv("Referer")
                        && h.value.as_str()
                            == "https://panel.example.test:2083/cpsess123456/filemanager"
                });
            let response = if authorized {
                tiny_http::Response::from_data(body.clone()).with_header(
                    tiny_http::Header::from_bytes("Content-Type", "application/octet-stream")
                        .unwrap(),
                )
            } else {
                tiny_http::Response::from_data(b"<html>Sign in</html>".to_vec()).with_header(
                    tiny_http::Header::from_bytes("Content-Type", "text/html").unwrap(),
                )
            };
            request.respond(response).unwrap();
        }
    });
    let dir = temp_dir("session-transfer");
    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    let id = engine
        .add(NewDownload {
            url,
            folder: dir.join("files"),
            name: Some("out.bin".into()),
            headers: BTreeMap::from([
                ("Cookie".into(), "session=valid".into()),
                (
                    "Referer".into(),
                    "https://panel.example.test:2083/cpsess123456/filemanager".into(),
                ),
            ]),
            kind: DownloadKind::Http,
            start: true,
        })
        .await
        .unwrap();
    engine.wait_until_idle(id).await;
    assert_eq!(
        engine.item(id).await.unwrap().status,
        DownloadStatus::Completed
    );
    assert_eq!(std::fs::read(dir.join("files/out.bin")).unwrap(), expected);
    cleanup_download_file(&engine, id, dir).await;
    worker.join().unwrap();
}

#[tokio::test]
async fn server_content_disposition_name_is_resolved_before_creating_output() {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/cpsess123456/download?file=app.zip",
        server.server_addr()
    );
    let expected = generate_test_bytes(4096);
    let body = expected.clone();
    let worker = std::thread::spawn(move || {
        for _ in 0..16 {
            let Ok(Some(request)) = server.recv_timeout(Duration::from_secs(5)) else {
                break;
            };
            let response = tiny_http::Response::from_data(body.clone())
                .with_header(
                    tiny_http::Header::from_bytes("Content-Type", "application/zip").unwrap(),
                )
                .with_header(
                    tiny_http::Header::from_bytes(
                        "Content-Disposition",
                        "attachment; filename=download; filename*=UTF-8''laporan%20baru.zip",
                    )
                    .unwrap(),
                );
            request.respond(response).unwrap();
        }
    });

    let dir = temp_dir("server-name");
    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    let request = |name: Option<&str>| NewDownload {
        url: url.clone(),
        folder: dir.join("files"),
        name: name.map(str::to_owned),
        headers: BTreeMap::new(),
        kind: DownloadKind::Http,
        start: true,
    };

    // No caller name: the server header decides, and the file lands under it.
    let first = engine.add(request(None)).await.unwrap();
    engine.wait_until_idle(first).await;
    let item = engine.item(first).await.unwrap();
    assert_eq!(item.status, DownloadStatus::Completed);
    assert_eq!(item.name, "laporan baru.zip");
    let first_path = dir.join("files/laporan baru.zip");
    assert_eq!(std::fs::read(&first_path).unwrap(), expected);

    // Numbered policy keeps the earlier archive and adds a distinct copy.
    let second = engine
        .add_with_policy(request(None), ConflictPolicy::Numbered)
        .await
        .unwrap();
    engine.wait_until_idle(second).await;
    assert_eq!(
        engine.item(second).await.unwrap().status,
        DownloadStatus::Completed
    );
    assert_eq!(
        engine.item(second).await.unwrap().name,
        "laporan baru (1).zip"
    );
    assert_eq!(std::fs::read(&first_path).unwrap(), expected);
    assert_eq!(
        std::fs::read(dir.join("files/laporan baru (1).zip")).unwrap(),
        expected
    );

    // Reject policy must stop at the refusal instead of overwriting.
    let third = engine
        .add_with_policy(request(None), ConflictPolicy::Reject)
        .await
        .unwrap();
    engine.wait_until_idle(third).await;
    let refused = engine.item(third).await.unwrap();
    assert_eq!(refused.status, DownloadStatus::Error);
    assert!(refused
        .last_error
        .as_deref()
        .unwrap_or("")
        .contains("Nama server sudah dipakai"));
    assert_eq!(std::fs::read(&first_path).unwrap(), expected);

    // An explicit caller name is never replaced by the server value.
    let fourth = engine
        .add(request(Some("pilihan-pengguna.zip")))
        .await
        .unwrap();
    engine.wait_until_idle(fourth).await;
    assert_eq!(
        engine.item(fourth).await.unwrap().name,
        "pilihan-pengguna.zip"
    );
    assert_eq!(
        std::fs::read(dir.join("files/pilihan-pengguna.zip")).unwrap(),
        expected
    );

    // Replacement approval must apply to the final server-provided name too.
    std::fs::write(&first_path, b"old fixture contents").unwrap();
    let replacement = engine
        .add_with_policy(request(None), ConflictPolicy::Replace)
        .await
        .unwrap();
    engine.wait_until_idle(replacement).await;
    let replaced = engine.item(replacement).await.unwrap();
    assert_eq!(
        replaced.status,
        DownloadStatus::Completed,
        "{:?}",
        replaced.last_error
    );
    assert_eq!(replaced.name, "laporan baru.zip");
    assert_eq!(std::fs::read(&first_path).unwrap(), expected);
    assert!(engine.item(first).await.is_none());

    cleanup_download_file(&engine, fourth, dir).await;
    worker.join().unwrap();
}

#[tokio::test]
async fn html_rejection_reports_cookie_count_and_page_markers_without_secrets() {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/cpsess123456/download?file=app.zip",
        server.server_addr()
    );
    let worker = std::thread::spawn(move || {
        let Ok(Some(request)) = server.recv_timeout(Duration::from_secs(5)) else {
            return;
        };
        let response = tiny_http::Response::from_string(
            "<html><head><title>cPanel Login</title></head><body>cpsession missing</body></html>",
        )
        .with_header(tiny_http::Header::from_bytes("Content-Type", "text/html").unwrap());
        let _ = request.respond(response);
    });

    let dir = temp_dir("html-detail");
    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    let id = engine
        .add(NewDownload {
            url,
            folder: dir.join("files"),
            name: Some("out.zip".into()),
            headers: BTreeMap::from([("Cookie".into(), "alpha=1; beta=2".into())]),
            kind: DownloadKind::Http,
            start: true,
        })
        .await
        .unwrap();
    engine.wait_until_idle(id).await;
    let item = engine.item(id).await.unwrap();
    assert_eq!(item.status, DownloadStatus::Error);
    let error = item.last_error.unwrap_or_default();
    assert!(error.contains("cookie terkirim: 2"), "{error}");
    assert!(error.contains("halaman login cPanel"), "{error}");
    assert!(
        !error.contains("alpha=1"),
        "cookie values must stay secret: {error}"
    );
    assert!(
        !error.contains("cpsession missing"),
        "body text must not be copied: {error}"
    );
    assert!(!std::fs::read_dir(dir.join("files"))
        .map(|entries| entries.count() > 0)
        .unwrap_or(false));
    cleanup_download_file(&engine, id, dir).await;
    worker.join().unwrap();
}

async fn cleanup_download_file(engine: &DownloadEngine, id: u64, dir: PathBuf) {
    let _ = engine.remove(id, true).await;
    let _ = std::fs::remove_dir_all(dir);
}

async fn add_paused_http(engine: &DownloadEngine, dir: &std::path::Path, url: &str) -> u64 {
    engine
        .add(NewDownload {
            url: url.into(),
            folder: dir.join("files"),
            name: Some("out.bin".into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Http,
            start: false,
        })
        .await
        .unwrap()
}

fn seed_completed_http_state(
    dir: &std::path::Path,
    id: u64,
    size: u64,
    etag: Option<&str>,
    output_len: Option<usize>,
) {
    let path = dir.join("list").join(format!("{id}.json"));
    let mut item: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    item["size"] = serde_json::json!(size);
    item["etag"] = serde_json::json!(etag);
    std::fs::write(path, serde_json::to_vec(&item).unwrap()).unwrap();
    let parts = vec![rdm_core::PartState {
        id: 0,
        from: 0,
        end: Some(size - 1),
        current: size,
        completed: true,
    }];
    std::fs::write(
        dir.join("parts").join(format!("{id}.json")),
        serde_json::to_vec(&parts).unwrap(),
    )
    .unwrap();
    if let Some(len) = output_len {
        std::fs::create_dir_all(dir.join("files")).unwrap();
        std::fs::write(dir.join("files/out.bin"), vec![0xff; len]).unwrap();
    }
}

async fn check_completed_http_recovery(
    label: &str,
    old_size: u32,
    new_size: u32,
    etag: Option<&str>,
    mode: support::Mode,
    output_len: usize,
) {
    let dir = temp_dir(label);
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = generate_test_bytes(new_size);
    let src = dir.join("source.bin");
    std::fs::write(&src, &bytes).unwrap();
    let server = TestServer::start_with_mode(&src, mode);
    let engine = DownloadEngine::new(&dir, test_config(1)).unwrap();
    let id = add_paused_http(&engine, &dir, &server.url).await;
    drop(engine);
    seed_completed_http_state(&dir, id, old_size.into(), etag, Some(output_len));
    let engine = DownloadEngine::new(&dir, test_config(1)).unwrap();
    engine.start(id).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), engine.wait_until_idle(id))
        .await
        .unwrap();
    assert_eq!(
        engine.item(id).await.unwrap().status,
        DownloadStatus::Completed
    );
    assert_file_bytes(&dir.join("files/out.bin"), &bytes);
    assert!(
        server.part_request_count() > 0,
        "invalid saved progress must trigger a transfer"
    );
    cleanup_download_file(&engine, id, dir).await;
}

fn assert_file_bytes(path: &std::path::Path, expected: &[u8]) {
    let actual = std::fs::read(path).unwrap();
    assert_eq!(actual.len(), expected.len(), "output length mismatch");
    assert!(
        actual == expected,
        "output bytes differ at offset {:?}",
        actual.iter().zip(expected).position(|(a, b)| a != b)
    );
}

#[tokio::test]
async fn multipart_download_completes_with_correct_content() {
    let size = 1024u32 * 1024; // 1 MiB, well above min part size
    let data = generate_test_bytes(size);

    let src_dir = temp_dir("multipart-src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source_file = src_dir.join("source.bin");
    std::fs::write(&source_file, &data).unwrap();

    let server = TestServer::start(&source_file);
    let db_dir = temp_dir("multipart-db");
    let out_dir = db_dir.join("files");
    let engine = DownloadEngine::new(&db_dir, test_config(0)).unwrap();

    let id = engine
        .add(NewDownload {
            url: server.url.clone(),
            folder: out_dir.clone(),
            name: Some("out.bin".into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Http,
            start: true,
        })
        .await
        .unwrap();

    engine.wait_until_idle(id).await;
    let item = engine.item(id).await.unwrap();
    assert!(
        matches!(item.status, DownloadStatus::Completed),
        "status {:?} — engine event listeners can inspect failures here",
        item.status
    );

    let written = std::fs::read(out_dir.join("out.bin")).unwrap();
    assert_eq!(written.len(), size as usize);
    assert_eq!(written, data, "multipart content mismatch");
    assert!(
        engine.db().load_parts(id).unwrap().unwrap().len() > 1,
        "a multipart test must prove that more than one part transferred"
    );
    assert_eq!(engine.progress(id).unwrap().downloaded, size as u64);

    cleanup_download_file(&engine, id, db_dir).await;
    let _ = std::fs::remove_dir_all(src_dir);
}

#[tokio::test]
async fn falls_back_when_server_ignores_ranges() {
    check_plain_download(support::Mode::NoRange, 2).await;
}

#[tokio::test]
async fn failed_plain_probe_reports_stage_without_signed_url() {
    let dir = temp_dir("probe-privacy");
    let server = TestServer::start_with_mode(dir.join("unused"), support::Mode::DropAll);
    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    let id = engine.add(NewDownload {
        url: format!("{}?token=PRIVATE", server.url),
        folder: dir.join("files"), name: Some("out.bin".into()),
        headers: BTreeMap::new(), kind: DownloadKind::Http, start: true,
    }).await.unwrap();
    engine.wait_until_idle(id).await;
    let item = engine.item(id).await.unwrap();
    assert_eq!(item.status, DownloadStatus::Error);
    assert_eq!(server.request_count(), 2);
    let reason = item.last_error.unwrap();
    assert!(reason.starts_with("Pemeriksaan file gagal:"));
    assert!(!reason.contains("PRIVATE") && !reason.contains("127.0.0.1"));
    assert!(!dir.join("files/out.bin").exists());
    cleanup_download_file(&engine, id, dir).await;
}

#[tokio::test]
async fn falls_back_when_server_drops_or_rejects_ranges() {
    check_plain_download(support::Mode::DropRange, 3).await;
    check_plain_download(support::Mode::RejectRange, 3).await;
}

async fn check_plain_download(mode: support::Mode, requests: usize) {
    let size = 512u32 * 1024;
    let data = generate_test_bytes(size);

    let src_dir = temp_dir("norange-src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source_file = src_dir.join("source.bin");
    std::fs::write(&source_file, &data).unwrap();

    let server = TestServer::start_with_mode(&source_file, mode);
    let db_dir = temp_dir("norange-db");
    let out_dir = db_dir.join("files");
    let engine = DownloadEngine::new(&db_dir, test_config(0)).unwrap();

    let id = engine
        .add(NewDownload {
            url: server.url.clone(),
            folder: out_dir.clone(),
            name: Some("out.bin".into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Http,
            start: true,
        })
        .await
        .unwrap();

    engine.wait_until_idle(id).await;
    let item = engine.item(id).await.unwrap();
    assert!(
        matches!(item.status, DownloadStatus::Completed),
        "expected completion via plain 200 fallback, got {:?}",
        item.status
    );
    assert_eq!(server.request_count(), requests);
    assert_eq!(item.size, Some(data.len() as u64));

    assert_eq!(std::fs::read(out_dir.join("out.bin")).unwrap(), data);

    cleanup_download_file(&engine, id, db_dir).await;
    let _ = std::fs::remove_dir_all(src_dir);
}

#[tokio::test]
async fn part_level_retries_recover_from_dropped_connection() {
    let size = 256u32 * 1024;
    let data = generate_test_bytes(size);

    let src_dir = temp_dir("failfirst-src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source_file = src_dir.join("source.bin");
    std::fs::write(&source_file, &data).unwrap();

    // First request gets 206 headers but no body; part retries must recover.
    let server = TestServer::start_with_mode(&source_file, support::Mode::FailFirst);
    let db_dir = temp_dir("failfirst-db");
    let out_dir = db_dir.join("files");
    let engine = DownloadEngine::new(&db_dir, test_config(0)).unwrap();

    let id = engine
        .add(NewDownload {
            url: server.url.clone(),
            folder: out_dir.clone(),
            name: Some("out.bin".into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Http,
            start: true,
        })
        .await
        .unwrap();

    engine.wait_until_idle(id).await;
    let item = engine.item(id).await.unwrap();
    assert!(
        matches!(item.status, DownloadStatus::Completed),
        "part-level retry recovery failed: {:?}",
        item.status
    );

    assert_eq!(std::fs::read(out_dir.join("out.bin")).unwrap(), data);

    cleanup_download_file(&engine, id, db_dir).await;
    let _ = std::fs::remove_dir_all(src_dir);
}

#[tokio::test]
async fn pause_then_resume_completes_correctly() {
    let size = 2048u32 * 1024; // 2 MiB so resuming has time window
    let data = generate_test_bytes(size);

    let src_dir = temp_dir("pause-src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source_file = src_dir.join("source.bin");
    std::fs::write(&source_file, &data).unwrap();

    let gate = support::Gate::new_closed();
    let server = support::TestServer::start_gated(&source_file, gate.clone());
    let db_dir = temp_dir("pause-db");
    let out_dir = db_dir.join("files");
    let engine = DownloadEngine::new(&db_dir, test_config(0)).unwrap();

    let id = engine
        .add(NewDownload {
            url: server.url.clone(),
            folder: out_dir.clone(),
            name: Some("out.bin".into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Http,
            start: true,
        })
        .await
        .unwrap();

    // The gated server sends exactly one body chunk, then blocks. Wait for
    // that progress to become visible, then pause mid-transfer.
    let mut saw_progress = false;
    for _ in 0..500 {
        if engine.progress(id).map(|p| p.downloaded).unwrap_or(0) > 0 {
            saw_progress = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(saw_progress, "download made no progress before pause");

    engine.pause(id).await;
    engine.wait_until_idle(id).await;
    let item = engine.item(id).await.unwrap();
    assert!(
        matches!(item.status, DownloadStatus::Paused),
        "pause should end in Paused, got {:?}",
        item.status
    );
    assert_ne!(
        engine.progress(id).map(|p| p.downloaded),
        Some(0),
        "paused download should have progressed"
    );

    // Release the blocked transfer and resume.
    gate.open();
    let resumed = engine.start(id).await.unwrap();
    assert!(resumed, "resume must restart a paused download");
    engine.wait_until_idle(id).await;

    let item = engine.item(id).await.unwrap();
    assert!(
        matches!(item.status, DownloadStatus::Completed),
        "resume+finish failed: {:?}",
        item.status
    );

    assert_eq!(std::fs::read(out_dir.join("out.bin")).unwrap(), data);

    cleanup_download_file(&engine, id, db_dir).await;
    let _ = std::fs::remove_dir_all(src_dir);
}

#[tokio::test]
async fn persisted_state_survives_engine_restart() {
    let size = 256u32 * 1024;
    let data = generate_test_bytes(size);

    let src_dir = temp_dir("restart-src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source_file = src_dir.join("source.bin");
    std::fs::write(&source_file, &data).unwrap();

    let server = TestServer::start(&source_file);
    let db_dir = temp_dir("restart-db");
    let out_dir = db_dir.join("files");
    let engine = DownloadEngine::new(&db_dir, test_config(0)).unwrap();

    let url = server.url.clone();
    let id = engine
        .add(NewDownload {
            url,
            folder: out_dir.clone(),
            name: Some("out.bin".into()),
            headers: BTreeMap::new(),
            kind: DownloadKind::Http,
            start: false,
        })
        .await
        .unwrap();

    // A brand-new engine instance must see the persisted Paused item.
    let engine2 = DownloadEngine::new(&db_dir, test_config(0)).unwrap();
    let items = engine2.items().await;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, id);
    assert!(matches!(items[0].status, DownloadStatus::Paused));

    let ok = engine2.start(id).await.unwrap();
    assert!(ok);
    engine2.wait_until_idle(id).await;
    let item = engine2.item(id).await.unwrap();
    assert!(matches!(item.status, DownloadStatus::Completed));
    assert_eq!(std::fs::read(out_dir.join("out.bin")).unwrap(), data);

    cleanup_download_file(&engine2, id, db_dir).await;
    let _ = std::fs::remove_dir_all(src_dir);
}

/// Runs a 4-connection download whose first part crawls; returns the number of
/// part requests the server saw.
async fn download_with_slow_first_part(name: &str, refuse_after: usize) -> usize {
    let dir = temp_dir(name);
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = generate_test_bytes(4 * 1024 * 1024);
    let src = dir.join("source.bin");
    std::fs::write(&src, &bytes).unwrap();
    let mode = support::Mode::SlowFirstPart { refuse_after };
    let server = TestServer::start_with_mode(&src, mode);
    let engine = DownloadEngine::new(&dir, test_config(0)).unwrap();
    let id = add_paused_http(&engine, &dir, &server.url).await;
    engine.start(id).await.unwrap();
    engine.wait_until_idle(id).await;
    let item = engine.item(id).await.unwrap();
    assert_eq!(item.status, DownloadStatus::Completed, "{:?}", item.last_error);
    assert_file_bytes(&dir.join("files/out.bin"), &bytes);
    // Every byte belongs to exactly one part, also after ranges changed hands.
    let mut parts = engine.db().load_parts(id).unwrap().unwrap();
    parts.sort_by_key(|p| p.from);
    let mut next = 0;
    for part in &parts {
        assert_eq!(part.from, next);
        next = part.end.unwrap() + 1;
        assert!(part.completed && part.current == next);
    }
    assert_eq!(next, bytes.len() as u64);
    let requests = server.part_request_count();
    cleanup_download_file(&engine, id, dir).await;
    requests
}

#[tokio::test]
async fn free_connections_take_over_a_slow_part() {
    let requests = download_with_slow_first_part("slow-part", usize::MAX).await;
    assert!(requests > 4, "no helper joined: {requests}");
}

#[tokio::test]
async fn refused_helper_does_not_hurt_the_download() {
    let requests = download_with_slow_first_part("slow-refused", 4).await;
    assert_eq!(requests, 5, "one refusal must stop further helpers");
}
