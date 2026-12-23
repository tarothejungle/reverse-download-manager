use super::*;
use anyhow::{Context, Result};
use librqbit::{create_torrent, spawn_utils::BlockingSpawner, AddTorrent, AddTorrentOptions,
    CreateTorrentOptions, ListenerOptions, Session, SessionOptions};
use std::{sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}}, time::{Duration, Instant}};

struct Fixture {
    root: tempfile::TempDir,
    runtime: tokio::runtime::Runtime,
    session: Arc<Session>,
    tracker: Option<std::thread::JoinHandle<()>>,
    stop: Arc<AtomicBool>,
    requests: Arc<AtomicUsize>,
    magnet: String,
    peer: String,
}

impl Fixture {
    fn new() -> Result<Self> {
        let root = tempfile::tempdir()?;
        let seed = root.path().join("seed");
        std::fs::create_dir(&seed)?;
        std::fs::create_dir(seed.join("nested"))?;
        for (name, value, length) in [("first.bin", 0x31, 12345), ("nested/skip.bin", 0x42, 98307),
            ("nested/wanted.bin", 0x53, 196613)] {
            std::fs::write(seed.join(name), vec![value; length])?;
        }
        let runtime = tokio::runtime::Runtime::new()?;
        let (session, hash) = runtime.block_on(async {
            let bytes = create_torrent(&seed, CreateTorrentOptions {
                piece_length: Some(16 * 1024), ..Default::default()
            }, &BlockingSpawner::new(1)).await?.as_bytes()?.to_vec();
            let session = Session::new_with_opts(seed.clone(), SessionOptions {
                dht: None, disable_trackers: true, disable_local_service_discovery: true,
                listen: Some(ListenerOptions { listen_addr: "127.0.0.1:0".parse()?, ..Default::default() }),
                ..Default::default()
            }).await?;
            let source = session.add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(AddTorrentOptions {
                output_folder: Some(seed.to_str().context("Invalid seed path")?.into()), overwrite: true,
                ..Default::default()
            })).await?.into_handle().context("Seeder absent")?;
            tokio::time::timeout(Duration::from_secs(10), source.wait_until_completed()).await??;
            let backend = rdlm_torrent::TorrentBackend::open(root.path().to_owned(), true).await?;
            let metadata = backend.inspect(bytes).await;
            backend.stop().await;
            Ok::<_, anyhow::Error>((session, metadata?.info_hash.as_string()))
        })?;
        let peer = session.listen_addr().context("Listener absent")?;
        let tracker = tiny_http::Server::http("127.0.0.1:0").map_err(|error| anyhow::anyhow!(error.to_string()))?;
        let port = tracker.server_addr().to_ip().context("Tracker absent")?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(AtomicUsize::new(0));
        let stopping = stop.clone();
        let received = requests.clone();
        let thread = std::thread::spawn(move || {
            while !stopping.load(Ordering::Relaxed) {
                if let Some(request) = tracker.recv_timeout(Duration::from_millis(100)).unwrap() {
                    assert!(request.url().starts_with("/announce?"));
                    received.fetch_add(1, Ordering::Relaxed);
                    let mut body = b"d8:intervali60e5:peers6:".to_vec();
                    body.extend_from_slice(&[127, 0, 0, 1]);
                    body.extend_from_slice(&peer.port().to_be_bytes());
                    body.push(b'e');
                    let _ = request.respond(tiny_http::Response::from_data(body));
                }
            }
        });
        Ok(Self { root, runtime, session, tracker: Some(thread), stop, requests,
            peer: peer.to_string(), magnet: format!("magnet:?xt=urn:btih:{hash}&tr=http%3A%2F%2F127.0.0.1%3A{port}%2Fannounce") })
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.runtime.block_on(self.session.stop());
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.tracker.take() { let _ = thread.join(); }
    }
}

fn wait(h: &mut Harness, ready: impl Fn(&TorrentView) -> bool) {
    wait_for(h, Duration::from_secs(20), ready);
}

