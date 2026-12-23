//! End-to-end HLS tests against a local playlist/segment server.

mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rdlm_core::{DownloadEngine, DownloadKind, DownloadStatus, EngineConfig, NewDownload};
use support::{ts_bytes, temp_dir, HlsServer};

fn test_config(max_retries: u32) -> EngineConfig {
    EngineConfig {
        default_threads: 4,
        max_retries,
        part_max_tries: 2,
        part_try_delay: Duration::from_millis(20),
        job_retry_delay: Duration::from_millis(30),
        ..EngineConfig::default()
    }
}

/// Writes `<dir>/playlist.m3u8` for the given segment names/durations.
fn write_playlist(dir: &Path, segments: &[(&str, f64)]) {
    let mut text = String::from(
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:10\n#EXT-X-MEDIA-SEQUENCE:0\n",
    );
    for (name, duration) in segments {
        text.push_str(&format!("#EXTINF:{duration},\n{name}\n"));
    }
    text.push_str("#EXT-X-ENDLIST\n");
    std::fs::write(dir.join("playlist.m3u8"), text).unwrap();
}

fn hls_item(url: String, folder: PathBuf, name: &str, start: bool) -> NewDownload {
    NewDownload {
        url,
        folder,
        name: Some(name.to_owned()),
        headers: BTreeMap::new(),
        kind: DownloadKind::Hls,
        start,
    }
}

async fn cleanup(engine: &DownloadEngine, id: u64, db_dir: PathBuf, src_dir: PathBuf) {
    let _ = engine.remove(id, true).await;
    let _ = std::fs::remove_dir_all(db_dir);
    let _ = std::fs::remove_dir_all(src_dir);
}

#[tokio::test]
async fn hls_restart_assembles_already_completed_segments() {
    let db_dir = temp_dir("hls-crash-before-merge");
    let out_dir = db_dir.join("files");
    let engine = DownloadEngine::new(&db_dir, test_config(0)).unwrap();
    let id = engine
        .add(hls_item(
            "http://127.0.0.1:1/playlist.m3u8".into(),
            out_dir.clone(),
            "recovered.ts",
            false,
        ))
        .await
        .unwrap();
    drop(engine);
    let segments_dir = db_dir.join(id.to_string());
    std::fs::create_dir_all(&segments_dir).unwrap();
    let mut segments = Vec::new();
    for (index, bytes) in [b"FIRST".as_slice(), b"SECOND".as_slice()]
        .iter()
        .enumerate()
    {
        std::fs::write(segments_dir.join(index.to_string()), bytes).unwrap();
        segments.push(rdlm_core::SegmentState {
            segment_index: index as i64,
            link: format!("http://127.0.0.1:1/{index}.ts"),
            duration: 1.0,
            completed: true,
            length: Some(bytes.len() as u64),
            current: bytes.len() as u64,
        });
    }
    std::fs::write(
        db_dir.join("segments").join(format!("{id}.json")),
        serde_json::to_vec(&segments).unwrap(),
    )
    .unwrap();
    let engine = DownloadEngine::new(&db_dir, test_config(0)).unwrap();
    engine.start(id).await.unwrap();
    engine.wait_until_idle(id).await;
    assert_eq!(
        engine.item(id).await.unwrap().status,
        DownloadStatus::Completed
    );
    assert_eq!(
        std::fs::read(out_dir.join("recovered.ts")).unwrap(),
        b"FIRSTSECOND"
    );
    engine.remove(id, true).await.unwrap();
    std::fs::remove_dir_all(db_dir).unwrap();
}

