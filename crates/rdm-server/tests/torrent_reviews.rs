mod support;

use std::{path::PathBuf, sync::{atomic::AtomicI32, Arc}, time::Duration};

use rdm_core::{DownloadEngine, DownloadKind, EngineConfig};
use rdm_server::{
    http_int::{IntegrationApi, IntegrationConfig},
    lock, native,
    rpc::{RpcClient, RpcServerApi},
    torrent_review::{ReviewError, TorrentReviewInbox, TorrentReviewRequest, MAX_REVIEW_BODY_BYTES},
    ws,
};
use serde_json::{json, Value};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::{TcpListener, TcpStream}};
use tokio_util::sync::CancellationToken;

const KEY: &str = "torrent-review-fixture-key";

struct Fixture {
    directory: PathBuf,
    engine: DownloadEngine,
    http_port: u16,
    rpc_port: u16,
    reviews: Option<TorrentReviewInbox>,
    shutdown: CancellationToken,
    http_task: tokio::task::JoinHandle<std::io::Result<()>>,
    rpc_task: tokio::task::JoinHandle<std::io::Result<()>>,
}

struct Response {
    status: u16,
    head: String,
    body: String,
}

impl Fixture {
    async fn start(gui: bool, enforced: bool, key: Option<&str>) -> Self {
        let directory = support::temp_dir("torrent-review-integration");
        std::fs::create_dir(&directory).expect("fixture directory must be unique");
        let engine = DownloadEngine::new(directory.join("db"), EngineConfig::default()).unwrap();
        let (sender, inbox) = TorrentReviewInbox::new();
        let (sender, reviews) = if gui { (Some(sender), Some(inbox)) } else { (None, None) };
        let shutdown = CancellationToken::new();
        let rpc_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let rpc_port = rpc_listener.local_addr().unwrap().port();
        lock::write_port(&directory, rpc_port).unwrap();
        let rpc_api = Arc::new(RpcServerApi {
            engine: engine.clone(), default_folder: directory.join("Downloads"),
            integration_port: Arc::new(AtomicI32::new(-1)), exit: shutdown.clone(),
            config_dir: directory.clone(), torrent_reviews: sender.clone(),
        });
        let rpc_task = tokio::spawn(rdm_server::rpc::serve(rpc_api, rpc_listener, shutdown.clone()));
        let http_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let http_port = http_listener.local_addr().unwrap().port();
        let http_api = Arc::new(IntegrationApi {
            engine: engine.clone(), default_folder: directory.join("Downloads"),
            cfg: IntegrationConfig { port: http_port, api_key: key.map(str::to_owned), auth_enforced: enforced },
            torrent_reviews: sender,
        });
        let http_task = tokio::spawn(rdm_server::http_int::serve(http_api, http_listener, shutdown.clone()));
        Self { directory, engine, http_port, rpc_port, reviews, shutdown, http_task, rpc_task }
    }

    fn inbox(&self) -> &TorrentReviewInbox { self.reviews.as_ref().unwrap() }

    async fn http(&self, path: &str, key: Option<&str>, body: &str) -> Response {
        let key = key.map_or(String::new(), |key| format!("X-API-Key: {key}\r\n"));
        self.raw(format!("POST {path} HTTP/1.1\r\nHost: localhost\r\n{key}Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes(), false).await
    }

    async fn raw(&self, request: &[u8], finish_input: bool) -> Response {
        let mut stream = TcpStream::connect(("127.0.0.1", self.http_port)).await.unwrap();
        stream.write_all(request).await.unwrap();
        if finish_input { stream.shutdown().await.unwrap(); }
        let mut bytes = Vec::new();
        tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut bytes)).await
            .expect("server waited for a body that should have been rejected").unwrap();
        let response = String::from_utf8(bytes).unwrap();
        let (head, body) = response.split_once("\r\n\r\n").expect("complete HTTP response");
        let status = head.lines().next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
        Response { status, head: head.into(), body: body.into() }
    }

    async fn raw_rpc(&self, request: &str) -> Value {
        let mut stream = TcpStream::connect(("127.0.0.1", self.rpc_port)).await.unwrap();
        ws::connect_client(&mut stream, "127.0.0.1", rdm_server::rpc::RPC_PATH).await.unwrap();
        ws::write_message(&mut stream, request).await.unwrap();
        let reply = tokio::time::timeout(Duration::from_secs(2), ws::read_message(&mut stream)).await.unwrap().unwrap().unwrap();
        serde_json::from_str(&reply).unwrap()
    }

