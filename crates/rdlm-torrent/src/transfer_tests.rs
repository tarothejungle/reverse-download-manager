use super::*;
use librqbit::{create_torrent, spawn_utils::BlockingSpawner, CreateTorrentOptions, ListenerOptions};
use std::num::NonZeroU32;

async fn fixture() -> Result<(tempfile::TempDir, Vec<u8>)> {
    let folder = tempfile::tempdir()?;
    std::fs::write(folder.path().join("fixture.bin"), vec![0x5a; 256 * 1024])?;
    let bytes = create_torrent(folder.path(), CreateTorrentOptions {
        piece_length: Some(16 * 1024), ..Default::default()
    }, &BlockingSpawner::new(1)).await?.as_bytes()?.to_vec();
    Ok((folder, bytes))
}

async fn listening_session(folder: &std::path::Path) -> Result<Arc<Session>> {
    Ok(Session::new_with_opts(folder.to_owned(), SessionOptions {
        dht: None, disable_trackers: true, disable_local_service_discovery: true,
        listen: Some(ListenerOptions { listen_addr: "127.0.0.1:0".parse()?, ..Default::default() }),
        ..Default::default()
    }).await?)
}

async fn wait_for_disconnect(handle: &ManagedTorrentHandle) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(5), async {
        while handle.stats().live.is_some_and(|live| live.snapshot.peer_stats.live > 0) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }).await?;
    tokio::time::sleep(Duration::from_millis(400)).await;
    Ok(())
}

