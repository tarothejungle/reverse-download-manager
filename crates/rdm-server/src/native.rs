//! Native messaging host.
//!
//! Stdio framing: 4-byte unsigned length prefix in
//! **native byte order** (little-endian on Windows/x86) + UTF-8 JSON;
//! host-side maximum 4 MiB (Chrome sends ≤1 MiB, Firefox ≤4 MiB).
//!
//! Message envelope (`NativeMessagingMessage`, camelCase):
//! ```json
//! {"id": "B_<uuid>" | "N_<uuid>",
//!  "content": {"action": "add"|"ping"|null, "isError": false,
//!              "payload": "<JSON-encoded string>"}}
//! ```
//! Requests have `action != null`; responses repeat the request id with
//! `action = null` and an `isError` flag. Error payloads are
//! `{"errorType": "...", "message": "..."}`.
//!
//! Handlers: `ping` → payload `"true"`; `add` →
//! parse the payload as `AddDownloadsFromIntegration` and forward it,
//! replying `"true"`.
//!
//! Requests are forwarded through the JSON RPC client (§ rpc.rs). The host boots the GUI for
//! approved adds and explicit connections. Passive status checks never wake it.

use std::io;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::proto::AddDownloadsRequest;

pub const MAX_MESSAGE: usize = 4 * 1024 * 1024;

/// Reads one framed message: `Ok(Some(bytes))`, `Ok(None)` at clean EOF.
pub async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> io::Result<Option<Vec<u8>>> {
    // Read the length prefix manually: AsyncReadExt::read_exact raises
    // UnexpectedEof even when zero bytes were read, which would turn a clean
    // end-of-stdio (browser closes the pipe) into a transport error.
    let mut len_bytes = [0u8; 4];
    let mut filled = 0;
    while filled < 4 {
        let n = r.read(&mut len_bytes[filled..]).await?;
        if n == 0 {
            if filled == 0 {
                return Ok(None);
            }
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "framing header cut off mid-read",
            ));
        }
        filled += n;
    }
    // Native byte order — LE on Windows/x86.
    let len = u32::from_le_bytes(len_bytes) as usize;
    if len > MAX_MESSAGE {
        return Err(io::Error::other(format!(
            "frame of {len} bytes exceeds host protocol limit"
        )));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).await.map_err(|e| {
        io::Error::new(
            io::ErrorKind::UnexpectedEof,
            format!("truncated frame: {e}"),
        )
    })?;
    Ok(Some(body))
}

