//! Single-instance RPC over `ws://127.0.0.1:<port>/single-instance`.
//!
//! Plain JSON request/response protocol:
//!
//! request : {"id": <number|string|null>, "method": "<name>", "params": {..}}
//! reply   : {"id": ..., "result": <json>} | {"id": ..., "error": "<msg>"}
//!
//! Methods:
//! - `isReady() -> true`
//! - `exit() -> true`           (shuts the instance down)
//! - `getIntegrationPort() -> port | -1 disabled | -2 unknown`
//! - `showUserThatAppIsRunning() -> true`
//! - `addDownloadByGui(AddDownloadsFromIntegration) -> "OK"`
//! - `addDownload(NewDownloadTask) -> id`
//! - `pauseDownload({ids}) -> true`
//! - `resumeDownload({ids}) -> true`
//! - `removeDownload({ids, alsoRemoveFile}) -> true`
//! - `showDownload({ids}) -> [ShowDownloadIpc]`
//! - `watchDownload({ids})`     → not implemented (push flows need the GUI)
//! - `listQueues() -> [{id: 1, name: "Antrean utama"}]`
//! - `submitTorrentForReview({source}) -> {status: "pendingReview", networkStarted: false}` (GUI only)

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt as _;
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

use rdm_core::{DownloadEngine, DownloadStatus, NewDownload};

use crate::lock;
use crate::proto::{AddDownloadsRequest, ShowDownloadIpc};
use crate::torrent_review::{ReviewError, TorrentReviewRequest, TorrentReviewSender};
use crate::ws;

pub const RPC_PATH: &str = "/single-instance";

