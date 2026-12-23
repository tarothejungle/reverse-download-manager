//! Isolated backend exercise, not the production RDLM CLI or GUI.
use anyhow::{bail, Context, Result};
use rdlm_torrent::{journal, TorrentBackend, PRIVACY_NOTICE};
use std::path::PathBuf;

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args
        .first()
        .is_some_and(|arg| matches!(arg.as_str(), "download" | "resume"))
    {
        return transfer(&args).await;
    }
    if args.len() != 3 || args[0] != "inspect" {
        bail!("usage: torrent inspect <local.torrent> <absolute-session-folder>\n       torrent download <local.torrent> <empty-absolute-folder> <existing-journal-folder> <indices:0,1> --consent\n       torrent resume <existing-journal-folder> <absolute-payload-folder> <peer-ip:port,...> --consent");
    }
    let path = PathBuf::from(&args[1]);
    if std::fs::metadata(&path)?.len() > 16 * 1024 * 1024 {
        bail!("Metadata torrent melebihi 16 MiB");
    }
    println!("{PRIVACY_NOTICE}");
    let backend = TorrentBackend::open(PathBuf::from(&args[2]), true).await?;
    let result = async {
        let metadata = backend.inspect(std::fs::read(path)?).await?;
        println!("Info hash: {:?}", metadata.info_hash);
        for (index, file) in metadata.info.iter_file_details().enumerate() {
            let name = file
                .filename
                .iter_components()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .join("/");
            println!("{index}: {name}");
        }
        anyhow::Ok(())
    }
    .await;
    backend.stop().await;
    result.context("Metadata torrent gagal dibaca")
}

async fn transfer(args: &[String]) -> Result<()> {
    let download = args[0] == "download";
    let expected = if download { 6 } else { 5 };
    if args.len() != expected || args.last().map(String::as_str) != Some("--consent") {
        bail!("Parameter transfer tidak valid; --consent wajib. Jalankan tanpa argumen untuk bantuan.");
    }
    println!("{PRIVACY_NOTICE}");
    let folder = PathBuf::from(&args[2]);
    let directory = PathBuf::from(if download { &args[3] } else { &args[1] });
    let backend = TorrentBackend::open(folder.clone(), true).await?;
    let result = async {
        let handle = if download {
            use std::io::Read;
            let mut bytes = Vec::new();
            std::fs::File::open(&args[1])?
                .take(rdlm_torrent::source::MAX_METADATA_BYTES as u64 + 1)
                .read_to_end(&mut bytes)?;
            let selected = args[4]
                .split(',')
                .map(str::parse)
                .collect::<std::result::Result<Vec<usize>, _>>()?;
            backend.add(bytes, folder, selected).await?
        } else {
            let (generation, checkpoint, rejected) = journal::recover(&directory)?;
            println!("Checkpoint {generation}; generasi ditolak: {rejected:?}");
            let peers = args[3]
                .split(',')
                .map(str::parse)
                .collect::<std::result::Result<Vec<std::net::SocketAddr>, _>>()?;
            backend
                .restore_with_peers_paused(checkpoint, folder, peers, true)
                .await?
        };
        handle.wait_until_initialized().await?;
        backend.set_checkpoint_directory(&handle, directory)?;
        // Persist identities before any network transfer, so a killed process can rehash.
        backend
            .save_checkpoint(
                &handle,
                &PathBuf::from(if download { &args[3] } else { &args[1] }),
            )
            .await?;
        backend.start(&handle).await?;
        println!("Transfer aktif. Ctrl+C menyimpan checkpoint dan menghentikan sesi.");
        let interrupted = tokio::select! {
            completed = backend.wait_and_pause(&handle) => { completed?; false },
            signal = tokio::signal::ctrl_c() => { signal?; true },
        };
        let generations = backend.shutdown().await?;
        println!(
            "{} Checkpoint: {generations:?}",
            if interrupted { "Dijeda." } else { "Selesai." }
        );
        Ok(())
    }
    .await;
    if result.is_err() {
        backend.stop().await;
    }
    result
}