pub async fn write_frame<W: AsyncWrite + Unpin>(w: &mut W, body: &[u8]) -> io::Result<()> {
    if body.len() > MAX_MESSAGE {
        return Err(io::Error::other("output frame too large"));
    }
    let len = (body.len() as u32).to_le_bytes();
    w.write_all(&len).await?;
    w.write_all(body).await?;
    w.flush().await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostContent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    #[serde(default)]
    pub is_error: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostMessage {
    pub id: String,
    pub content: HostContent,
}

/// Something able to service host actions. Implemented over the RPC client
/// by `AppRpcDispatcher` (the tests use their own fakes).
pub trait Dispatcher: Send + Sync + 'static {
    fn video_request(&self, _action: String, _params: serde_json::Value) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<serde_json::Value, String>> + Send + '_>> {
        Box::pin(async { Err("Antrean video tidak tersedia.".into()) })
    }
    fn status(
        &self,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<serde_json::Value, String>> + Send + '_>,
    > {
        Box::pin(async { Err("Status aplikasi tidak tersedia.".into()) })
    }
    /// Handle `add` with the parsed request; errors become host errors.
    fn add(
        &self,
        request: AddDownloadsRequest,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + '_>>;
}

fn make_error_reply(host_error: &str, message: &str) -> Vec<u8> {
    // Native id (N_ prefix) for host-generated errors.
    let id = format!("N_{}", uuid::Uuid::new_v4());
    let msg: Option<HostMessage> = Some(HostMessage {
        id,
        content: HostContent {
            action: None,
            is_error: true,
            payload: Some(json!({"errorType": host_error, "message": message}).to_string()),
        },
    });
    serde_json::to_vec(&msg.unwrap()).expect("host error message serializes")
}

/// Handles one request frame and returns the bytes to write back (empty when
/// no reply should be sent).
fn make_success_reply(id: &str, payload: &str) -> Vec<u8> {
    let msg = HostMessage {
        id: id.to_owned(),
        content: HostContent {
            action: None,
            is_error: false,
            payload: Some(payload.to_owned()),
        },
    };
    serde_json::to_vec(&msg).expect("host success message serializes")
}

pub(crate) async fn video_choices(params: &serde_json::Value) -> Result<serde_json::Value, String> {
    use rdm_core::{video_metadata::*, video_probe};
    let url = youtube_page(params["video"].as_str().unwrap_or_default())?;
    let app = std::env::current_exe().map_err(|_| "Lokasi RDM tidak tersedia.")?;
    let exe = video_probe::bundled_executable(app.parent().ok_or("Folder RDM tidak tersedia.")?);
    let data = if params["full"] == true {
        video_probe::probe_full(&exe, &url).await?
    } else {
        video_probe::probe(&exe, &url).await?
    };
    let mut choices = Vec::new();
    if data.mp3_source().is_some() {
        choices.push(json!({"id": MP3, "ext": "mp3", "audio": true}));
    }
    for f in &data.formats {
        let ext = if f.has_audio { f.extension.as_str() } else { "mkv" };
        if !valid_output_extension(ext) || select_format(&data, &f.id, true).is_err() { continue; }
        choices.push(json!({"id": f.id, "ext": ext, "audio": f.audio_only, "height": f.height,
            "kbps": f.kbps, "fps": f.fps, "hdr": f.hdr, "direct": f.direct, "codec": f.codec}));
        if choices.len() >= 200 { break; }
    }
    Ok(json!({"title": data.title, "choices": choices, "more": data.fast_youtube}))
}

pub async fn handle_bytes<D: Dispatcher>(dispatcher: &D, frame: &[u8]) -> Option<Vec<u8>> {
    let request: HostMessage = match serde_json::from_slice(frame) {
        Ok(msg) => msg,
        Err(_) => return Some(make_error_reply("BadMessage", "invalid message JSON")),
    };

    let Some(action) = request.content.action.clone() else {
        // A response frame to an unknown question; ignore per protocol.
        return None;
    };

    match action.as_str() {
        "videoChoices" | "queueVideo" => {
            let params = serde_json::from_str(request.content.payload.as_deref().unwrap_or_default()).unwrap_or_default();
            let result = dispatcher.video_request(action, params).await;
            Some(match result {
                Ok(value) => make_success_reply(&request.id, &value.to_string()),
                Err(error) => make_error_payload(&request.id, error),
            })
        }
        "ping" => Some(make_success_reply(&request.id, "true")),
        "status" | "connect" => Some(match dispatcher.status().await {
            Ok(value) => make_success_reply(&request.id, &value.to_string()),
            Err(error) => make_error_payload(&request.id, error),
        }),
        "chooseFolder" => Some(match choose_folder().await {
            Ok(folder) => make_success_reply(&request.id, &json!({"folder": folder}).to_string()),
            Err(error) => make_error_payload(&request.id, error),
        }),
        // A host without "addForm" refuses it, so the browser keeps the download.
        "add" | "addWithFolder" | "addForm" => {
            let payload = request.content.payload.clone().unwrap_or_default();
            let parsed: Result<AddDownloadsRequest, _> = serde_json::from_str(&payload);
            match parsed {
                Ok(add_request) => match dispatcher.add(add_request).await {
                    Ok(()) => Some(make_success_reply(&request.id, "true")),
                    Err(err) => Some(make_error_payload(&request.id, err)),
                },
                Err(e) => Some(make_error_payload(
                    &request.id,
                    format!("bad add payload: {e}"),
                )),
            }
        }
        other => Some(make_error_payload(
            &request.id,
            format!("unknown action {other:?}"),
        )),
    }
}

fn make_error_payload(request_id: &str, message: String) -> Vec<u8> {
    // Errors reply with the same id and an error payload object.
    // (Host-generated errors without a request id get the N_ prefix.)
    let msg = HostMessage {
        id: request_id.to_owned(),
        content: HostContent {
            action: None,
            is_error: true,
            payload: Some(
                serde_json::to_string(&json!({
                    "errorType": "AddDownloadError",
                    "message": message,
                }))
                .expect("error payload serializes"),
            ),
        },
    };
    serde_json::to_vec(&msg).expect("host error message serializes")
}

/// Serves the host protocol over `r`/`w` until EOF.
pub async fn serve<R, W, D>(r: &mut R, w: &mut W, dispatcher: D) -> io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
    D: Dispatcher,
{
    loop {
        let Some(frame) = read_frame(r).await? else {
            // EOF → clean exit.
            return Ok(());
        };
        if let Some(reply) = handle_bytes(&dispatcher, &frame).await {
            write_frame(w, &reply).await?;
        }
    }
}

/// The real dispatcher: forwards `add` to the running instance over RPC.
pub struct AppRpcDispatcher {
    pub config_dir: std::path::PathBuf,
    pub default_folder: std::path::PathBuf,
}

impl AppRpcDispatcher {
    async fn connect(&self) -> Result<crate::rpc::RpcClient, String> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            match crate::rpc::RpcClient::connect(&self.config_dir).await {
                Ok(client) => return Ok(client),
                Err(e) if std::time::Instant::now() >= deadline => return Err(format!("cannot reach running instance: {e}")),
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(200)).await,
            }
        }
    }
}

