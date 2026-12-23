//! Inspect public HTTPS torrent metadata without starting a transfer.
use rdlm_torrent::TorrentBackend;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let url = std::env::args().nth(1).ok_or_else(|| anyhow::anyhow!("HTTPS URL required"))?;
    let folder = tempfile::tempdir()?;
    let backend = TorrentBackend::open(folder.path().to_path_buf(), true).await?;
    let result = backend.inspect_url(&url, true).await;
    backend.stop().await;
    let metadata = result?;
    for file in metadata.info.iter_file_details() {
        println!("{}: {} bytes", file.filename.iter_components().collect::<Vec<_>>().join("/"), file.len);
    }
    anyhow::ensure!(folder.path().read_dir()?.next().is_none(), "inspection wrote files");
    Ok(())
}