#[tokio::test]
async fn hls_download_merges_segments_in_order() {
    let src_dir = temp_dir("hls-merge-src");
    std::fs::create_dir_all(&src_dir).unwrap();

    let mut chunks = [
        ts_bytes(48 * 1024),
        ts_bytes(32 * 1024),
        ts_bytes(16 * 1024),
    ];
    let fixture = std::env::var_os("RDM_HLS_TS_FIXTURE");
    if let Some(path) = &fixture {
        let data = std::fs::read(path).unwrap();
        let n = data.len() / (3 * 188) * 188;
        chunks = [data[..n].to_vec(), data[n..2*n].to_vec(), data[2*n..].to_vec()];
    }
    for (name, chunk) in ["000.pict", "001", "002.ts"].iter().zip(&chunks) {
        std::fs::write(src_dir.join(name), chunk).unwrap();
    }
    write_playlist(
        &src_dir,
        &[("000.pict", 4.0), ("001", 4.5), ("002.ts", 3.5)],
    );
    let server = HlsServer::start(&src_dir);

    let db_dir = temp_dir("hls-merge-db");
    let out_dir = db_dir.join("files");
    let engine = DownloadEngine::new(&db_dir, test_config(0)).unwrap();

    let id = engine
        .add(hls_item(
            server.url.clone(),
            out_dir.clone(),
            "out.ts",
            true,
        ))
        .await
        .unwrap();
    engine.wait_until_idle(id).await;

    let item = engine.item(id).await.unwrap();
    assert_eq!(item.status, DownloadStatus::Completed);
    assert_eq!(item.kind, DownloadKind::Hls);

    let expected: Vec<u8> = chunks.concat();
    let written = std::fs::read(out_dir.join("out.ts")).unwrap();
    assert_eq!(written, expected, "merged segment content mismatch");
    if fixture.is_some() {
        std::fs::write("merged.ts", &written).unwrap();
    }
    assert_eq!(item.size, Some(expected.len() as u64));
    assert!((item.duration.unwrap() - 12.0).abs() < 1e-9);
    assert!(
        !db_dir.join(id.to_string()).exists(),
        "segment temp directory must be cleaned up after merging"
    );

    cleanup(&engine, id, db_dir, src_dir).await;
}

