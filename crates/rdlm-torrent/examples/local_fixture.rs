//! Loopback-only transfer peers for native GUI QA. No public trackers or discovery.
use anyhow::{bail, Context, Result};
use librqbit::{create_torrent, spawn_utils::BlockingSpawner, AddTorrent, AddTorrentOptions,
    CreateTorrentOptions, ListenerOptions, Session, SessionOptions};
use std::{io::Write, path::Path, sync::Arc, time::Duration};

#[tokio::main]
async fn main() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::args_os().nth(1).context("Missing QA root")?);
    let probe = std::env::args_os().any(|arg| arg == "--upload-probe");
    let multifile = std::env::args_os().any(|arg| arg == "--multifile");
    if probe && multifile { bail!("Upload probe supports the single-file fixture only"); }
    if probe { return upload_probe(&root).await; }
    seed(&root, multifile).await
}

async fn listening_session(folder: &Path) -> Result<Arc<Session>> {
    Ok(Session::new_with_opts(folder.to_owned(), SessionOptions {
        dht: None, disable_local_service_discovery: true, disable_trackers: true,
        listen: Some(ListenerOptions { listen_addr: "127.0.0.1:0".parse()?, ..Default::default() }),
        ..Default::default()
    }).await?)
}

fn publish_new(path: &Path, value: &serde_json::Value) -> Result<()> {
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(&serde_json::to_vec(value)?)?;
    file.sync_all()?;
    Ok(())
}

async fn seed(root: &Path, multifile: bool) -> Result<()> {
    let seed = root.join("seed");
    std::fs::create_dir(&seed)?;
    std::fs::write(seed.join("fixture.bin"), vec![0x5a; 256 * 1024])?;
    if multifile {
        std::fs::create_dir(seed.join("nested"))?;
        std::fs::write(seed.join("nested/skip.bin"), vec![0x42; 98307])?;
        std::fs::write(seed.join("nested/wanted.bin"), vec![0x53; 196613])?;
    }
    let bytes = create_torrent(&seed, CreateTorrentOptions {
        piece_length: Some(16 * 1024), ..Default::default()
    }, &BlockingSpawner::new(1)).await?.as_bytes()?.to_vec();
    std::fs::write(root.join("fixture.torrent"), &bytes)?;
    let inspector = rdlm_torrent::TorrentBackend::open(seed.clone(), true).await?;
    let metadata = inspector.inspect(bytes.clone()).await;
    inspector.stop().await;
    let info_hash = metadata?.info_hash.as_string();
    let session = listening_session(&seed).await?;
    let result = async {
        let handle = session.add_torrent(AddTorrent::from_bytes(bytes), Some(AddTorrentOptions {
            output_folder: Some(seed.to_str().context("Invalid QA path")?.into()), overwrite: true,
            ratelimits: librqbit::limits::LimitsConfig {
                upload_bps: std::num::NonZeroU32::new(65536), ..Default::default()
            }, ..Default::default()
        })).await?.into_handle().context("Seeder absent")?;
        tokio::time::timeout(std::time::Duration::from_secs(15), handle.wait_until_completed()).await??;
        publish_new(&root.join("seeder.json"), &serde_json::json!({
            "peer": session.listen_addr().context("Listener absent")?.to_string(),
            "info_hash": info_hash,
        }))?;
        // Bounded even if the QA runner crashes or forgets cleanup.
        let _ = tokio::time::timeout(Duration::from_secs(180), async {
            while !root.join("seeder-stop").exists() {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }).await;
        Ok(())
    }.await;
    session.stop().await;
    result
}

async fn upload_probe(root: &Path) -> Result<()> {
    let folder = root.join("probe-payload");
    std::fs::create_dir(&folder)?;
    let expected = std::fs::read(root.join("seed/fixture.bin"))?;
    if expected != vec![0x5a; 256 * 1024] { bail!("Unexpected single-file QA payload"); }
    let bytes = std::fs::read(root.join("fixture.torrent"))?;
    let session = listening_session(&folder).await?;
    let result = tokio::time::timeout(Duration::from_secs(180), async {
        let handle = session.add_torrent(AddTorrent::from_bytes(bytes), Some(AddTorrentOptions {
            output_folder: Some(folder.to_str().context("Invalid QA path")?.into()),
            overwrite: false, ..Default::default()
        })).await?.into_handle().context("Upload receiver absent")?;
        handle.wait_until_initialized().await?;
        publish_new(&root.join("probe.json"), &serde_json::json!({
            "peer": session.listen_addr().context("Listener absent")?.to_string()
        }))?;
        let mut samples = std::fs::OpenOptions::new().write(true).create_new(true)
            .open(root.join("probe-stats.jsonl"))?;
        let began = tokio::time::Instant::now();
        let mut completed = false;
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        loop {
            tick.tick().await;
            let stats = handle.stats();
            if let Some(error) = &stats.error { bail!("Upload receiver failed: {error}"); }
            let snapshot = serde_json::json!({
                "elapsed_seconds": began.elapsed().as_secs_f64(),
                "progress_bytes": stats.progress_bytes, "total_bytes": stats.total_bytes,
                "fetched_bytes": stats.live.as_ref().map_or(0, |live| live.snapshot.fetched_bytes),
                "live_peers": stats.live.as_ref().map_or(0, |live| live.snapshot.peer_stats.live),
                "finished": stats.finished
            });
            serde_json::to_writer(&mut samples, &snapshot)?;
            samples.write_all(b"\n")?;
            samples.flush()?;
            if stats.finished && !completed {
                if std::fs::read(folder.join("fixture.bin"))? != expected {
                    bail!("Upload receiver bytes do not match the seed fixture");
                }
                publish_new(&root.join("probe-result.json"), &serde_json::json!({
                    "verified": true, "stats": snapshot
                }))?;
                completed = true;
            }
            if root.join("probe-stop").exists() { break; }
        }
        Ok(())
    }).await;
    session.stop().await;
    result.context("Upload probe exceeded its 180-second lifetime")?
}
