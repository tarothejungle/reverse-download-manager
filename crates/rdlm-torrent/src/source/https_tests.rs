use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::sync::{Arc, Mutex, atomic::{AtomicUsize, Ordering}};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::TcpListener, task::JoinHandle};
use tokio_rustls::{rustls::{self, pki_types::{CertificateDer, PrivatePkcs8KeyDer}}, TlsAcceptor};

// Public test-only credentials, generated in memory without touching any certificate store.
// Valid 2025-01-01..2045-01-01; the leaf names localhost only, deliberately not 127.0.0.1.
const ROOT: &str = "MIIC4jCCAcqgAwIBAgIJAInhZHl5CvZFMA0GCSqGSIb3DQEBCwUAMB4xHDAaBgNVBAMTE1JETE0gVGVzdCBPbmx5IFJvb3QwHhcNMjUwMTAxMDAwMDAwWhcNNDUwMTAxMDAwMDAwWjAeMRwwGgYDVQQDExNSRExNIFRlc3QgT25seSBSb290MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEA1Z7MV16IOL5PHuFES8A+6I5onb++x/RW+Ynh8+rlGiez2Y3H5uQkP3hNQ87mHGQc41rKSg9qSNKVjt63AlTRxpNnleOPGUOMQW6ahW431wV/H9IgzJZM4rMo4T8MxmFSI2J8aKoledc5jLKrtRRBwBH7pHdBgLo82hRRHd/gPFXXZ9ZBX+0h+Wh/+bjBImxmy0ERjyBeZFxw0sO44fioAfKD/fhcZ0Wl/ENHeMlGjiOOpowSFmMN7p7w67co7iSmfS7KKhcuuiTEUBOQkMLrDidkyYzNpr/Fl6QkUWk4UKLVGrYVEif7+AVAI64HytYX8PL/5IoqJiwMuBabCQ4hQQIDAQABoyMwITAPBgNVHRMBAf8EBTADAQH/MA4GA1UdDwEB/wQEAwICBDANBgkqhkiG9w0BAQsFAAOCAQEAcmFkPByWngJvwTIWg122EovNqwfuuz8zx2xJqaFwTI6BBKRDr0/hULxrsE2O/5VW85Y5CjStYw27MzQPnIjyc2enFjtPpyrP6y4HoMzn396dKiYxSWz9d4xwVUlWMIq5LwqRXlDJxZcGyKGXmJ7vHqcGrm5p51AAJC6PU1Kegd/W8vaseSvFjcMdVWsfzej/u1wq6PXyxiMwG6n77MRPtMlWBbzjx+Fxxnay7t6c7euLW+51MbZ1FuRq4hDr93KfKJgoH/IQibyoVZ9XH3slhF7TH0UpHv773D58CbMCC6A6ZByZAgQRQibfr73KILveed0EPXSOQXt7q2KDhJ4LMQ==";
const CERT: &str = "MIIC8jCCAdqgAwIBAgIIAQIDBAUGBwgwDQYJKoZIhvcNAQELBQAwHjEcMBoGA1UEAxMTUkRMTSBUZXN0IE9ubHkgUm9vdDAeFw0yNTAxMDEwMDAwMDBaFw00NTAxMDEwMDAwMDBaMBQxEjAQBgNVBAMTCWxvY2FsaG9zdDCCASIwDQYJKoZIhvcNAQEBBQADggEPADCCAQoCggEBANF20cEymOGIzYKX3jxtSCnhEqDK7nvkGUYXNOPJBVF+maH2AAlcdjYeElycjwRNpQ2W5stCgqXsJDr+7fo3yFzkzUoTcp1lgBgG6fX3+c1kII76tVeYDWcHU17b7fCeTsEmtJMpkvobNBXywI3A35qsCRlYrQDSsxM9dEKsvaJoAj0BrG6bz2Ljh9mrdHNOQQF5iiD7RWpXqPxmXvdN3/lI6rarOJo/x2NQ5URbyDCW55XNWVcl3jMoO53pjM7ooT02zwEAwDIi5AIyVjW0GptEkFAwfFI1DppWWRNLsmbJ87lEULNwDWtk/vIdzxSHz4TbgiXBJSQgn5LzxIIXtgUCAwEAAaM+MDwwDAYDVR0TAQH/BAIwADAUBgNVHREEDTALgglsb2NhbGhvc3QwFgYDVR0lAQH/BAwwCgYIKwYBBQUHAwEwDQYJKoZIhvcNAQELBQADggEBAAbrM+skDvUbjCzr+ZwJR4HTtjODVmxRauP5AbwLK79CjQd4nFPeVBljeSaco5VemtB+XhWP8SlA6QPgz4szGGITZL/TKv11J8KPaDgk6/Ce3mlD9kqjcLi2/nEAjtk15D6T3jUDyi3goNWOU7tpbd+81+sXFIE+TLZ4HE1RFfczxbu8KxcF8kBMz8JEg87cotnGpvchV2jysjvvz5bd5s+vICnzFH+mgl0we+331J7po9TC97TsNPwIfI88IjVbOheFuLqePKzd7m+oOCz2aJOwn3Q1ptdUl328T6tInkmUutKOJxevJCtQaQzcH+WX8shIzXkxwOPq0CrBE/rUhVw=";
const KEY: &str = "MIIEvwIBADANBgkqhkiG9w0BAQEFAASCBKkwggSlAgEAAoIBAQDRdtHBMpjhiM2Cl948bUgp4RKgyu575BlGFzTjyQVRfpmh9gAJXHY2HhJcnI8ETaUNlubLQoKl7CQ6/u36N8hc5M1KE3KdZYAYBun19/nNZCCO+rVXmA1nB1Ne2+3wnk7BJrSTKZL6GzQV8sCNwN+arAkZWK0A0rMTPXRCrL2iaAI9Aaxum89i44fZq3RzTkEBeYog+0VqV6j8Zl73Td/5SOq2qziaP8djUOVEW8gwlueVzVlXJd4zKDud6YzO6KE9Ns8BAMAyIuQCMlY1tBqbRJBQMHxSNQ6aVlkTS7JmyfO5RFCzcA1rZP7yHc8Uh8+E24IlwSUkIJ+S88SCF7YFAgMBAAECggEBAMHQD4WUK6GD06RioV+IPp2BhJsDKme4Rypzjpy2BBXD7qPN23rN8xNf/91xf2Ob9Hz+g87PW9PrDBsKh2he9SX/D3TbSdIZeMzCmPje2mURoI6rq9/A8aXDQYEkPqXF1VkjVzJT5YtGYItucny3Wi7jwAeT5YA9dTT4R/rpmw4JQfGc8JASLTYQNsTckBJ8Rw60kwi48Jwc1nr0aolNs+uuNzWGyGL5TA8AubvNb41EA0hotfQFQffRjmFYWmJj+Y3GFL6ERAfHNSbWI+rvYB8dZjHR2n3P8GeM1ndZEpSTPdtkwppOJpWjUZEEK/afi49y0bhTpyo9aSD1HqQcsoECgYEA3AsW/qq4628gxY/kGyLnT5raCB6MQGkbDDaYWnjWRNJMKZYVqy5ZoT2Kk5AxcrI8uLo1PPMO461L31tAoy1DF73r8aiQBrVYBvsKNwCjuxji+AJxcKYSFuwU9n03gLPFZ3emMBwnEpeZyMviVhPGA+q945jck3q+o/j0hMAaYw8CgYEA87EtrOZSwiTx/LG33Cev64uoJXuPmt5Tf+XGkHWVeSMPhSFnOXzp3j5Oub1SRfr1vVPpLFh99hPCqqtT9SLv2uIL5qW+HylCBx4TIx7Tzha5HMPZve2cwsKqfs2JRvx7wbDsOBnZQTHGuRpjM9uO2zWdJD6m1Xyl2j2Z7nXzxasCgYBu0NLyzC22u8+IT0/0bp6JU5YMUr4VThmGDBSsM4DNRg9/PguJmx0ee+zHJe4RMjwsV/Kp0EqmVMcKJF2oEApi8Y3atSZbioZbdaAOVS8f8YeUmT5iGfCwRJLGFAeYtHBtDC/QuMzgqyKSokNJUEn//P9GmNw1FbLex2j1Vf2z9wKBgQDIfeoFSU2nWzwYWaLaJ3DOCw2hIQJqOSZboJD4QzVh/52CO5QwsPu8lGiy2fc5ihrp1IKPsJKZhXJwdhrSIRdTbwy5i31bJ9eiAXVfPLqn4PwVlXCsmTSS7BPX1YRu+cVb+xKtqV6cC7bijbo2bRogcgDCVCVwmWfeoTXnAfY4lwKBgQDGMuyVWe/VgMcmeBACrqrQQPsfAb/Ku5gczrYSWtwPI6leGmxTfIAmXtZAnQaFYBr8D45oGZRoG1FGVe/CrRleujn0uXIO117FX/UGLldQcflZupC/sm3Et7ZBz/cGCOaggqGmW2MFRMjCVwt4nK0aLa9A6eLWZ5sq2YvObeyu6A==";