impl Dispatcher for AppRpcDispatcher {
    fn video_request(&self, action: String, params: serde_json::Value) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<serde_json::Value, String>> + Send + '_>> {
        Box::pin(async move {
            self.connect().await?.call(&action, params).await.map_err(|e| e.to_string())?
        })
    }
    fn status(
        &self,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<serde_json::Value, String>> + Send + '_>,
    > {
        Box::pin(async move {
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                let mut client = self.connect().await?;
                client
                    .call("getDownloadDefaults", json!(null))
                    .await
                    .map_err(|e| e.to_string())?
            })
            .await
            .map_err(|_| "Pemeriksaan koneksi RDM melewati batas waktu.".to_string())?
        })
    }
    fn add(
        &self,
        request: AddDownloadsRequest,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(async move {
            let mut client = self.connect().await?;
            let envelope = match request {
                AddDownloadsRequest::Envelope(env) => env,
                AddDownloadsRequest::Bare(items) => crate::proto::AddDownloadsFromIntegration {
                    items,
                    options: Default::default(),
                },
            };
            if let [item] = envelope.items.as_slice() {
                if item.kind == "videoReview" {
                    if !item.headers.is_empty() { return Err("Sesi browser tidak didukung untuk video.".into()); }
                    rdm_core::video_metadata::validate_page_url(&item.link).map_err(str::to_owned)?;
                    return match client.call("reviewVideoPage", json!(item.link)).await {
                        Ok(Ok(_)) => Ok(()),
                        Ok(Err(e)) => Err(e),
                        Err(e) => Err(e.to_string()),
                    };
                }
            }
            if let [item] = envelope.items.as_slice() {
                if item.kind == "torrentReview" {
                    // The app asks before it reads metadata or contacts peers.
                    return match client.call("submitTorrentForReview", json!({"source": item.link})).await {
                        Ok(Ok(_)) => Ok(()),
                        Ok(Err(e)) => Err(e.split_once(": ").map_or(e.clone(), |(_, text)| text.to_owned())),
                        Err(e) => Err(e.to_string()),
                    };
                }
            }
            let params = match serde_json::to_value(&envelope) {
                Ok(params) => params,
                Err(e) => return Err(format!("serializing add request: {e}")),
            };
            if envelope.options.folder.is_some() {
                // Older apps ignore unknown options; require the new capability
                // before sending so a custom destination cannot silently vanish.
                match client.call("getDownloadDefaults", json!(null)).await {
                    Ok(Ok(value)) if value["connected"] == true => {}
                    _ => return Err("Perbarui aplikasi RDM untuk memilih folder tujuan.".into()),
                }
            }
            match client.call("addDownloadByGui", params).await {
                Ok(Ok(_)) => Ok(()),
                Ok(Err(e)) => Err(e),
                Err(e) => Err(e.to_string()),
            }
        })
    }
}

async fn choose_folder() -> Result<Option<String>, String> {
    #[cfg(windows)]
    {
        let output = folder_picker_command()
            .output()
            .await
            .map_err(|e| format!("Dialog folder gagal dibuka: {e}"))?;
        if !output.status.success() {
            return Err("Dialog folder gagal. Masukkan path folder secara manual.".into());
        }
        serde_json::from_slice(&output.stdout)
            .map_err(|_| "Balasan dialog folder tidak valid.".into())
    }
    #[cfg(not(windows))]
    {
        Err("Masukkan path folder secara manual pada sistem ini.".into())
    }
}

#[cfg(windows)]
fn folder_picker_command() -> tokio::process::Command {
    // Fixed script: no user-controlled text is interpolated into PowerShell.
    let powershell = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
    )
    .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut command = tokio::process::Command::new(powershell);
    command
        .creation_flags(0x08000000)
        // PowerShell 7 module paths break Windows PowerShell's built-in modules.
        .env_remove("PSModulePath")
        .kill_on_drop(true)
        .args([
            "-NoProfile",
            "-STA",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName System.Windows.Forms
$owner = [Windows.Forms.Form]::new()
$owner.TopMost = $true
$dialog = [Windows.Forms.FolderBrowserDialog]::new()
$dialog.Description = 'Pilih folder tujuan unduhan RDM'
try {
    if ($dialog.ShowDialog($owner) -eq [Windows.Forms.DialogResult]::OK) {
        ConvertTo-Json -InputObject $dialog.SelectedPath -Compress
    } else { 'null' }
} finally { $dialog.Dispose(); $owner.Dispose() }
"#,
        ])
        .stdin(std::process::Stdio::null());
    command
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn folder_picker_removes_only_the_child_module_path() {
        let inherited = std::env::var_os("PSModulePath");
        let command = super::folder_picker_command();
        let command = command.as_std();
        let changes: Vec<_> = command.get_envs().collect();
        assert_eq!(changes, vec![(std::ffi::OsStr::new("PSModulePath"), None)]);
        assert_eq!(std::env::var_os("PSModulePath"), inherited);
        let arguments: Vec<_> = command.get_args().collect();
        assert!(arguments.contains(&std::ffi::OsStr::new("-STA")));
        assert!(arguments.contains(&std::ffi::OsStr::new("-NoProfile")));
        assert!(std::path::Path::new(command.get_program())
            .ends_with("System32/WindowsPowerShell/v1.0/powershell.exe"));
    }
}
