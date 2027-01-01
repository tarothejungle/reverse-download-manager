//! Loopback integration HTTP server.
//!
//! Endpoints:
//! | method | path                       | auth        | response |
//! |--------|----------------------------|-------------|----------|
//! | POST   | /add                       | optional    | 200 "OK" |
//! | GET    | /queues                    | optional    | 200 main queue list |
//! | POST   | /ping                      | optional    | 200 "pong" |
//! | POST   | /start-headless-download   | **required**| 200 "OK" |
//! | POST   | /torrent-reviews           | **required**| 202 pending review (GUI only) |
//!
//! Auth is the `X-API-Key` header. When
//! `auth_enforced` is false the optional endpoints are open; the headless
//! and torrent-review endpoints are ALWAYS key-checked, even when auth is
//! disabled. Bind address is always `127.0.0.1`.

use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

use rdm_core::{DownloadEngine, NewDownload};

use crate::proto::{AddDownloadsRequest, ApiQueueModel, DownloadCredentials, NewDownloadTask};
use crate::torrent_review::{ReviewError, TorrentReviewRequest, TorrentReviewSender, MAX_REVIEW_BODY_BYTES};

const MAX_HEAD_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 1024 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
pub struct IntegrationConfig {
    /// 0 lets the OS pick an ephemeral port.
    pub port: u16,
    /// The API key; required for `/start-headless-download`, `/torrent-reviews`, and every
    /// endpoint when `auth_enforced`.
    pub api_key: Option<String>,
    /// The `apiAuthEnabled` setting (auth-optional vs auth-enforced).
    pub auth_enforced: bool,
}

pub struct IntegrationApi {
    pub engine: DownloadEngine,
    /// Fallback destination folder when a request omits one.
    pub default_folder: PathBuf,
    pub cfg: IntegrationConfig,
    pub torrent_reviews: Option<TorrentReviewSender>,
}

fn api_key_valid(key: &Option<String>) -> bool {
    // A usable key is non-blank.
    key.as_deref()
        .map(|k| !k.trim().is_empty())
        .unwrap_or(false)
}

pub enum Auth {
    Optional,
    Required,
}

impl IntegrationApi {
    fn check_auth(&self, headers: &HashMap<String, String>, required: bool) -> bool {
        let key_ok = api_key_valid(&self.cfg.api_key)
            && headers
                .get("x-api-key")
                .map(|v| v == self.cfg.api_key.as_deref().unwrap_or_default())
                .unwrap_or(false);
        if required {
            return key_ok;
        }
        if !self.cfg.auth_enforced {
            return true; // auth-optional and enforcement off: open
        }
        key_ok
    }
}

type RouteFn =
    fn(&IntegrationApi, Vec<u8>) -> Pin<Box<dyn Future<Output = (u16, String)> + Send + '_>>;

struct Route {
    method: &'static str,
    path: &'static str,
    auth: Auth,
    handler: RouteFn,
    max_body: usize,
}

async fn read_head(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        if stream.read(&mut byte).await? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        head.push(byte[0]);
        if head.ends_with(b"\r\n\r\n") {
            return Ok(head);
        }
        if head.len() >= MAX_HEAD_BYTES {
            return Err(io::Error::other("request head too large"));
        }
    }
}