    async fn cli(&self, args: &[&str]) -> std::process::Output {
        tokio::time::timeout(Duration::from_secs(5), tokio::process::Command::new(env!("CARGO_BIN_EXE_rdm"))
            .env("RDM_CONFIG_DIR", &self.directory).current_dir(&self.directory).args(args).output())
            .await.expect("CLI did not terminate").unwrap()
    }

    async fn stop(self) {
        if let Some(inbox) = &self.reviews { inbox.close(); }
        self.shutdown.cancel();
        tokio::time::timeout(Duration::from_secs(3), self.http_task).await.unwrap().unwrap().unwrap();
        tokio::time::timeout(Duration::from_secs(3), self.rpc_task).await.unwrap().unwrap().unwrap();
        self.engine.shutdown().await;
        std::fs::remove_dir_all(self.directory).unwrap();
    }
}

fn assert_error(response: &Response, status: u16, code: &str) {
    assert_eq!(response.status, status, "{}", response.body);
    assert!(response.head.to_ascii_lowercase().contains("content-type: application/json"));
    let error: Value = serde_json::from_str(&response.body).unwrap();
    assert_eq!(error["error"]["code"], code);
}

#[tokio::test]
async fn authentication_and_body_limits_are_checked_before_waiting_or_allocating() {
    let fixture = Fixture::start(true, false, Some(KEY)).await;
    for key in [None, Some("wrong-key")] {
        let key = key.map_or(String::new(), |key| format!("X-API-Key: {key}\r\n"));
        let response = fixture.raw(format!("POST /torrent-reviews HTTP/1.1\r\n{key}Content-Length: {}\r\n\r\n", MAX_REVIEW_BODY_BYTES + 1).as_bytes(), false).await;
        assert_eq!(response.status, 401);
    }
    for (path, length) in [("/torrent-reviews", MAX_REVIEW_BODY_BYTES + 1), ("/add", 1024 * 1024 + 1)] {
        let response = fixture.raw(format!("POST {path} HTTP/1.1\r\nX-API-Key: {KEY}\r\nContent-Length: {length}\r\n\r\n").as_bytes(), false).await;
        assert_eq!(response.status, 413);
    }
    let response = fixture.raw(b"POST /unknown HTTP/1.1\r\nContent-Length: 999999999\r\n\r\n", false).await;
    assert_eq!(response.status, 404);
    assert!(fixture.inbox().pending().is_none());
    assert!(fixture.engine.items().await.is_empty());
    fixture.stop().await;
    for key in [None, Some(" ")] {
        let fixture = Fixture::start(true, false, key).await;
        assert_eq!(fixture.http("/torrent-reviews", Some(KEY), r#"{"source":"https://example.test/file"}"#).await.status, 401);
        fixture.stop().await;
    }
}

#[tokio::test]
async fn strict_json_and_source_errors_never_occupy_the_inbox_or_http_queue() {
    let fixture = Fixture::start(true, true, Some(KEY)).await;
    for body in ["not json", "[]", "{}", r#"{"source":null}"#, r#"{"source":3}"#,
        r#"{"source":"https://example.test/a","source":"https://example.test/b"}"#,
        r#"{"source":"https://example.test/a","startDownload":true}"#,
        r#"{"source":"https://example.test/a","folder":"target"}"#,
        r#"{"source":"https://example.test/a","headers":{"Cookie":"private-fixture"}}"#,
        r#"{"source":"https://example.test/a","files":[0]}"#,
        r#"{"source":"https://example.test/a","policy":{"seed":true}}"#,
        r#"{"source":"https://example.test/a"} {}"#,
        r#"{"source":"http://example.test/file.torrent"}"#,
        r#"{"source":"magnet:?xt=not-a-hash"}"#,
        r#"{"source":"relative.torrent"}"#,
        r#"{"source":"https://user:password@example.test/file"}"#] {
        assert_error(&fixture.http("/torrent-reviews", Some(KEY), body).await, 400, ReviewError::InvalidSource.code());
        assert!(fixture.inbox().pending().is_none());
    }
    let mut rpc = RpcClient::connect(&fixture.directory).await.unwrap();
    for params in [json!({}), json!({"source":"https://example.test/file", "startDownload":true}),
        json!({"source":"https://example.test/file", "headers":{"Authorization":"private-fixture"}}),
        json!({"source":"relative.torrent"})] {
        let error = rpc.call("submitTorrentForReview", params).await.unwrap().unwrap_err();
        assert!(error.starts_with(ReviewError::InvalidSource.code()), "{error}");
    }
    for request in [
        r#"{"id":7,"method":"submitTorrentForReview","params":{"source":"https://example.test/a","source":"https://example.test/b"}}"#,
        r#"{"id":8,"method":"submitTorrentForReview","params":{"source":"https://example.test/a"},"params":{"source":"https://example.test/b"}}"#,
    ] {
        let response = fixture.raw_rpc(request).await;
        assert!(response["error"].as_str().unwrap().starts_with(ReviewError::InvalidSource.code()));
        assert!(fixture.inbox().pending().is_none());
    }
    assert!(fixture.engine.items().await.is_empty());
    assert!(fixture.engine.queue().await.settings.order.is_empty());
    fixture.stop().await;
}

#[tokio::test]
async fn exact_body_limit_and_shared_slot_return_a_review_receipt_without_source_io() {
    let mut fixture = Fixture::start(true, false, Some(KEY)).await;
    let source_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let source = format!("https://127.0.0.1:{}/metadata?fixture=private", source_listener.local_addr().unwrap().port());
    let request = json!({"source":source});
    let mut body = request.to_string();
    body.push_str(&" ".repeat(MAX_REVIEW_BODY_BYTES - body.len()));
    let response = fixture.http("/torrent-reviews", Some(KEY), &body).await;
    assert_eq!(response.status, 202);
    assert!(response.head.to_ascii_lowercase().contains("content-type: application/json"));
    let receipt = json!({"status":"pendingReview","networkStarted":false});
    assert_eq!(serde_json::from_str::<Value>(&response.body).unwrap(), receipt);
    let mut rpc = RpcClient::connect(&fixture.directory).await.unwrap();
    for _ in 0..3 {
        assert_eq!(fixture.inbox().pending().unwrap().source, source);
        assert!(rpc.call("submitTorrentForReview", request.clone()).await.unwrap().unwrap_err().starts_with(ReviewError::InboxFull.code()));
    }
    assert_error(&fixture.http("/torrent-reviews", Some(KEY), &request.to_string()).await, 409, ReviewError::InboxFull.code());
    assert!(fixture.engine.items().await.is_empty());
    assert!(fixture.engine.queue().await.active.is_empty());
    assert!(tokio::time::timeout(Duration::from_millis(100), source_listener.accept()).await.is_err(), "submission opened metadata HTTPS");
    assert_eq!(fixture.reviews.as_mut().unwrap().take().unwrap().source, source);
    let magnet = "magnet:?xt=urn:btih:0123456789012345678901234567890123456789";
    assert_eq!(rpc.call("submitTorrentForReview", json!({"source":magnet})).await.unwrap().unwrap(), receipt);
    assert_eq!(fixture.reviews.as_mut().unwrap().take().unwrap().source, magnet);
    let missing_file = fixture.directory.join("never-opened.torrent");
    assert!(!missing_file.exists());
    assert_eq!(fixture.http("/torrent-reviews", Some(KEY), &json!({"source":missing_file}).to_string()).await.status, 202);
    assert!(!missing_file.exists());
    assert!(fixture.engine.items().await.is_empty());
    fixture.stop().await;
}

#[tokio::test]
async fn ambiguous_incomplete_and_oversized_http_framing_is_rejected() {
    let fixture = Fixture::start(true, false, Some(KEY)).await;
    for headers in ["", "Content-Length: -1\r\n", "Content-Length: +1\r\n", "Content-Length: 1 2\r\n",
        "Content-Length: 0,0\r\n", "Content-Length: 99999999999999999999999999999999\r\n",
        "Content-Length: 0\r\nContent-Length: 0\r\n", "Content-Length: 0\r\ncontent-length: 1\r\n",
        "Transfer-Encoding: chunked\r\n", "Content-Length: 0\r\nTransfer-Encoding: identity\r\n",
        "Content-Length : 0\r\n", "Content-Length: 0\r\n folded-header\r\n",
        "Content-Length: 0\r\nX-Other: control\0\r\n", "Content-Length: 0\r\nX-API-Key: duplicate\r\n"] {
        let response = fixture.raw(format!("POST /torrent-reviews HTTP/1.1\r\nX-API-Key: {KEY}\r\n{headers}\r\n").as_bytes(), false).await;
        assert_eq!(response.status, 400, "{headers:?}");
        assert!(fixture.inbox().pending().is_none());
    }
    let response = fixture.raw(format!("POST /torrent-reviews HTTP/1.1\r\nX-API-Key: {KEY}\r\nContent-Length: 100\r\n\r\n{{").as_bytes(), true).await;
    assert_eq!(response.status, 400);
    let mut invalid_utf8 = format!("POST /torrent-reviews HTTP/1.1\r\nX-API-Key: {KEY}\r\nX-Other: ").into_bytes();
    invalid_utf8.extend_from_slice(b"\xff\r\nContent-Length: 0\r\n\r\n");
    assert_eq!(fixture.raw(&invalid_utf8, false).await.status, 400);
    let overlarge_head = format!("POST /torrent-reviews HTTP/1.1\r\nX-Pad: {}", "x".repeat(64 * 1024));
    assert_eq!(fixture.raw(overlarge_head.as_bytes(), false).await.status, 400);
    assert!(fixture.inbox().pending().is_none());
    fixture.stop().await;
}

#[tokio::test]
async fn headless_closed_and_dropped_inboxes_reject_review() {
    let source = json!({"source":"https://example.test/file"});
    let fixture = Fixture::start(false, false, Some(KEY)).await;
    assert_error(&fixture.http("/torrent-reviews", Some(KEY), &source.to_string()).await, 503, ReviewError::Unavailable.code());
    let mut rpc = RpcClient::connect(&fixture.directory).await.unwrap();
    assert!(rpc.call("submitTorrentForReview", source.clone()).await.unwrap().unwrap_err().starts_with(ReviewError::Unavailable.code()));
    let cli = fixture.cli(&["torrent", "missing.torrent"]).await;
    assert_eq!(cli.status.code(), Some(1));
    assert!(String::from_utf8(cli.stderr).unwrap().contains(ReviewError::Unavailable.code()));
    assert!(fixture.engine.items().await.is_empty());
    fixture.stop().await;
    for close in [true, false] {
        let mut fixture = Fixture::start(true, false, Some(KEY)).await;
        if close { fixture.inbox().close(); } else { fixture.reviews.take(); }
        assert_error(&fixture.http("/torrent-reviews", Some(KEY), &source.to_string()).await, 503, ReviewError::Unavailable.code());
        let mut rpc = RpcClient::connect(&fixture.directory).await.unwrap();
        assert!(rpc.call("submitTorrentForReview", source.clone()).await.unwrap().unwrap_err().starts_with(ReviewError::Unavailable.code()));
        fixture.stop().await;
    }
}

#[tokio::test]
async fn rpc_exit_closes_the_slot_before_acknowledgement_and_shutdown_drops_partial_reads() {
    let fixture = Fixture::start(true, false, Some(KEY)).await;
    let sender = fixture.inbox().sender();
    sender.submit(TorrentReviewRequest { source: "https://example.test/pending".into() }).unwrap();
    let mut rpc = RpcClient::connect(&fixture.directory).await.unwrap();
    assert_eq!(rpc.call("exit", json!({})).await.unwrap().unwrap(), true);
    assert!(fixture.inbox().pending().is_none());
    assert!(matches!(sender.submit(TorrentReviewRequest { source:"https://example.test/late".into() }), Err(ReviewError::Unavailable)));
    fixture.stop().await;

    let fixture = Fixture::start(true, false, Some(KEY)).await;
    let sender = fixture.inbox().sender();
    let mut streams = Vec::new();
    for bytes in [b"POST /torrent-reviews HTTP/1.1\r\nX-API-Key: ".to_vec(),
        format!("POST /torrent-reviews HTTP/1.1\r\nX-API-Key: {KEY}\r\nContent-Length: 100\r\n\r\n{{").into_bytes()] {
        let mut stream = TcpStream::connect(("127.0.0.1", fixture.http_port)).await.unwrap();
        stream.write_all(&bytes).await.unwrap();
        streams.push(stream);
    }
    let mut stream = TcpStream::connect(("127.0.0.1", fixture.rpc_port)).await.unwrap();
    ws::connect_client(&mut stream, "127.0.0.1", rdm_server::rpc::RPC_PATH).await.unwrap();
    stream.write_all(&[0x81, 0x80]).await.unwrap();
    streams.push(stream);
    fixture.stop().await;
    for mut stream in streams {
        let mut remaining = Vec::new();
        let result = tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut remaining)).await.expect("shutdown left a detached connection");
        assert!(result.is_ok() || result.unwrap_err().kind() == std::io::ErrorKind::ConnectionReset);
    }
    assert!(matches!(sender.submit(TorrentReviewRequest { source:"https://example.test/late".into() }), Err(ReviewError::Unavailable)));
}