#[derive(Clone)]
struct Response {
    status: u16,
    headers: String,
    body: Vec<u8>,
    chunked: bool,
    announced_length: Option<usize>,
    body_delay: Duration,
}

impl Response {
    fn torrent(body: Vec<u8>) -> Self {
        Self { status: 200, headers: "Content-Type: application/x-bittorrent\r\n".into(),
            body, chunked: false, announced_length: None, body_delay: Duration::ZERO }
    }
}

struct Fixture {
    port: u16,
    requests: Arc<Mutex<Vec<String>>>,
    connections: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

impl Fixture {
    async fn new(response: Response) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let config = rustls::ServerConfig::builder_with_provider(
            Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()?.with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(STANDARD.decode(CERT)?)],
                PrivatePkcs8KeyDer::from(STANDARD.decode(KEY)?).into())?;
        let acceptor = TlsAcceptor::from(Arc::new(config));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let received = requests.clone();
        let connections = Arc::new(AtomicUsize::new(0));
        let connected = connections.clone();
        let task = tokio::spawn(async move {
            loop {
                let (socket, _) = listener.accept().await.unwrap();
                connected.fetch_add(1, Ordering::SeqCst);
                let _ = tokio::time::timeout(Duration::from_secs(40), async {
                    let Ok(mut stream) = acceptor.accept(socket).await else { return Ok::<_, anyhow::Error>(()); };
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        let byte = stream.read_u8().await?;
                        request.push(byte);
                        assert!(request.len() < 16 * 1024);
                    }
                    received.lock().unwrap().push(String::from_utf8(request)?);
                    let framing = if response.chunked { "Transfer-Encoding: chunked\r\n".into() }
                        else { format!("Content-Length: {}\r\n", response.announced_length.unwrap_or(response.body.len())) };
                    stream.write_all(format!("HTTP/1.1 {} Fixture\r\n{}{}Connection: close\r\n\r\n",
                        response.status, response.headers, framing).as_bytes()).await?;
                    stream.flush().await?;
                    tokio::time::sleep(response.body_delay).await;
                    if response.chunked {
                        for chunk in response.body.chunks(64 * 1024) {
                            stream.write_all(format!("{:x}\r\n", chunk.len()).as_bytes()).await?;
                            stream.write_all(chunk).await?;
                            stream.write_all(b"\r\n").await?;
                        }
                        stream.write_all(b"0\r\n\r\n").await?;
                    } else {
                        stream.write_all(&response.body).await?;
                    }
                    stream.shutdown().await?;
                    Ok(())
                }).await;
            }
        });
        Ok(Self { port, requests, connections, task })
    }

    fn url(&self) -> String { format!("https://localhost:{}/download?id=fixture&token=synthetic-secret", self.port) }

    fn client(&self) -> reqwest::ClientBuilder {
        metadata_client().no_proxy().add_root_certificate(
            reqwest::Certificate::from_der(&STANDARD.decode(ROOT).unwrap()).unwrap())
    }

    fn assert_requests(&self, expected: usize) {
        let requests = self.requests.lock().unwrap();
        assert_eq!(requests.len(), expected);
        for request in requests.iter() {
            assert!(request.starts_with("GET /download?id=fixture&token=synthetic-secret HTTP/1.1\r\n"));
            for header in request.lines().skip(1).filter_map(|line| line.split_once(':')) {
                assert!(!["cookie", "authorization", "referer"].contains(&header.0.to_ascii_lowercase().as_str()));
            }
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) { self.task.abort(); }
}