/// `getIntegrationPort` replies when there is no usable port.
pub const INTEGRATION_DISABLED: i32 = -1;
pub const INTEGRATION_UNKNOWN: i32 = -2;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewRpcRequest {
    #[serde(default, rename = "id")]
    _id: Value,
    #[serde(rename = "method")]
    _method: String,
    params: TorrentReviewRequest,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ShowDownloadParams {
    #[serde(default)]
    pub ids: Vec<u64>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RemoveDownloadParams {
    #[serde(default)]
    pub ids: Vec<u64>,
    #[serde(default)]
    pub also_remove_file: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct IdParams {
    #[serde(default)]
    pub ids: Vec<u64>,
}

/// Shared state of one running instance's RPC endpoint.
pub struct RpcServerApi {
    pub engine: DownloadEngine,
    pub default_folder: PathBuf,
    /// Bound integration port; `-1` disabled, actual port otherwise. Shared
    /// so the GUI (or headless binary) and the RPC handler observe the same
    /// value; `Arc` because the same atomic updates the GUI status bar.
    pub integration_port: Arc<AtomicI32>,
    /// Set when `exit()` is called.
    pub exit: CancellationToken,
    pub config_dir: PathBuf,
    pub torrent_reviews: Option<TorrentReviewSender>,
}

impl RpcServerApi {
    pub fn set_integration_port(&self, port: Option<u16>) {
        self.integration_port.store(
            port.map(|p| p as i32).unwrap_or(INTEGRATION_DISABLED),
            Ordering::SeqCst,
        );
    }
    pub fn get_integration_port(&self) -> i32 {
        self.integration_port.load(Ordering::SeqCst)
    }
}

async fn dispatch(api: Arc<RpcServerApi>, method: &str, params: Value) -> Result<Value, String> {
    match method {
        "videoChoices" => crate::native::video_choices(&params).await,
        "queueVideo" => {
            use rdm_core::{video_metadata, video_output, ConflictPolicy, DownloadKind};
            let url = video_metadata::youtube_page(params["video"].as_str().unwrap_or_default())?;
            let format = params["id"].as_str().ok_or("Pilih format.")?;
            let ext = params["ext"].as_str().ok_or("Pilih format.")?;
            if !video_metadata::valid_output_extension(ext) || (format == video_metadata::MP3 && ext != "mp3") {
                return Err("Format hasil tidak valid.".into());
            }
            let title = params["title"].as_str().filter(|s| s.len() <= 960).ok_or("Judul tidak valid.")?;
            let name = format!("{}.{ext}", video_output::suggested_stem(title));
            let req = NewDownload { url, name: Some(name), folder: api.default_folder.clone(),
                headers: Default::default(), kind: DownloadKind::Video, start: true };
            let id = api.engine.add_video(req, format.to_owned(), ConflictPolicy::Numbered).await.map_err(|e| e.to_string())?;
            Ok(json!({"queued": id}))
        }
        "reviewVideoPage" => {
            if api.torrent_reviews.is_none() || api.exit.is_cancelled() { return Err("Buka aplikasi RDM terlebih dahulu.".into()); }
            api.engine.review_video(from_params(params)?)?;
            Ok(json!(true))
        }
        "isReady" | "awaitReady" | "showUserThatAppIsRunning" => Ok(json!(true)),
        "exit" => {
            if let Some(sender) = &api.torrent_reviews { sender.close(); }
            api.exit.cancel();
            Ok(json!(true))
        }
        "getIntegrationPort" => Ok(json!(api.get_integration_port())),
        "getDownloadDefaults" => Ok(json!({"connected": true, "defaultFolder": api.default_folder})),

        "submitTorrentForReview" => {
            let request: TorrentReviewRequest = serde_json::from_value(params)
                .map_err(|_| ReviewError::InvalidSource.to_string())?;
            request.validate().map_err(|error| error.to_string())?;
            if api.exit.is_cancelled() { return Err(ReviewError::Unavailable.to_string()); }
            let sender = api.torrent_reviews.as_ref().ok_or_else(|| ReviewError::Unavailable.to_string())?;
            let receipt = sender.submit(request).map_err(|error| error.to_string())?;
            Ok(serde_json::to_value(receipt).expect("review receipt serializes"))
        }

        "addDownloadByGui" => {
            let req: AddDownloadsRequest = from_params(params)?;
            // Headless: add every item; start unless silentStart.
            let (items, options) = req.into_parts();
            for item in &items { item.download_kind()?; }
            let folder = match options.folder.as_deref().filter(|value| !value.trim().is_empty()) {
                Some(value) => {
                    let path = PathBuf::from(value);
                    if value.len() > 32767 || value.chars().any(char::is_control) || !path.is_absolute() {
                        return Err("Folder tujuan harus berupa path absolut yang valid.".into());
                    }
                    if path.exists() && !path.is_dir() {
                        return Err("Tujuan bukan folder.".into());
                    }
                    path
                }
                None => api.default_folder.clone(),
            };
            let mut errors = Vec::new();
            for credentials in items {
                let new = NewDownload {
                    url: credentials.link.clone(),
                    folder: folder.clone(),
                    name: credentials.suggested_name.clone(),
                    headers: credentials
                        .headers
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect(),
                    kind: credentials.download_kind()?,
                    start: !options.silent_start,
                };
                let policy = match credentials.conflict_policy.as_deref() {
                    Some("numbered") => rdm_core::ConflictPolicy::Numbered,
                    Some("replace") => rdm_core::ConflictPolicy::Replace,
                    _ => rdm_core::ConflictPolicy::Reject,
                };
                if let Some(form) = credentials.form {
                    let id = api.engine.add_form(new, form, policy).await.map_err(|e| e.to_string())?;
                    form_answered(&api.engine, id).await?;
                    continue;
                }
                if let Err(e) = api.engine.add_with_policy(new, policy).await {
                    errors.push(format!("{}: {e}", credentials.link));
                }
            }
            if errors.is_empty() {
                Ok(json!("OK"))
            } else {
                Err(errors.join("; "))
            }
        }
        "addDownload" => {
            let task: crate::proto::NewDownloadTask = from_params(params)?;
            let kind = task.download_source.download_kind()?;
            if task.queue_id.is_some_and(|id| id != 1) {
                return Err("unknown queue; main queue ID is 1".into());
            }
            if task.download_source.form.is_some() {
                return Err("Unduhan formulir hanya diterima dari ekstensi browser.".into());
            }
            let start_queue = task.start_queue;
            let new = NewDownload {
                url: task.download_source.link.clone(),
                folder: task
                    .folder
                    .map(PathBuf::from)
                    .unwrap_or_else(|| api.default_folder.clone()),
                name: task.name.or(task.download_source.suggested_name.clone()),
                headers: task
                    .download_source
                    .headers
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
                kind,
                start: task.start_download || task.queue_id == Some(1) || start_queue,
            };
            let id = api.engine.add(new).await.map_err(|e| e.to_string())?;
            if start_queue {
                api.engine.start_queue().await.map_err(|e| e.to_string())?;
            }
            Ok(json!(id))
        }
        "pauseDownload" => {
            let p: IdParams = from_params(params)?;
            for id in &p.ids {
                api.engine
                    .pause_checked(*id)
                    .await
                    .map_err(|e| e.to_string())?;
            }
            Ok(json!(true))
        }
        "resumeDownload" => {
            let p: IdParams = from_params(params)?;
            for id in &p.ids {
                if let Err(e) = api.engine.start(*id).await {
                    return Err(format!("resume {id}: {e}"));
                }
            }
            Ok(json!(true))
        }
        "removeDownload" => {
            let p: RemoveDownloadParams = from_params(params)?;
            for id in &p.ids {
                api.engine
                    .remove(*id, p.also_remove_file)
                    .await
                    .map_err(|e| format!("remove {id}: {e}"))?;
            }
            Ok(json!(true))
        }
        "showDownload" => {
            let p: ShowDownloadParams = from_params(params)?;
            let mut out = Vec::new();
            // Empty ids means "list all" (CLI `list` uses this).
            let ids: Vec<u64> = if p.ids.is_empty() {
                api.engine.items().await.iter().map(|i| i.id).collect()
            } else {
                p.ids
            };
            for id in &ids {
                if let Some(item) = api.engine.item(*id).await {
                    let progress = api.engine.progress(*id);
                    let percent = item.size.zip(progress).map(|(size, p)| {
                        ((p.downloaded.min(size) as f64 / size as f64) * 100.0) as i64
                    });
                    let status = match item.status {
                        DownloadStatus::Paused => "Paused",
                        DownloadStatus::Queued => "Queued",
                        DownloadStatus::Downloading => "Downloading",
                        DownloadStatus::Completed => "Finished",
                        DownloadStatus::Error => "Error",
                    };
                    out.push(ShowDownloadIpc {
                        name: item.name,
                        folder: item.folder.display().to_string(),
                        id: item.id,
                        percent,
                        status: status.to_owned(),
                    });
                }
            }
            Ok(serde_json::to_value(&out).expect("ShowDownloadIpc serializes"))
        }
        "listQueues" => Ok(json!([{"id": 1, "name": "Antrean utama"}])),
        "getQueue" => {
            Ok(serde_json::to_value(api.engine.queue().await).map_err(|e| e.to_string())?)
        }
        "startQueue" => {
            api.engine.start_queue().await.map_err(|e| e.to_string())?;
            Ok(json!(true))
        }
        "pauseQueue" => {
            api.engine.pause_queue().await;
            Ok(json!(true))
        }
        "configureQueue" => {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Limits {
                max_active: u32,
                default_threads: u32,
            }
            let limits: Limits = from_params(params)?;
            api.engine
                .configure_queue(limits.max_active, limits.default_threads)
                .await
                .map_err(|e| e.to_string())?;
            Ok(json!(true))
        }
        "reorderQueue" => {
            #[derive(Deserialize)]
            struct Order {
                order: Vec<u64>,
            }
            let order: Order = from_params(params)?;
            api.engine
                .reorder_queue(order.order)
                .await
                .map_err(|e| e.to_string())?;
            Ok(json!(true))
        }
        "setConnections" => {
            #[derive(Deserialize)]
            struct Connections {
                id: u64,
                threads: Option<u32>,
            }
            let next: Connections = from_params(params)?;
            api.engine
                .set_connections(next.id, next.threads)
                .await
                .map_err(|e| e.to_string())?;
            Ok(json!(true))
        }

        // watchDownload: server-push flows require the GUI; not implemented.
        "watchDownload" => Err("watchDownload requires the GUI (not implemented)".to_owned()),
        other => Err(format!("unknown method {other:?}")),
    }
}

/// Waits until the server really sends the file. The browser holds its own copy until
/// then, so a refused form is removed here and the browser continues.
async fn form_answered(engine: &DownloadEngine, id: u64) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(45);
    let error = loop {
        let Some(item) = engine.item(id).await else {
            break "Unduhan dihapus sebelum server menjawab.".to_owned();
        };
        let started = engine.progress(id).is_some_and(|p| p.downloaded > 0);
        match item.status {
            DownloadStatus::Completed => return Ok(()),
            DownloadStatus::Downloading if started => return Ok(()),
            DownloadStatus::Error => break item.last_error.unwrap_or_else(|| "Unduhan gagal.".into()),
            _ if tokio::time::Instant::now() >= deadline => {
                break "Server atau antrean RDM belum menjawab dalam 45 detik.".to_owned();
            }
            _ => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    };
    let _ = engine.remove(id, true).await;
    Err(error)
}

fn from_params<T: DeserializeOwned>(params: Value) -> Result<T, String> {
    serde_json::from_value(params).map_err(|e| format!("bad params: {e}"))
}

/// Runs the RPC server on an already-bound listener until `shutdown`.
pub async fn serve(
    api: Arc<RpcServerApi>,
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
                connections.spawn(handle_connection(api.clone(), stream, shutdown.clone()));
            }
        }
    }
    if let Some(sender) = &api.torrent_reviews { sender.close(); }
    drop(listener);
    while connections.join_next().await.is_some() {}
    Ok(())
}