#[tokio::test]
async fn subprocess_interrupted_multifile_transfer() -> Result<()> {
    let Some(root) = std::env::var_os("RDLM_TORRENT_KILL_FIXTURE") else { return Ok(()); };
    let root = PathBuf::from(root);
    let bytes = std::fs::read(root.join("fixture.torrent"))?;
    let peer = std::env::var("RDLM_TORRENT_TEST_PEER")?.parse()?;
    let folder = root.join("payload");
    let backend = TorrentBackend::open(folder.clone(), true).await?;
    let result: Result<()> = async {
        let metadata = backend.inspect(bytes.clone()).await?;
        let selected = metadata.info.iter_file_details().enumerate().filter_map(|(index, file)| {
            let name = file.filename.iter_components().map(|part| part.to_string()).collect::<Vec<_>>().join("/");
            (!name.ends_with("skip.bin")).then_some(index)
        }).collect::<Vec<_>>();
        let policy = TransferPolicy { download_bps: NonZeroU32::new(32768), ..Default::default() };
        let handle = backend.add_configured(bytes, folder.clone(), selected, Some(vec![peer]), policy).await?;
        let checkpoint = backend.capture_checkpoint(&handle).await?;
        assert_eq!(checkpoint.version, 2);
        checkpoint.save_new(&root.join("initial.json"))?;
        backend.start(&handle).await?;
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let stats = handle.stats();
                assert!(!stats.finished, "Fixture must be killed before completion");
                if stats.progress_bytes > 0 {
                    assert!(stats.progress_bytes < stats.total_bytes);
                    assert!(stats.live.is_some());
                    assert!(!folder.join("nested/skip.bin").exists());
                    let mut signal = std::fs::OpenOptions::new().write(true).create_new(true)
                        .open(root.join("partial.json"))?;
                    use std::io::Write;
                    signal.write_all(&serde_json::to_vec(&serde_json::json!({
                        "progress": stats.progress_bytes, "total": stats.total_bytes
                    }))?)?;
                    signal.sync_all()?;
                    return Ok::<_, anyhow::Error>(());
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await??;
        std::future::pending::<()>().await;
        Ok(())
    }.await;
    backend.stop().await;
    result
}

#[tokio::test]
async fn killed_partial_multifile_transfer_restores_cache_in_a_new_process() -> Result<()> {
    let root = tempfile::tempdir()?;
    let seed = root.path().join("seed");
    std::fs::create_dir(&seed)?;
    std::fs::create_dir(seed.join("nested"))?;
    for (name, value, length) in [("first.bin", 0x31, 12345), ("nested/skip.bin", 0x42, 98307),
        ("nested/wanted.bin", 0x53, 196613)] {
        std::fs::write(seed.join(name), vec![value; length])?;
    }
    let folder = root.path().join("payload");
    std::fs::create_dir(&folder)?;
    let bytes = create_torrent(&seed, CreateTorrentOptions {
        piece_length: Some(16 * 1024), ..Default::default()
    }, &BlockingSpawner::new(1)).await?.as_bytes()?.to_vec();
    std::fs::write(root.path().join("fixture.torrent"), &bytes)?;
    let server = listening_session(&seed).await?;
    let result: Result<()> = async {
        let source = server.add_torrent(AddTorrent::from_bytes(bytes), Some(AddTorrentOptions {
            overwrite: true, output_folder: Some(seed.to_str().context("Invalid seed path")?.into()),
            ..Default::default()
        })).await?.into_handle().context("Seeder absent")?;
        tokio::time::timeout(Duration::from_secs(10), source.wait_until_completed()).await??;
        let peer = server.listen_addr().context("Listener absent")?.to_string();
        let stdout = std::fs::File::create(root.path().join("child.stdout"))?;
        let stderr = std::fs::File::create(root.path().join("child.stderr"))?;
        let mut child = tokio::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "transfer_tests::subprocess_interrupted_multifile_transfer", "--nocapture"])
            .env("RDLM_TORRENT_KILL_FIXTURE", root.path())
            .env("RDLM_TORRENT_TEST_PEER", &peer)
            .stdout(stdout).stderr(stderr).kill_on_drop(true).spawn()?;
        let partial = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                if let Ok(bytes) = std::fs::read(root.path().join("partial.json")) {
                    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) { break Ok(value); }
                }
                if let Some(status) = child.try_wait()? {
                    bail!("Partial transfer child exited {status}: {}", std::fs::read_to_string(root.path().join("child.stderr"))?);
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await;
        child.kill().await?;
        let partial = partial??;
        let progress = partial["progress"].as_u64().context("Missing partial progress")?;
        let total = partial["total"].as_u64().context("Missing total")?;
        assert!(progress > 0 && progress < total);
        assert!(!folder.join("nested/skip.bin").exists());
        assert!(folder.join(".rdlm-piece-cache").is_dir());
        let record = root.path().join("initial.json");
        let checkpoint = resume::TorrentCheckpoint::load(&record)?;
        assert_eq!(checkpoint.version, 2);
        let receipt = serde_json::to_value(&checkpoint)?;
        for entry in receipt["receipt"]["files"].as_array().context("Missing receipt files")? {
            let path = entry["path"].as_str().context("Missing receipt path")?;
            assert_eq!(std::fs::metadata(folder.join(path))?.len(), entry["length"].as_u64().unwrap(),
                "Payload size changed after initial checkpoint: {path}");
        }
        let resumed = tokio::time::timeout(Duration::from_secs(45),
            tokio::process::Command::new(std::env::current_exe()?)
                .args(["--exact", "tests::subprocess_restore_fixture", "--nocapture"])
                .env("RDLM_TORRENT_TEST_RECORD", &record)
                .env("RDLM_TORRENT_TEST_FOLDER", &folder)
                .env("RDLM_TORRENT_TEST_PEER", &peer)
                .env("RDLM_TORRENT_TEST_MULTIFILE", "1")
                .kill_on_drop(true).output()).await??;
        assert!(resumed.status.success(), "{}\n{}", String::from_utf8_lossy(&resumed.stdout),
            String::from_utf8_lossy(&resumed.stderr));
        assert_eq!(std::fs::read(folder.join("first.bin"))?, vec![0x31; 12345]);
        assert_eq!(std::fs::read(folder.join("nested/wanted.bin"))?, vec![0x53; 196613]);
        assert!(!folder.join("nested/skip.bin").exists());
        Ok(())
    }.await;
    server.stop().await;
    result
}

#[tokio::test]
async fn per_torrent_download_limit_is_measured_and_default_completion_pauses() -> Result<()> {
    let (seed, bytes) = fixture().await?;
    let folder = tempfile::tempdir()?;
    let server = listening_session(seed.path()).await?;
    let backend = TorrentBackend::open(folder.path().to_owned(), true).await?;
    let result = async {
        let source = server.add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(AddTorrentOptions {
            overwrite: true, output_folder: Some(seed.path().to_str().context("Invalid seed path")?.into()),
            ..Default::default()
        })).await?.into_handle().context("Seeder absent")?;
        tokio::time::timeout(Duration::from_secs(10), source.wait_until_completed()).await??;
        let policy = TransferPolicy { download_bps: NonZeroU32::new(32768), ..Default::default() };
        let handle = backend.add_configured(bytes, folder.path().to_owned(), vec![0],
            Some(vec![server.listen_addr().context("Listener absent")?]), policy).await?;
        let began = tokio::time::Instant::now();
        backend.start(&handle).await?;
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let stats = backend.stats(&handle)?;
                if stats.progress_bytes > 0 {
                    let peers = &stats.live.context("Transfer should still be live")?.snapshot.peer_stats;
                    assert!(peers.live > 0 && peers.seen > 0 && peers.live_seeders > 0);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Ok::<_, anyhow::Error>(())
        }).await??;
        tokio::time::timeout(Duration::from_secs(30), handle.wait_until_completed()).await??;
        let elapsed = began.elapsed();
        // The 32 KiB initial quota permits a burst, then 224 KiB needs seven seconds.
        assert!(elapsed >= Duration::from_secs(6), "Download quota bypassed: {elapsed:?}");
        assert_eq!(std::fs::read(folder.path().join("fixture.bin"))?, vec![0x5a; 256 * 1024]);
        tokio::time::timeout(Duration::from_secs(5), async {
            while !matches!(handle.stats().state, TorrentStatsState::Paused) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await?;
        assert!(backend.stats(&handle)?.live.is_none());
        let checkpoint = backend.capture_checkpoint(&handle).await?;
        assert_eq!(checkpoint.transfer_policy(), policy);
        Ok(())
    }.await;
    backend.stop().await;
    server.stop().await;
    result
}