fn redacted(error: anyhow::Error) -> String {
    let text = format!("{error:#}");
    for secret in ["synthetic-secret", "/download", "localhost", "session=", "body-secret"] {
        assert!(!text.contains(secret), "Leaked {secret}: {text}");
    }
    text
}

#[tokio::test]
async fn https_stalled_body_obeys_real_thirty_second_total_deadline() -> Result<()> {
    let mut response = Response::torrent(b"d4:infodee".to_vec());
    response.body_delay = Duration::from_secs(35);
    let fixture = Fixture::new(response).await?;
    let began = tokio::time::Instant::now();
    let text = redacted(fetch_metadata_with_builder(&fixture.url(), true, fixture.client()).await.unwrap_err());
    let elapsed = began.elapsed();
    assert!(elapsed >= Duration::from_secs(29) && elapsed < Duration::from_secs(34), "{elapsed:?}: {text}");
    assert!(text.contains("Pembacaan metadata"), "{text}");
    fixture.assert_requests(1);
    Ok(())
}

#[tokio::test]
async fn signed_https_metadata_requires_consent_and_reaches_parser_without_payload() -> Result<()> {
    use librqbit::{create_torrent, spawn_utils::BlockingSpawner, CreateTorrentOptions};
    let seed = tempfile::tempdir()?;
    let payload = tempfile::tempdir()?;
    std::fs::write(seed.path().join("fixture.bin"), vec![0x5a; 16384])?;
    let bytes = create_torrent(seed.path(), CreateTorrentOptions::default(), &BlockingSpawner::new(1))
        .await?.as_bytes()?.to_vec();
    let fixture = Fixture::new(Response::torrent(bytes.clone())).await?;
    assert!(fetch_metadata(&fixture.url(), false).await.unwrap_err().to_string().contains("Setujui"));
    assert!(fetch_metadata_with_builder(&fixture.url(), false, fixture.client()).await.is_err());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(fixture.connections.load(Ordering::SeqCst), 0);
    let downloaded = fetch_metadata_with_builder(&fixture.url(), true, fixture.client()).await?;
    assert_eq!(downloaded, bytes);
    fixture.assert_requests(1);
    let backend = crate::TorrentBackend::open(payload.path().to_owned(), true).await?;
    let metadata = backend.inspect(downloaded).await;
    backend.stop().await;
    assert_eq!(metadata?.info.iter_file_details().count(), 1);
    assert_eq!(std::fs::read_dir(payload.path())?.count(), 0);
    Ok(())
}