#[tokio::test]
async fn hls_rejects_html_and_truncated_packets() {
    for bad in [b"<html>denied</html>".to_vec(), ts_bytes(376)[..375].to_vec()] {
        let src = temp_dir("bad-hls-src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("bad.ts"), bad).unwrap();
        write_playlist(&src, &[("bad.ts", 1.0)]);
        let server = HlsServer::start(&src);
        let db = temp_dir("bad-hls-db");
        let out = db.join("files");
        let engine = DownloadEngine::new(&db, test_config(0)).unwrap();
        let id = engine.add(hls_item(server.url.clone(), out.clone(), "out.ts", true)).await.unwrap();
        engine.wait_until_idle(id).await;
        let item = engine.item(id).await.unwrap();
        assert_eq!(item.status, DownloadStatus::Error);
        assert!(item.last_error.unwrap().contains("MPEG-TS"));
        assert!(!out.join("out.ts").exists());
        cleanup(&engine, id, db, src).await;
    }
}

#[tokio::test]
async fn hls_lenient_content_type_is_accepted() {
    let src_dir = temp_dir("hls-lenient-src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let chunk = ts_bytes(16 * 1024);
    std::fs::write(src_dir.join("seg-0.ts"), &chunk).unwrap();
    write_playlist(&src_dir, &[("seg-0.ts", 2.0)]);
    // Non-HLS MIME type, but the body is small (<= 2 MiB), so the
    // size fallback accepts it.
    let server = HlsServer::start_with_content_type(&src_dir, Some("text/html"));

    let db_dir = temp_dir("hls-lenient-db");
    let out_dir = db_dir.join("files");
    let engine = DownloadEngine::new(&db_dir, test_config(0)).unwrap();

    let id = engine
        .add(hls_item(
            server.url.clone(),
            out_dir.clone(),
            "out.ts",
            true,
        ))
        .await
        .unwrap();
    engine.wait_until_idle(id).await;

    assert_eq!(
        engine.item(id).await.unwrap().status,
        DownloadStatus::Completed
    );
    assert_eq!(std::fs::read(out_dir.join("out.ts")).unwrap(), chunk);

    cleanup(&engine, id, db_dir, src_dir).await;
}

#[tokio::test]
async fn hls_encrypted_playlist_is_unsupported() {
    let src_dir = temp_dir("hls-encrypted-src");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::write(src_dir.join("seg-0.ts"), b"payload").unwrap();
    std::fs::write(
        src_dir.join("playlist.m3u8"),
        "#EXTM3U\n\
         #EXT-X-VERSION:3\n\
         #EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n\
         #EXTINF:4,\n\
         seg-0.ts\n\
         #EXT-X-ENDLIST\n",
    )
    .unwrap();
    let server = HlsServer::start(&src_dir);

    let db_dir = temp_dir("hls-encrypted-db");
    let out_dir = db_dir.join("files");
    let engine = DownloadEngine::new(&db_dir, test_config(0)).unwrap();

    let id = engine
        .add(hls_item(
            server.url.clone(),
            out_dir.clone(),
            "out.ts",
            true,
        ))
        .await
        .unwrap();
    engine.wait_until_idle(id).await;

    assert_eq!(engine.item(id).await.unwrap().status, DownloadStatus::Error);
    assert!(!out_dir.join("out.ts").exists());
    assert!(engine
        .item(id)
        .await
        .unwrap()
        .last_error
        .unwrap()
        .contains("encrypted"));

    cleanup(&engine, id, db_dir, src_dir).await;
}

#[tokio::test]
async fn hls_resume_skips_completed_segments() {
    let src_dir = temp_dir("hls-resume-src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let first = ts_bytes(24 * 1024);
    let second = ts_bytes(24 * 1024);
    std::fs::write(src_dir.join("seg-0.ts"), &first).unwrap();
    // seg-1.ts deliberately missing: the job downloads seg-0, fails seg-1,
    // and reports Error after exhausting its retries, retaining resume state.
    write_playlist(&src_dir, &[("seg-0.ts", 3.0), ("seg-1.ts", 3.0)]);
    let server = HlsServer::start(&src_dir);

    let db_dir = temp_dir("hls-resume-db");
    let out_dir = db_dir.join("files");
    let config = || EngineConfig {
        default_threads: 1, // deterministic: seg-0 completes before seg-1 fails
        max_retries: 0,
        part_max_tries: 1,
        part_try_delay: Duration::from_millis(20),
        job_retry_delay: Duration::from_millis(30),
        ..EngineConfig::default()
    };

    let id = {
        let engine = DownloadEngine::new(&db_dir, config()).unwrap();
        let id = engine
            .add(hls_item(
                server.url.clone(),
                out_dir.clone(),
                "out.ts",
                true,
            ))
            .await
            .unwrap();
        engine.wait_until_idle(id).await;
        assert_eq!(
            engine.item(id).await.unwrap().status,
            DownloadStatus::Error,
            "missing segment must expose failure without losing progress"
        );
        id
    };

    let seg0_requests_before = server.request_count("seg-0.ts");
    assert_eq!(seg0_requests_before, 1);

    // Materialize the missing segment, then resume from a fresh engine so the
    // segment state is reloaded from disk.
    std::fs::write(src_dir.join("seg-1.ts"), &second).unwrap();

    let engine = DownloadEngine::new(&db_dir, config()).unwrap();
    assert!(engine.start(id).await.unwrap());
    engine.wait_until_idle(id).await;

    assert_eq!(
        engine.item(id).await.unwrap().status,
        DownloadStatus::Completed
    );
    let expected = [first, second].concat();
    assert_eq!(std::fs::read(out_dir.join("out.ts")).unwrap(), expected);
    assert_eq!(
        server.request_count("seg-0.ts"),
        seg0_requests_before,
        "completed segment must not be downloaded again on resume"
    );
    assert!(server.request_count("seg-1.ts") >= 2);

    cleanup(&engine, id, db_dir, src_dir).await;
}
