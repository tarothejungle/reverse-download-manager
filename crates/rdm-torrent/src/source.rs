//! Fetch metadata only. Downloaded bytes still require torrent parsing and approval.

use anyhow::{bail, Context, Result};
use std::time::Duration;

pub const MAX_METADATA_BYTES: usize = 16 * 1024 * 1024;

fn metadata_client() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
}

fn validate_url(value: &str) -> Result<reqwest::Url> {
    let url = reqwest::Url::parse(value).context("URL metadata tidak valid")?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        bail!("Metadata torrent memerlukan URL HTTPS tanpa kredensial");
    }
    Ok(url)
}

/// No ambient browser cookies, authorization headers, or referrer are attached.
/// Redirects are rejected so a signed endpoint cannot silently change its destination.
pub async fn fetch_metadata(value: &str, consent: bool) -> Result<Vec<u8>> {
    fetch_metadata_with_builder(value, consent, metadata_client()).await
}

async fn fetch_metadata_with_builder(
    value: &str,
    consent: bool,
    builder: reqwest::ClientBuilder,
) -> Result<Vec<u8>> {
    if !consent {
        bail!("Setujui pengambilan metadata torrent terlebih dahulu");
    }
    let url = validate_url(value)?;
    let client = builder.build()?;
    fetch(&client, url).await
}

#[cfg(test)]
mod https_tests;

async fn fetch(client: &reqwest::Client, url: reqwest::Url) -> Result<Vec<u8>> {
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|_| anyhow::anyhow!("Pengambilan metadata gagal; periksa koneksi"))?;
    if !response.status().is_success() {
        // Do not include signed URLs, response bodies, or cookies in errors.
        bail!(
            "Server metadata mengembalikan HTTP {}",
            response.status().as_u16()
        );
    }
    if response
        .content_length()
        .is_some_and(|size| size > MAX_METADATA_BYTES as u64)
    {
        bail!("Metadata torrent melebihi 16 MiB");
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if matches!(
        content_type.as_str(),
        "text/html" | "application/xhtml+xml" | "application/json"
    ) {
        bail!("Respons bukan metadata torrent; mungkin halaman login atau pesan server");
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| anyhow::anyhow!("Pembacaan metadata gagal atau melewati batas waktu"))?
    {
        if chunk.len() > MAX_METADATA_BYTES - bytes.len() {
            bail!("Metadata torrent melebihi 16 MiB");
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.first() != Some(&b'd') || bytes.last() != Some(&b'e') {
        bail!("Respons bukan dictionary bencode torrent");
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_https_endpoint_needs_no_torrent_extension() {
        assert!(validate_url("https://example.test/download?id=123&token=synthetic").is_ok());
        for url in [
            "http://example.test/a",
            "file:///C:/a.torrent",
            "magnet:?xt=bad",
            "https://user:secret@example.test/a",
            "https://user@example.test/a",
        ] {
            assert!(validate_url(url).is_err());
        }
    }

    #[tokio::test]
    async fn missing_consent_rejects_before_url_or_network() {
        let error = fetch_metadata("not a URL", false)
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("Setujui"));
    }

    async fn fixture(body: Vec<u8>, status: u16, content_type: &str) -> Result<Vec<u8>> {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = reqwest::Url::parse(&format!(
            "http://{}/generated?id=synthetic",
            server.server_addr()
        ))?;
        let header = tiny_http::Header::from_bytes("Content-Type", content_type).unwrap();
        let thread = std::thread::spawn(move || {
            let request = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert!(request
                .headers()
                .iter()
                .all(|header| !["Cookie", "Authorization", "Referer"]
                    .iter()
                    .any(|name| header.field.equiv(name))));
            let _ = request.respond(
                tiny_http::Response::from_data(body)
                    .with_status_code(status)
                    .with_header(header),
            );
        });
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(5))
            .build()?;
        let result = fetch(&client, url).await;
        thread.join().unwrap();
        result
    }

    #[tokio::test]
    async fn response_body_not_filename_or_mime_decides_candidate() {
        assert_eq!(
            fixture(b"d4:infodee".to_vec(), 200, "application/octet-stream")
                .await
                .unwrap(),
            b"d4:infodee"
        );
        for mime in ["text/html", "application/json", "application/xhtml+xml"] {
            assert!(fixture(b"d4:infodee".to_vec(), 200, mime).await.is_err());
        }
        assert!(fixture(
            b"<html>Login</html>".to_vec(),
            200,
            "application/octet-stream"
        )
        .await
        .is_err());
        assert!(fixture(Vec::new(), 302, "text/plain").await.is_err());
        assert!(fixture(Vec::new(), 403, "text/plain").await.is_err());
    }

    #[tokio::test]
    async fn oversized_response_rejected() {
        assert!(fixture(
            vec![b'd'; MAX_METADATA_BYTES + 1],
            200,
            "application/x-bittorrent"
        )
        .await
        .is_err());
    }
}