#[tokio::test]
async fn https_rejects_untrusted_root_and_wrong_hostname_without_http_request() -> Result<()> {
    let fixture = Fixture::new(Response::torrent(b"d4:infodee".to_vec())).await?;
    redacted(fetch_metadata(&fixture.url(), true).await.unwrap_err());
    fixture.assert_requests(0);
    let wrong_host = fixture.url().replace("localhost", "127.0.0.1");
    redacted(fetch_metadata_with_builder(&wrong_host, true, fixture.client()).await.unwrap_err());
    fixture.assert_requests(0);
    assert_eq!(fetch_metadata_with_builder(&fixture.url(), true, fixture.client()).await?, b"d4:infodee");
    fixture.assert_requests(1);
    Ok(())
}

#[tokio::test]
async fn https_redirects_never_reach_target_or_persist_server_cookie() -> Result<()> {
    let target = Fixture::new(Response::torrent(b"d4:infodee".to_vec())).await?;
    for status in [302, 307, 308] {
        for location in [target.url(), target.url().replace("https:", "http:")] {
            let mut response = Response::torrent(b"body-secret".to_vec());
            response.status = status;
            response.headers.push_str(&format!("Location: {location}\r\nSet-Cookie: session=synthetic-secret; Secure\r\n"));
            let fixture = Fixture::new(response).await?;
            let client = fixture.client().build()?;
            for _ in 0..2 {
                let text = redacted(fetch(&client, validate_url(&fixture.url())?).await.unwrap_err());
                assert!(text.contains(&status.to_string()));
            }
            fixture.assert_requests(2);
        }
    }
    assert_eq!(target.connections.load(Ordering::SeqCst), 0);
    target.assert_requests(0);
    Ok(())
}