async fn handle_connection(api: Arc<IntegrationApi>, mut stream: TcpStream, shutdown: CancellationToken) {
    let head = tokio::select! {
        biased;
        _ = shutdown.cancelled() => return,
        result = tokio::time::timeout(READ_TIMEOUT, read_head(&mut stream)) => match result {
            Ok(Ok(head)) => head,
            _ => { let _ = respond(&mut stream, 400, "invalid or incomplete request head").await; return; }
        },
    };
    let text = match std::str::from_utf8(&head) {
        Ok(text) => text,
        Err(_) => { let _ = respond(&mut stream, 400, "invalid request head").await; return; }
    };
    let mut lines = text.split("\r\n");
    let parts: Vec<_> = lines.next().unwrap_or_default().split(' ').collect();
    let [method, path, version] = parts.as_slice() else {
        let _ = respond(&mut stream, 400, "invalid request line").await;
        return;
    };
    if !matches!(*version, "HTTP/1.0" | "HTTP/1.1") || method.is_empty() || path.is_empty() {
        let _ = respond(&mut stream, 400, "invalid request line").await;
        return;
    }

    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() { break; }
        let Some((key, value)) = line.split_once(':') else {
            let _ = respond(&mut stream, 400, "invalid header").await;
            return;
        };
        if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
            || value.chars().any(|value| value.is_control() && value != '\t')
            || headers.insert(key.to_ascii_lowercase(), value.trim().to_owned()).is_some()
        {
            let _ = respond(&mut stream, 400, "invalid or duplicate header").await;
            return;
        }
    }

    let routes: &[Route] = &[
        Route {
            method: "POST",
            path: "/add",
            auth: Auth::Optional,
            handler: h_add,
            max_body: MAX_BODY_BYTES,
        },
        Route {
            method: "GET",
            path: "/queues",
            auth: Auth::Optional,
            handler: h_queues,
            max_body: MAX_BODY_BYTES,
        },
        Route {
            method: "POST",
            path: "/ping",
            auth: Auth::Optional,
            handler: h_ping,
            max_body: MAX_BODY_BYTES,
        },
        Route {
            method: "POST",
            path: "/start-headless-download",
            auth: Auth::Required,
            handler: h_start_headless,
            max_body: MAX_BODY_BYTES,
        },
        Route {
            method: "POST",
            path: "/torrent-reviews",
            auth: Auth::Required,
            handler: h_torrent_review,
            max_body: MAX_REVIEW_BODY_BYTES,
        },
    ];

    let Some(route) = routes.iter().find(|r| r.method == *method && r.path == *path) else {
        let _ = respond(&mut stream, 404, "not found").await;
        return;
    };

    if !api.check_auth(&headers, matches!(route.auth, Auth::Required)) {
        // Unauthorized: 401 with an empty body.
        let _ = respond(&mut stream, 401, "").await;
        return;
    }

    // Route, auth and framing are checked before allocating or waiting for a body.
    if headers.contains_key("transfer-encoding") {
        let _ = respond(&mut stream, 400, "transfer-encoding is not supported").await;
        return;
    }
    let content_length = match headers.get("content-length") {
        Some(value) if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) => match value.parse::<usize>() {
            Ok(length) => length,
            Err(_) => { let _ = respond(&mut stream, 400, "invalid content-length").await; return; }
        },
        None if route.path != "/torrent-reviews" => 0,
        _ => { let _ = respond(&mut stream, 400, "content-length is required and must be a nonnegative integer").await; return; }
    };
    if content_length > route.max_body {
        let _ = respond(&mut stream, 413, "request body exceeds the endpoint limit").await;
        return;
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        let complete = tokio::select! {
            biased;
            _ = shutdown.cancelled() => return,
            result = tokio::time::timeout(READ_TIMEOUT, stream.read_exact(&mut body)) => matches!(result, Ok(Ok(_))),
        };
        if !complete {
            // A cancelled read_exact is never resumed; this connection is closed.
            let _ = respond(&mut stream, 400, "invalid or incomplete request body").await;
            return;
        }
    }
    if shutdown.is_cancelled() { return; }
    let (status, body) = (route.handler)(&api, body).await;
    let content_type = if route.path == "/torrent-reviews" { "application/json" } else { "text/plain; charset=utf-8" };
    let _ = respond_with_type(&mut stream, status, &body, content_type).await;
}

async fn respond(stream: &mut TcpStream, status: u16, body: &str) -> io::Result<()> {
    respond_with_type(stream, status, body, "text/plain; charset=utf-8").await
}

async fn respond_with_type(stream: &mut TcpStream, status: u16, body: &str, content_type: &str) -> io::Result<()> {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        409 => "Conflict",
        413 => "Content Too Large",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Unknown",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nContent-Type: {content_type}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    tokio::time::timeout(Duration::from_secs(2), async {
        stream.write_all(response.as_bytes()).await?;
        stream.shutdown().await
    }).await.map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

fn h_torrent_review(api: &IntegrationApi, body: Vec<u8>) -> Pin<Box<dyn Future<Output = (u16, String)> + Send + '_>> {
    Box::pin(async move {
        let result = (|| {
            let request: TorrentReviewRequest = serde_json::from_slice(&body).map_err(|_| ReviewError::InvalidSource)?;
            request.validate()?;
            api.torrent_reviews.as_ref().ok_or(ReviewError::Unavailable)?.submit(request)
        })();
        match result {
            Ok(receipt) => (202, serde_json::to_string(&receipt).expect("review receipt serializes")),
            Err(error) => {
                let status = match error { ReviewError::InvalidSource => 400, ReviewError::InboxFull => 409, ReviewError::Unavailable => 503 };
                (status, serde_json::json!({"error":{"code":error.code(), "message":error.message()}}).to_string())
            }
        }
    })
}