async fn write_reply(stream: &mut TcpStream, reply: Value) -> bool {
    matches!(tokio::time::timeout(Duration::from_secs(2), ws::write_message(stream, &reply.to_string())).await, Ok(Ok(())))
}

async fn handle_connection(api: Arc<RpcServerApi>, mut stream: TcpStream, shutdown: CancellationToken) {
    let path = tokio::select! {
        biased;
        _ = shutdown.cancelled() => return,
        result = tokio::time::timeout(Duration::from_secs(10), ws::accept_server(&mut stream)) => match result {
            Ok(Ok(path)) => path,
            _ => return,
        },
    };
    if path.trim_end_matches('/') != RPC_PATH { return; }
    loop {
        // On cancellation the partially read frame is dropped with its connection, never resumed.
        let text = tokio::select! {
            biased;
            _ = shutdown.cancelled() => return,
            result = ws::read_message(&mut stream) => match result {
                Ok(Some(text)) => text,
                _ => return,
            },
        };
        if shutdown.is_cancelled() { return; }
        let request: Value = match serde_json::from_str(&text) {
            Ok(request) => request,
            Err(error) => {
                if !write_reply(&mut stream, json!({"id": null, "error": format!("bad request: {error}")})).await { return; }
                continue;
            }
        };
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let method = request.get("method").and_then(Value::as_str).unwrap_or_default();
        let result = if method == "submitTorrentForReview" {
            // Reparse the wire text so duplicate source fields cannot disappear into a JSON Value.
            match serde_json::from_str::<ReviewRpcRequest>(&text) {
                Ok(request) => dispatch(api.clone(), method, serde_json::to_value(request.params).expect("review request serializes")).await,
                Err(_) => Err(ReviewError::InvalidSource.to_string()),
            }
        } else {
            dispatch(api.clone(), method, request.get("params").cloned().unwrap_or(json!({}))).await
        };
        let reply = match result {
            Ok(result) => json!({"id": id, "result": result}),
            Err(error) => json!({"id": id, "error": error}),
        };
        if !write_reply(&mut stream, reply).await { return; }
        if api.exit.is_cancelled() {
            let _ = stream.shutdown().await;
            return;
        }
    }
}