#[tokio::test]
async fn https_rejects_oversize_declared_and_chunked_bodies_at_same_limit() -> Result<()> {
    for chunked in [false, true] {
        let mut response = Response::torrent(if chunked { vec![b'd'; MAX_METADATA_BYTES + 1] } else { Vec::new() });
        response.chunked = chunked;
        response.announced_length = Some(MAX_METADATA_BYTES + 1);
        let fixture = Fixture::new(response).await?;
        let text = redacted(fetch_metadata_with_builder(&fixture.url(), true, fixture.client()).await.unwrap_err());
        assert!(text.contains("16 MiB"), "{text}");
        fixture.assert_requests(1);
    }
    // The transport boundary is inclusive; parsing still has to validate this candidate.
    let mut bytes = vec![b'd'; MAX_METADATA_BYTES];
    *bytes.last_mut().unwrap() = b'e';
    let fixture = Fixture::new(Response::torrent(bytes.clone())).await?;
    assert_eq!(fetch_metadata_with_builder(&fixture.url(), true, fixture.client()).await?, bytes);
    Ok(())
}

#[tokio::test]
async fn https_login_errors_and_invalid_candidates_do_not_leak_response_or_url() -> Result<()> {
    for (status, mime, body) in [(401, "text/plain", "body-secret"), (403, "text/plain", "body-secret"),
        (500, "text/plain", "body-secret"), (200, "text/html", "<html>body-secret</html>"),
        (200, "application/json", "{\"error\":\"body-secret\"}"), (200, "application/octet-stream", "body-secret")] {
        let mut response = Response::torrent(body.as_bytes().to_vec());
        response.status = status;
        response.headers = format!("Content-Type: {mime}\r\n");
        let fixture = Fixture::new(response).await?;
        redacted(fetch_metadata_with_builder(&fixture.url(), true, fixture.client()).await.unwrap_err());
        fixture.assert_requests(1);
    }
    let fixture = Fixture::new(Response::torrent(b"d4:infodee".to_vec())).await?;
    let bytes = fetch_metadata_with_builder(&fixture.url(), true, fixture.client()).await?;
    let payload = tempfile::tempdir()?;
    let backend = crate::TorrentBackend::open(payload.path().to_owned(), true).await?;
    let parsed = backend.inspect(bytes).await;
    backend.stop().await;
    assert!(parsed.is_err(), "A bencode dictionary alone is not a valid torrent");
    assert_eq!(std::fs::read_dir(payload.path())?.count(), 0);
    Ok(())
}