fn h_ping(
    _api: &IntegrationApi,
    _body: Vec<u8>,
) -> Pin<Box<dyn Future<Output = (u16, String)> + Send + '_>> {
    Box::pin(async move { (200, "pong".to_owned()) })
}

/// `POST /add`: parse envelope-or-bare-array, enqueue each item into the
/// engine. There is no GUI here, so it always adds headlessly.
fn h_add(
    api: &IntegrationApi,
    body: Vec<u8>,
) -> Pin<Box<dyn Future<Output = (u16, String)> + Send + '_>> {
    Box::pin(async move {
        let req: AddDownloadsRequest = match serde_json::from_slice(&body) {
            Ok(req) => req,
            Err(e) => return (400, e.to_string()),
        };
        let (items, options) = req.into_parts();
        for item in &items {
            if let Err(error) = item.download_kind() { return (400, error.into()); }
        }
        for credentials in items {
            let new = match to_new_download(
                &credentials,
                None,
                None,
                !options.silent_start,
                &api.default_folder,
            ) { Ok(new) => new, Err(error) => return (400, error.into()) };
            if let Err(e) = api.engine.add(new).await {
                return (500, format!("adding {}: {e}", credentials.link));
            }
        }
        (200, "OK".to_owned())
    })
}

/// One shared main queue, using the existing integration wire model.
fn h_queues(
    _api: &IntegrationApi,
    _body: Vec<u8>,
) -> Pin<Box<dyn Future<Output = (u16, String)> + Send + '_>> {
    Box::pin(async move {
        (
            200,
            serde_json::to_string(&[ApiQueueModel {
                id: 1,
                name: "Antrean utama".into(),
            }])
            .expect("queue serializes"),
        )
    })
}

/// Always key-checked. Creates the download immediately; starts it when
/// admitted by `startDownload`/`queueId`; `startQueue` enables the shared queue.
fn h_start_headless(
    api: &IntegrationApi,
    body: Vec<u8>,
) -> Pin<Box<dyn Future<Output = (u16, String)> + Send + '_>> {
    Box::pin(async move {
        let task: NewDownloadTask = match serde_json::from_slice(&body) {
            Ok(t) => t,
            Err(e) => return (400, e.to_string()),
        };
        if task.queue_id.is_some_and(|id| id != 1) {
            return (400, "unknown queue; main queue ID is 1".into());
        }
        let new = match to_new_download(
            &task.download_source,
            task.name.as_deref(),
            task.folder.as_deref(),
            task.start_download || task.queue_id == Some(1) || task.start_queue,
            &api.default_folder,
        ) { Ok(new) => new, Err(error) => return (400, error.into()) };
        match api.engine.add(new).await {
            Ok(_id) => {
                if task.start_queue {
                    if let Err(error) = api.engine.start_queue().await {
                        return (500, error.to_string());
                    }
                }
                (200, "OK".to_owned())
            }
            Err(e) => (500, format!("adding {}: {e}", task.download_source.link)),
        }
    })
}

fn to_new_download(
    credentials: &DownloadCredentials,
    name: Option<&str>,
    folder: Option<&str>,
    start: bool,
    default_folder: &PathBuf,
) -> Result<NewDownload, &'static str> {
    let kind = credentials.download_kind()?;
    if credentials.form.is_some() {
        return Err("Unduhan formulir hanya diterima dari ekstensi browser.");
    }
    Ok(NewDownload {
        url: credentials.link.clone(),
        // Fall back to the app default download folder.
        folder: folder
            .map(PathBuf::from)
            .unwrap_or_else(|| default_folder.clone()),
        name: name
            .map(|n| n.to_owned())
            .or_else(|| credentials.suggested_name.clone()),
        headers: credentials
            .headers
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        kind,
        start,
    })
}

/// Serves on an already-bound listener until `shutdown` fires.
pub async fn serve(
    api: Arc<IntegrationApi>,
    listener: TcpListener,
    shutdown: CancellationToken,
) -> io::Result<()> {
    let mut connections = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => break,
            _ = connections.join_next(), if !connections.is_empty() => {},
            accepted = listener.accept(), if connections.len() < 64 => {
                let Ok((stream, _)) = accepted else { continue };
                let api = api.clone();
                connections.spawn(handle_connection(api, stream, shutdown.clone()));
            }
        }
    }
    while connections.join_next().await.is_some() {}
    Ok(())
}