#[tokio::test]
async fn cli_process_only_submits_the_validated_source_and_reports_busy_or_invalid() {
    let mut fixture = Fixture::start(true, false, Some(KEY)).await;
    let source = "Metadata pilihan é.torrent";
    let output = fixture.cli(&["torrent", source]).await;
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(serde_json::from_slice::<Value>(&output.stdout).unwrap(), json!({"status":"pendingReview","networkStarted":false}));
    assert_eq!(PathBuf::from(fixture.inbox().pending().unwrap().source), fixture.directory.join(source));
    assert!(!fixture.directory.join(source).exists());
    let output = fixture.cli(&["torrent", "https://example.test/second"]).await;
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8(output.stderr).unwrap().contains(ReviewError::InboxFull.code()));
    fixture.reviews.as_mut().unwrap().take();
    for args in [vec!["torrent"], vec!["torrent", source, "--start"], vec!["torrent", source, "--folder", "target"],
        vec!["torrent", "magnet:?xt=bad"], vec!["torrent", "http://example.test/file.torrent"]] {
        assert_eq!(fixture.cli(&args).await.status.code(), Some(2), "{args:?}");
        assert!(fixture.inbox().pending().is_none());
    }
    let magnet = "magnet:?xt=urn:btih:0123456789012345678901234567890123456789";
    assert!(fixture.cli(&["torrent", magnet]).await.status.success());
    assert_eq!(fixture.inbox().pending().unwrap().source, magnet);
    assert!(fixture.engine.items().await.is_empty());
    fixture.stop().await;
}