/// Binds an ephemeral loopback port for the RPC endpoint.
pub async fn bind() -> io::Result<TcpListener> {
    Ok(TcpListener::bind(("127.0.0.1", 0)).await?)
}

/// RPC client used by the CLI and the native-messaging host. Connects to a
/// running instance via the `app.port` file.
pub struct RpcClient {
    stream: TcpStream,
    next_id: u64,
}

pub fn port_of(config_dir: &std::path::Path) -> io::Result<Option<u16>> {
    lock::read_port(config_dir)
}

impl RpcClient {
    pub async fn connect(config_dir: &std::path::Path) -> io::Result<Self> {
        let port = port_of(config_dir)?
            .ok_or_else(|| io::Error::other("no running instance (app.port missing)"))?;
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await?;
        ws::connect_client(&mut stream, "127.0.0.1", RPC_PATH).await?;
        Ok(RpcClient { stream, next_id: 0 })
    }

    /// Calls `method`; `Err(text)` on transport failure is io::Error, RPC
    /// errors come back as `Ok(Err(text))`.
    pub async fn call(&mut self, method: &str, params: Value) -> io::Result<Result<Value, String>> {
        self.next_id += 1;
        let id = self.next_id;
        let request = json!({"id": id, "method": method, "params": params});
        ws::write_message(&mut self.stream, &request.to_string()).await?;
        loop {
            let Some(text) = ws::read_message(&mut self.stream).await? else {
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "rpc server closed",
                ));
            };
            let reply: Value = serde_json::from_str(&text)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            // Ignore replies for other ids (none today, but robust).
            let reply_id = reply.get("id").and_then(|v| v.as_u64());
            if reply_id != Some(id) {
                continue;
            }
            if let Some(error) = reply.get("error") {
                return Ok(Err(error.as_str().unwrap_or_default().to_owned()));
            }
            return Ok(Ok(reply.get("result").cloned().unwrap_or(Value::Null)));
        }
    }
}