#[tokio::test]
async fn opted_in_seeding_uploads_to_loopback_and_pause_resume_retains_totals() -> Result<()> {
    let (seed, bytes) = fixture().await?;
    let folder = tempfile::tempdir()?;
    let journal = tempfile::tempdir()?;
    let receiver = listening_session(folder.path()).await?;
    let mut backend = TorrentBackend::open(seed.path().to_owned(), true).await?;
    let result = async {
        let policy = TransferPolicy { seed_after_complete: true, upload_bps: NonZeroU32::new(32768), ..Default::default() };
        let checkpoint = backend.checkpoint(bytes.clone(), seed.path(), vec![0]).await?
            .with_transfer_policy(policy)?;
        let target = receiver.add_torrent(AddTorrent::from_bytes(bytes), Some(AddTorrentOptions {
            output_folder: Some(folder.path().to_str().context("Invalid receiver path")?.into()),
            ..Default::default()
        })).await?.into_handle().context("Receiver absent")?;
        let handle = backend.restore_with_peers_paused(checkpoint, seed.path().to_owned(),
            vec![receiver.listen_addr().context("Listener absent")?], true).await?;
        backend.set_checkpoint_directory(&handle, journal.path().to_owned())?;
        assert!(handle.stats().finished);
        assert!(backend.start(&handle).await.is_err());
        assert!(backend.start_with_seeding_consent(&handle, false).await.is_err());
        assert!(handle.stats().live.is_none());
        let mut uploaded = 0;
        let mut active = Duration::ZERO;
        let mut intervals = Vec::new();
        for generation in 1..=2 {
            let previous_progress = target.stats().progress_bytes;
            let began = tokio::time::Instant::now();
            backend.start_with_seeding_consent(&handle, true).await?;
            let live = handle.live().context("Seeding interval absent")?;
            tokio::time::timeout(Duration::from_secs(15), async {
                loop {
                    let stats = backend.stats(&handle)?;
                    if target.stats().progress_bytes > previous_progress {
                        assert!(target.stats().progress_bytes < 256 * 1024, "Upload finished before partial Pause");
                        assert!(stats.finished && stats.uploaded_bytes > uploaded);
                        assert!(stats.live.context("Opted-in seeding must remain live")?.snapshot.peer_stats.live > 0);
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                Ok::<_, anyhow::Error>(())
            }).await??;
            backend.pause(&handle).await?;
            active += began.elapsed();
            wait_for_disconnect(&target).await?;
            let interval = live.stats_snapshot().uploaded_bytes;
            intervals.push(interval);
            uploaded += interval;
            assert!(interval > 0);
            assert_eq!(backend.stats(&handle)?.uploaded_bytes, uploaded, "Pause lost or duplicated interval {generation}");
            assert!(backend.stats(&handle)?.live.is_none());
            let paused_progress = target.stats().progress_bytes;
            tokio::time::sleep(Duration::from_millis(200)).await;
            assert_eq!(target.stats().progress_bytes, paused_progress);
            for _ in 0..8 {
                assert_eq!(backend.stats(&handle)?.uploaded_bytes, uploaded);
                assert_eq!(backend.capture_checkpoint(&handle).await?.uploaded_bytes(), uploaded);
            }
            assert_eq!(backend.save_checkpoint(&handle, journal.path()).await?, generation);
            assert_eq!(journal::recover(journal.path())?.1.uploaded_bytes(), uploaded);
        }
        let checkpoint = journal::recover(journal.path())?.1;
        assert_eq!(checkpoint.transfer_policy(), policy);
        backend.stop().await;
        drop(handle);
        backend = TorrentBackend::open(seed.path().to_owned(), true).await?;
        let handle = backend.restore_with_peers_paused(checkpoint, seed.path().to_owned(),
            vec![receiver.listen_addr().context("Listener absent")?], true).await?;
        backend.set_checkpoint_directory(&handle, journal.path().to_owned())?;
        assert_eq!(backend.stats(&handle)?.uploaded_bytes, uploaded);
        assert!(backend.stats(&handle)?.live.is_none());
        assert!(backend.start_with_seeding_consent(&handle, false).await.is_err());
        let paused_progress = target.stats().progress_bytes;
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(target.stats().progress_bytes, paused_progress);
        let began = tokio::time::Instant::now();
        backend.start_with_seeding_consent(&handle, true).await?;
        let live = handle.live().context("Restored seeding interval absent")?;
        tokio::time::timeout(Duration::from_secs(30), target.wait_until_completed()).await??;
        active += began.elapsed();
        // Three Starts each permit a 32 KiB burst; the remaining 160 KiB needs five seconds.
        assert!(active >= Duration::from_secs(4), "Upload quota bypassed: {active:?}");
        assert_eq!(std::fs::read(folder.path().join("fixture.bin"))?, vec![0x5a; 256 * 1024]);
        assert!(backend.stats(&handle)?.finished && backend.stats(&handle)?.live.is_some());
        backend.pause(&handle).await?;
        wait_for_disconnect(&target).await?;
        let interval = live.stats_snapshot().uploaded_bytes;
        intervals.push(interval);
        uploaded += interval;
        assert_eq!(backend.stats(&handle)?.uploaded_bytes, uploaded, "Restore lost or duplicated upload bytes");
        backend.shutdown().await?;
        let checkpoint = journal::recover(journal.path())?.1;
        assert_eq!(checkpoint.transfer_policy(), policy);
        assert_eq!(checkpoint.uploaded_bytes(), uploaded);
        println!("loopback upload: intervals={intervals:?}, total={uploaded}, active={active:?}");
        Ok(())
    }.await;
    backend.stop().await;
    receiver.stop().await;
    result
}

#[tokio::test]
async fn download_cap_is_reapplied_after_checkpoint_restore_without_automatic_start() -> Result<()> {
    let (seed, bytes) = fixture().await?;
    let folder = tempfile::tempdir()?;
    let server = listening_session(seed.path()).await?;
    let mut backend = TorrentBackend::open(folder.path().to_owned(), true).await?;
    let result = async {
        let source = server.add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(AddTorrentOptions {
            overwrite: true, output_folder: Some(seed.path().to_str().context("Invalid seed path")?.into()),
            ..Default::default()
        })).await?.into_handle().context("Seeder absent")?;
        tokio::time::timeout(Duration::from_secs(10), source.wait_until_completed()).await??;
        let peer = server.listen_addr().context("Listener absent")?;
        let policy = TransferPolicy { download_bps: NonZeroU32::new(32768), ..Default::default() };
        let handle = backend.add_configured(bytes, folder.path().to_owned(), vec![0], Some(vec![peer]), policy).await?;
        backend.start(&handle).await?;
        tokio::time::timeout(Duration::from_secs(15), async {
            while handle.stats().progress_bytes == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await?;
        let checkpoint = backend.capture_checkpoint(&handle).await?;
        assert_eq!(checkpoint.transfer_policy(), policy);
        assert!(handle.stats().progress_bytes > 0 && !handle.stats().finished);
        backend.stop().await;
        drop(handle);
        backend = TorrentBackend::open(folder.path().to_owned(), true).await?;
        let handle = backend.restore_with_peers_paused(checkpoint, folder.path().to_owned(), vec![peer], true).await?;
        let progress = handle.stats().progress_bytes;
        let remaining = handle.stats().total_bytes - progress;
        assert!(remaining >= 128 * 1024);
        assert!(handle.stats().live.is_none());
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(handle.stats().progress_bytes, progress);
        let began = tokio::time::Instant::now();
        backend.start(&handle).await?;
        tokio::time::timeout(Duration::from_secs(30), handle.wait_until_completed()).await??;
        let elapsed = began.elapsed();
        let minimum = Duration::from_secs_f64(remaining.saturating_sub(32768) as f64 / 32768.0 - 1.0);
        assert!(elapsed >= minimum, "Restored download quota bypassed: {remaining} bytes in {elapsed:?}");
        tokio::time::timeout(Duration::from_secs(5), async {
            while !matches!(handle.stats().state, TorrentStatsState::Paused) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await?;
        assert_eq!(backend.capture_checkpoint(&handle).await?.transfer_policy(), policy);
        assert_eq!(std::fs::read(folder.path().join("fixture.bin"))?, vec![0x5a; 256 * 1024]);
        println!("loopback restored download: remaining={remaining}, elapsed={elapsed:?}, minimum={minimum:?}");
        Ok(())
    }.await;
    backend.stop().await;
    server.stop().await;
    result
}