#[tokio::test]
async fn http_hls_ingress_rejects_torrent_or_unknown_kinds_before_adding_any_batch_item() {
    let fixture = Fixture::start(true, false, Some(KEY)).await;
    let mut rpc = RpcClient::connect(&fixture.directory).await.unwrap();
    let local = fixture.directory.join("missing.torrent").display().to_string();
    for (kind, link) in [("http", "magnet:?xt=urn:btih:0123456789012345678901234567890123456789"),
        ("hls", local.as_str()), ("http", "ftp://example.test/file"), ("torrent", "https://example.test/file.torrent"),
        ("unknown", "http://example.test/file"), ("hls", "file:///missing.torrent")] {
        let invalid = json!({"type":kind,"link":link});
        let batch = json!({"items":[{"type":"http","link":"http://example.test/valid.bin","suggestedName":"valid.bin"},invalid], "options":{"silentStart":true}});
        assert_eq!(fixture.http("/add", None, &batch.to_string()).await.status, 400, "{kind} {link}");
        assert!(rpc.call("addDownloadByGui", batch).await.unwrap().is_err());
        let task = json!({"downloadSource":invalid,"startDownload":false});
        assert_eq!(fixture.http("/start-headless-download", Some(KEY), &task.to_string()).await.status, 400);
        assert!(rpc.call("addDownload", task).await.unwrap().is_err());
        assert!(fixture.engine.items().await.is_empty());
        assert!(fixture.inbox().pending().is_none());
    }
    let valid = json!({"items":[
        {"type":"http","link":"https://example.test/metadata.torrent","suggestedName":"metadata.torrent"},
        {"type":"hls","link":"http://example.test/list.m3u8","suggestedName":"stream.ts"}],"options":{"silentStart":true}});
    let response = fixture.http("/add", None, &valid.to_string()).await;
    assert_eq!(response.status, 200, "{}", response.body);
    let items = fixture.engine.items().await;
    assert_eq!(items.len(), 2);
    assert_eq!(items.iter().find(|item| item.name == "metadata.torrent").unwrap().kind, DownloadKind::Http);
    assert_eq!(items.iter().find(|item| item.name == "stream.ts").unwrap().kind, DownloadKind::Hls);
    assert!(fixture.inbox().pending().is_none());
    fixture.stop().await;
}

#[tokio::test]
async fn native_host_only_queues_a_browser_torrent_for_review() {
    let fixture = Fixture::start(true, false, None).await;
    let dispatcher = native::AppRpcDispatcher { config_dir: fixture.directory.clone(), default_folder: fixture.directory.join("unused") };
    let magnet = "magnet:?xt=urn:btih:0123456789012345678901234567890123456789";
    let mut errors = Vec::new();
    for link in [magnet, magnet, "http://example.test/file.torrent"] {
        let payload = json!({"items":[{"type":"torrentReview","link":link}],"options":{"silentStart":true}}).to_string();
        let request = json!({"id":"B_torrent","content":{"action":"add","payload":payload}}).to_string();
        let reply = native::handle_bytes(&dispatcher, request.as_bytes()).await.unwrap();
        errors.push(serde_json::from_slice::<Value>(&reply).unwrap()["content"]["isError"].clone());
    }
    assert_eq!(errors, [false, true, true]);
    assert_eq!(fixture.inbox().pending().unwrap().source, magnet);
    assert!(fixture.engine.items().await.is_empty());
    fixture.stop().await;
}