fn wait_for(h: &mut Harness, timeout: Duration, mut ready: impl FnMut(&TorrentView) -> bool) {
    let deadline = Instant::now() + timeout;
    loop {
        h.frame(Vec::new());
        assert!(h.view.error.is_none(), "Worker error: {:?}", h.view.error);
        if ready(&h.view) { h.settle(); return; }
        assert!(Instant::now() < deadline, "Panel stalled: busy={}, rows={}", h.view.busy, h.view.rows.len());
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "uses public BitTorrent peers and writes payload to a new QA folder"]
fn public_torrent_panel_transfers_big_buck_bunny() -> Result<()> {
    use crate::torrent::Status;

    let root = PathBuf::from(std::env::var_os("RDLM_PUBLIC_QA_DIR").context("Set RDLM_PUBLIC_QA_DIR to a new absolute path")?);
    let source = std::env::var("RDLM_PUBLIC_QA_SOURCE").context("Set RDLM_PUBLIC_QA_SOURCE to the Big Buck Bunny torrent path or magnet")?;
    assert!(root.is_absolute());
    std::fs::create_dir(&root)?;
    let folder = root.join("payload");
    let records = root.join("records");
    std::fs::create_dir(&folder)?;
    std::fs::create_dir(&records)?;

    let mut h = Harness::new(false, 900.0, 900.0, 1.0);
    h.view.worker = Worker::spawn(records.clone());
    h.settle();
    h.type_into("torrent-source", &source);
    assert!(!h.control("torrent-inspect").enabled);
    h.click("torrent-consent");
    h.click("torrent-inspect");
    wait_for(&mut h, Duration::from_secs(75), |view| !view.busy && view.metadata_current);
    assert_eq!(h.view.files.iter().map(|file| (file.name.as_str(), file.size)).collect::<Vec<_>>(),
        [("Big Buck Bunny.en.srt", 140), ("Big Buck Bunny.mp4", 276_134_947), ("poster.jpg", 310_380)]);
    assert_eq!(std::fs::read_dir(&folder)?.count(), 0);
    h.type_into("torrent-folder", folder.to_str().context("Invalid QA folder")?);
    h.click("torrent-add");
    wait(&mut h, |view| !view.busy && view.rows.len() == 1);
    let row = &h.view.rows[0];
    assert_eq!(row.status, Status::Paused);
    assert!(!row.policy.seed_after_complete);
    assert!(row.peers.is_none());
    println!("Inspected three files and added the torrent paused; starting via the panel");

    let mut peak_peers = 0;
    h.click(("torrent-start", 1_u64));
    wait_for(&mut h, Duration::from_secs(240), |view| {
        let row = &view.rows[0];
        if let Some(peers) = &row.peers {
            peak_peers = peak_peers.max(peers.live);
        }
        !view.busy && row.status == Status::Completed && !row.can_pause
    });
    let row = &h.view.rows[0];
    assert!(peak_peers > 0, "No live BitTorrent peers observed");
    assert_eq!(row.progress, 276_445_467);
    assert_eq!(row.progress, row.total);
    assert!(row.peers.is_none() && !row.policy.seed_after_complete);
    assert_eq!(row.completed_files.len(), 3);
    assert!(h.view.take_completion_notice().is_some());
    let (_, checkpoint, rejected) = rdlm_torrent::journal::recover(&records.join("1"))?;
    assert!(rejected.is_empty());
    assert!(!checkpoint.transfer_policy().seed_after_complete);
    println!("Panel completed 276445467 bytes; peak live peers: {peak_peers}; seeding disabled");
    Ok(())
}

#[test]
fn magnet_panel_inspects_selects_transfers_and_restarts_offline_with_real_worker() -> Result<()> {
    let fixture = Fixture::new()?;
    for dark in [false, true] {
        let records = fixture.root.path().join(format!("records-{dark}"));
        let folder = fixture.root.path().join(format!("payload-{dark}"));
        std::fs::create_dir(&records)?;
        std::fs::create_dir(&folder)?;
        let mut h = Harness::new(dark, 900.0, 900.0, 1.0);
        h.view.worker = Worker::spawn(records.clone());
        h.settle();
        h.type_into("torrent-source", &fixture.magnet);
        let before = fixture.requests.load(Ordering::Relaxed);
        assert!(!h.control("torrent-inspect").enabled);
        h.click("torrent-inspect");
        assert!(!h.view.busy);
        assert_eq!(fixture.requests.load(Ordering::Relaxed), before);
        h.click("torrent-consent");
        h.click("torrent-inspect");
        wait(&mut h, |view| !view.busy && view.metadata_current);
        assert!(fixture.requests.load(Ordering::Relaxed) > before);
        assert_eq!(std::fs::read_dir(&folder)?.count(), 0);
        assert_eq!(std::fs::read_dir(&records)?.count(), 0);
        let skipped = h.view.files.iter().position(|file| file.name == "nested/skip.bin").context("Missing skipped file")?;
        h.click(("torrent-file", skipped));
        h.type_into("torrent-folder", folder.to_str().context("Invalid folder")?);
        h.click("torrent-add");
        wait(&mut h, |view| !view.busy && view.rows.len() == 1);
        assert_eq!(h.view.rows[0].status, crate::torrent::Status::Paused);
        assert_eq!(h.view.rows[0].progress, 0);
        assert!(!folder.join("nested/skip.bin").exists());
        assert_eq!(std::fs::metadata(folder.join(format!(".rdlm-piece-cache/{skipped}.bin")))?.len(), 98307);
        h.type_into("torrent-peers", &fixture.peer);
        h.click(("torrent-start", 1_u64));
        wait(&mut h, |view| !view.busy && view.rows[0].progress == view.rows[0].total
            && view.rows[0].status == crate::torrent::Status::Completed && !view.rows[0].can_pause);
        #[cfg(windows)]
        std::fs::OpenOptions::new().read(true).write(true).open(folder.join("first.bin"))?;
        assert_eq!(std::fs::read(folder.join("first.bin"))?, vec![0x31; 12345]);
        assert_eq!(std::fs::read(folder.join("nested/wanted.bin"))?, vec![0x53; 196613]);
        assert!(!folder.join("nested/skip.bin").exists());
        assert!(!h.view.prepare_exit());
        wait(&mut h, |view| view.exit_ready());
        drop(h);
        let mut restarted = Harness::new(dark, 900.0, 900.0, 1.0);
        restarted.view.worker = Worker::spawn(records.clone());
        wait(&mut restarted, |view| view.rows.len() == 1);
        assert!(!restarted.view.consent);
        assert_eq!(restarted.view.rows[0].status, crate::torrent::Status::Saved);
        assert!(!restarted.control(("torrent-start", 1_u64)).enabled);
        let before = fixture.requests.load(Ordering::Relaxed);
        for _ in 0..30 { restarted.frame(Vec::new()); std::thread::sleep(Duration::from_millis(10)); }
        assert_eq!(fixture.requests.load(Ordering::Relaxed), before, "Restart contacted tracker without consent");
        assert!(restarted.view.rows[0].completed_files.is_empty());
        let verify = ("torrent-verify-offline", 1_u64);
        assert!(restarted.control(verify).enabled);
        let (generation, _, _) = rdlm_torrent::journal::recover(&records.join("1"))?;
        restarted.click(verify);
        wait(&mut restarted, |view| !view.busy && view.rows[0].status == crate::torrent::Status::Completed);
        assert!(!restarted.view.consent);
        assert!(!restarted.control(("torrent-start", 1_u64)).enabled);
        assert!(restarted.control(("torrent-open-file", 1_u64)).enabled);
        restarted.click(("torrent-open-file", 1_u64));
        assert_eq!(restarted.view.file_choices, Some(1));
        assert_eq!(restarted.view.rows[0].completed_files.len(), 2);
        assert!(restarted.view.rows[0].peers.is_none());
        assert!(restarted.view.take_completion_notice().is_none());
        assert_eq!(fixture.requests.load(Ordering::Relaxed), before, "Offline verification contacted tracker");
        assert_eq!(rdlm_torrent::journal::recover(&records.join("1"))?.0, generation);
        std::fs::OpenOptions::new().read(true).write(true).open(folder.join("first.bin"))?;
        std::fs::write(folder.join("first.bin"), vec![0x44; 12345])?;
        restarted.click(verify);
        wait(&mut restarted, |view| !view.busy && view.rows[0].status == crate::torrent::Status::OfflineIncomplete);
        assert!(restarted.view.rows[0].progress < restarted.view.rows[0].total);
        assert!(restarted.view.rows[0].completed_files.is_empty());
        assert!(restarted.view.file_choices.is_none());
        assert!(!restarted.control(("torrent-start", 1_u64)).enabled);
        assert_eq!(fixture.requests.load(Ordering::Relaxed), before);
        assert!(!restarted.view.prepare_exit());
        wait(&mut restarted, |view| view.exit_ready());
    }
    Ok(())
}
