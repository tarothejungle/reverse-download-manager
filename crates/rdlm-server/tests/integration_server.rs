//! Integration-server tests: REST endpoints, auth semantics, the JSON RPC
//! surface, the single-instance lock, and the native-messaging framing.

mod support;

use std::path::PathBuf;
use std::sync::atomic::AtomicI32;
use std::sync::Arc;
use std::time::Duration;

use rdlm_core::{DownloadEngine, DownloadKind, DownloadStatus, EngineConfig};
use rdlm_server::http_int::{IntegrationApi, IntegrationConfig};
use rdlm_server::lock;
use rdlm_server::native::{self, Dispatcher};
use rdlm_server::proto::{AddDownloadsFromIntegration, DownloadCredentials};
use rdlm_server::rpc::{RpcClient, RpcServerApi};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

struct TestApp {
    engine: DownloadEngine,
    config_dir: PathBuf,
    http_port: u16,
    rpc_port: u16,
    shutdown: CancellationToken,
    api_key: String,
}

// ------------------------------------------------------------- HTTP tests

#[tokio::test]
async fn http_endpoints_and_auth() {
    let app = start_app_labelled(false, "http-e2e").await;

    // /ping (auth optional, open because enforcement off).
    let (status, body) = http(&app, "POST", "/ping", None, "").await;
    assert_eq!(status, 200);
    assert_eq!(body, "pong");

    // /queues exposes the shared main queue.
    let (status, body) = http(&app, "GET", "/queues", None, "").await;
    assert_eq!(status, 200);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!([{"id":1,"name":"Antrean utama"}])
    );

    // Unknown route â†’ 404.
    let (status, _) = http(&app, "POST", "/nope", None, "").await;
    assert_eq!(status, 404);

    // /start-headless-download: always key-checked, even with auth off.
    let body = json!({
        "downloadSource": {"type": "http", "link": "http://example.invalid/a.bin"},
        "folder": null,
        "name": "a.bin",
        "startDownload": false,
        "startQueue": false
    });
    let (status, _) = http(
        &app,
        "POST",
        "/start-headless-download",
        None,
        &body.to_string(),
    )
    .await;
    assert_eq!(status, 401, "missing key must be rejected");
    let (status, _) = http(
        &app,
        "POST",
        "/start-headless-download",
        Some("wrong"),
        &body.to_string(),
    )
    .await;
    assert_eq!(status, 401, "wrong key must be rejected");
    let (status, _) = http(
        &app,
        "POST",
        "/start-headless-download",
        Some(&app.api_key),
        &body.to_string(),
    )
    .await;
    assert_eq!(status, 200);
    assert!(app.engine.items().await.iter().any(|i| i.name == "a.bin"));

    // /add envelope with silentStart: added paused, headers preserved.
    let body = json!({
        "items": [
            {"type": "http", "link": "http://example.invalid/b.bin",
             "headers": {"Authorization": "Bearer t"}, "suggestedName": "b.bin"},
            {"type": "hls", "link": "http://example.invalid/c.m3u8", "suggestedName": "c"}
        ],
        "options": {"silentAdd": true, "silentStart": true}
    });
    let (status, _) = http(&app, "POST", "/add", None, &body.to_string()).await;
    assert_eq!(status, 200);
    let items = app.engine.items().await;
    let b = items
        .iter()
        .find(|i| i.name == "b.bin")
        .expect("b.bin added");
    assert_eq!(b.status, DownloadStatus::Paused);
    assert_eq!(
        b.headers.get("Authorization").map(|s| s.as_str()),
        Some("Bearer t")
    );
    assert!(
        items.iter().any(|i| i.name == "c"),
        "hls accepted and added"
    );
    let c = items.iter().find(|i| i.name == "c").unwrap();
    assert_eq!(c.kind, DownloadKind::Hls, "type=hls maps to the HLS engine");

    // /add legacy bare-array fallback.
    let body = json!([
        {"type": "http", "link": "http://example.invalid/d.bin", "suggestedName": "d.bin"}
    ]);
    let (status, _) = http(&app, "POST", "/add", None, &body.to_string()).await;
    assert_eq!(status, 200);
    assert!(app.engine.items().await.iter().any(|i| i.name == "d.bin"));

    // /add with silentStart=false starts the new download.
    let body = json!({
        "items": [{"type": "http", "link": "http://example.invalid/e.bin", "suggestedName": "e.bin"}],
        "options": {"silentAdd": true, "silentStart": false}
    });
    let (status, _) = http(&app, "POST", "/add", None, &body.to_string()).await;
    assert_eq!(status, 200);
    let e = app
        .engine
        .items()
        .await
        .iter()
        .find(|i| i.name == "e.bin")
        .unwrap()
        .clone();
    assert_eq!(e.status, DownloadStatus::Downloading);

    stop(&app).await;
}

#[tokio::test]
async fn auth_enforced_semantics() {
    // When auth is enforced, the optional endpoints require the key too.
    let app = start_app_labelled(true, "auth-enforced").await;

    let (status, _) = http(&app, "POST", "/ping", None, "").await;
    assert_eq!(status, 401);
    let (status, body) = http(&app, "POST", "/ping", Some(&app.api_key), "").await;
    assert_eq!(status, 200, "correct key must pass");
    assert_eq!(body, "pong");

    stop(&app).await;
}

// -------------------------------------------------------------- RPC tests

#[tokio::test]
async fn http_rpc_and_native_share_paused_admission_and_validate_controls() {
    let app = start_app_labelled(false, "shared-queue").await;
    app.engine.pause_queue().await;
    let mut client = RpcClient::connect(&app.config_dir).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(app.config_dir.join("app.port"))
            .unwrap()
            .trim(),
        app.rpc_port.to_string()
    );
    client
        .call("configureQueue", json!({"maxActive":1,"defaultThreads":2}))
        .await
        .unwrap()
        .unwrap();
    assert!(client
        .call("configureQueue", json!({"maxActive":0,"defaultThreads":2}))
        .await
        .unwrap()
        .is_err());

    let body = json!({"items":[{"type":"http","link":"http://127.0.0.1:1/http.bin","suggestedName":"http.bin"}]});
    assert_eq!(
        http(&app, "POST", "/add", None, &body.to_string()).await.0,
        200
    );
    let rpc_id = client
        .call(
            "addDownload",
            json!({
                "downloadSource":{"type":"http","link":"http://127.0.0.1:1/rpc.bin"},
                "name":"rpc.bin","queueId":1,"startDownload":false
            }),
        )
        .await
        .unwrap()
        .unwrap()
        .as_u64()
        .unwrap();

    let dispatcher = native::AppRpcDispatcher {
        config_dir: app.config_dir.clone(),
        default_folder: app.config_dir.join("Downloads"),
    };
    let payload = json!({"items":[{"type":"http","link":"http://127.0.0.1:1/native.bin","suggestedName":"native.bin"}]}).to_string();
    let frame =
        serde_json::to_vec(&json!({"id":"B_queue","content":{"action":"add","payload":payload}}))
            .unwrap();
    let response: Value =
        serde_json::from_slice(&native::handle_bytes(&dispatcher, &frame).await.unwrap()).unwrap();
    assert_eq!(response["content"]["payload"], "true");
    let queue = app.engine.queue().await;
    assert_eq!(queue.settings.order.len(), 3);
    assert!(queue.active.is_empty());
    assert!(app
        .engine
        .items()
        .await
        .iter()
        .all(|i| i.status == DownloadStatus::Queued));

    client
        .call("setConnections", json!({"id":rpc_id,"threads":3}))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(app.engine.item(rpc_id).await.unwrap().threads, Some(3));
    let mut order = queue.settings.order.clone();
    order.reverse();
    client
        .call("reorderQueue", json!({"order":order}))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(app.engine.queue().await.settings.order, order);
    assert!(client
        .call("reorderQueue", json!({"order":[rpc_id,rpc_id]}))
        .await
        .unwrap()
        .is_err());
    assert!(client
        .call(
            "addDownload",
            json!({"downloadSource":{"type":"http","link":"http://127.0.0.1:1/bad"},"queueId":99})
        )
        .await
        .unwrap()
        .is_err());
    client
        .call("pauseDownload", json!({"ids":[rpc_id]}))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        app.engine.item(rpc_id).await.unwrap().status,
        DownloadStatus::Paused
    );
    assert_eq!(app.engine.queue().await.settings.order.len(), 2);
    let snapshot = client.call("getQueue", json!({})).await.unwrap().unwrap();
    assert_eq!(snapshot["running"], false);
    assert_eq!(snapshot["maxActive"], 1);
    app.engine.shutdown().await;
    stop(&app).await;
}

#[tokio::test]
async fn rpc_storage_failures_are_reported_without_changing_queue_or_connections() {
    let app = start_app_with_config(
        false,
        "rpc-storage-error",
        EngineConfig {
            max_retries: 0,
            ..EngineConfig::default()
        },
    )
    .await;
    app.engine.configure_queue(1, 1).await.unwrap();
    app.engine.pause_queue().await;
    let mut client = RpcClient::connect(&app.config_dir).await.unwrap();
    let id = client
        .call(
            "addDownload",
            json!({
                "downloadSource":{"type":"http","link":"http://127.0.0.1:1/failed.bin"},
                "name":"failed.bin","startDownload":true
            }),
        )
        .await
        .unwrap()
        .unwrap()
        .as_u64()
        .unwrap();
    let item_tmp = app
        .engine
        .db()
        .root()
        .join("list")
        .join(format!("{id}.json.tmp"));
    std::fs::create_dir(&item_tmp).unwrap();
    assert!(client
        .call("setConnections", json!({"id":id,"threads":3}))
        .await
        .unwrap()
        .is_err());
    assert_eq!(app.engine.item(id).await.unwrap().threads, None);
    assert_eq!(
        app.engine.db().load_item(id).unwrap().unwrap().threads,
        None
    );
    std::fs::remove_dir(item_tmp).unwrap();
    let queue_tmp = app.engine.db().root().join("queue.json.tmp");
    std::fs::create_dir(&queue_tmp).unwrap();
    assert!(client
        .call("configureQueue", json!({"maxActive":2,"defaultThreads":4}))
        .await
        .unwrap()
        .is_err());
    assert!(client
        .call("pauseDownload", json!({"ids":[id]}))
        .await
        .unwrap()
        .is_err());
    assert_eq!(app.engine.queue().await.settings.order, vec![id]);
    assert_eq!(app.engine.queue().await.settings.max_active, 1);
    assert_eq!(app.engine.queue().await.settings.default_threads, 1);
    // The valid FIFO is already persisted. Its worker can start; pruning its
    // terminal failure then fails, closing admission and exposing lastError.
    client.call("startQueue", json!({})).await.unwrap().unwrap();
    tokio::time::timeout(Duration::from_secs(5), app.engine.wait_until_idle(id))
        .await
        .unwrap();
    let snapshot = client.call("getQueue", json!({})).await.unwrap().unwrap();
    assert_eq!(snapshot["running"], false);
    assert_eq!(snapshot["active"], json!([]));
    assert!(snapshot["lastError"]
        .as_str()
        .unwrap()
        .contains("menyimpan antrean"));
    let failure = client
        .call("startQueue", json!({}))
        .await
        .unwrap()
        .unwrap_err();
    assert!(failure.contains("membersihkan antrean"));
    assert_eq!(
        app.engine.item(id).await.unwrap().status,
        DownloadStatus::Error
    );
    std::fs::remove_dir(queue_tmp).unwrap();
    client.call("startQueue", json!({})).await.unwrap().unwrap();
    assert!(app.engine.queue().await.last_error.is_none());
    assert!(app.engine.queue().await.settings.order.is_empty());
    assert_eq!(
        app.engine.item(id).await.unwrap().status,
        DownloadStatus::Error
    );
    stop(&app).await;
}

#[tokio::test]
async fn rpc_surface_works() {
    let app = start_app_labelled(false, "rpc-surface").await;
    let mut client = RpcClient::connect(&app.config_dir)
        .await
        .expect("connect rpc");

    let ready = client
        .call("isReady", json!({}))
        .await
        .expect("io")
        .expect("rpc");
    assert_eq!(ready, json!(true));

    let integration_port = client
        .call("getIntegrationPort", json!({}))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(integration_port, json!(app.http_port));

    let task = json!({
        "downloadSource": {"type": "http", "link": "http://example.invalid/r.bin"},
        "folder": null, "name": "r.bin", "startDownload": false
    });
    let id = client
        .call("addDownload", task)
        .await
        .expect("io")
        .expect("rpc");
    let id = id.as_u64().expect("id is a number");

    let shown = client
        .call("showDownload", json!({"ids": [id]}))
        .await
        .unwrap()
        .unwrap();
    let shown = shown.as_array().unwrap();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0]["name"], "r.bin");
    assert_eq!(shown[0]["status"], "Paused");

    let unknown = client.call("noSuchMethod", json!({})).await.unwrap();
    assert!(unknown.is_err(), "unknown methods must error");

    let hls_task = json!({
        "downloadSource": {"type": "hls", "link": "http://example.invalid/list.m3u8"},
        "folder": null, "name": "list.ts", "startDownload": false
    });
    let hls_id = client
        .call("addDownload", hls_task)
        .await
        .expect("io")
        .expect("rpc")
        .as_u64()
        .expect("id is a number");
    assert_eq!(
        app.engine.item(hls_id).await.unwrap().kind,
        DownloadKind::Hls,
        "RPC type=hls maps to the HLS engine"
    );

    // listQueues exposes the same queue as HTTP.
    let queues = client.call("listQueues", json!({})).await.unwrap().unwrap();
    assert_eq!(queues, json!([{"id":1,"name":"Antrean utama"}]));

    // removeDownload must actually remove.
    let _ = client
        .call(
            "removeDownload",
            json!({"ids": [id], "alsoRemoveFile": false}),
        )
        .await
        .unwrap()
        .unwrap();
    assert!(app.engine.item(id).await.is_none());

    stop(&app).await;
}

#[tokio::test]
async fn rpc_exit_shuts_down() {
    let app = start_app_labelled(false, "rpc-exit").await;
    let config_dir = app.config_dir.clone();
    let mut client = RpcClient::connect(&config_dir).await.expect("connect");
    let _ = client.call("exit", json!({})).await;

    // The rpc server cancels its token when handling exit(); emulate the
    // server binary's cleanup by watching the token (app.port removal is
    // the binary's job; here we assert the RPC path cancels it).
    tokio::time::timeout(Duration::from_secs(2), app.shutdown.cancelled())
        .await
        .expect("exit cancels shutdown");
    stop(&app).await;
}

#[tokio::test]
async fn stale_instance_lock_can_be_reacquired() {
    let dir = support::temp_dir("stale-lock");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(lock::lock_path(&dir), b"").unwrap();
    let held = lock::acquire(&dir).expect("unheld stale lock must not prevent startup");
    assert!(matches!(lock::acquire(&dir), Err(lock::LockError::InUse)));
    drop(held);
    let again = lock::acquire(&dir).expect("lock must be reusable after exit");
    drop(again);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn single_instance_lock_is_exclusive() {
    let dir = support::temp_dir("lock");
    std::fs::create_dir_all(&dir).unwrap();
    let _first = lock::acquire(&dir).expect("first lock");
    assert!(
        matches!(lock::acquire(&dir), Err(lock::LockError::InUse)),
        "second lock must fail while the first is held"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// --------------------------------------------------------- native host

struct Fake {
    adds: tokio::sync::Mutex<Vec<String>>,
}

impl Dispatcher for Fake {
    fn add(
        &self,
        request: rdlm_server::proto::AddDownloadsRequest,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + '_>> {
        Box::pin(async move {
            let (items, _) = request.into_parts();
            self.adds
                .lock()
                .await
                .extend(items.iter().map(|i| i.link.clone()));
            Ok(())
        })
    }
}

#[tokio::test]
async fn native_host_ping_and_add() {
    let fake = Arc::new(Fake {
        adds: Default::default(),
    });

    // ping â†’ payload "true" with the same id, content.action cleared.
    let request = serde_json::to_vec(&json!({
        "id": "B_123",
        "content": {"action": "ping", "isError": false, "payload": null}
    }))
    .unwrap();
    let reply = native::handle_bytes(fake.as_ref(), &request)
        .await
        .expect("reply");
    let reply: Value = serde_json::from_slice(&reply).unwrap();
    assert_eq!(reply["id"], "B_123");
    assert_eq!(reply["content"]["action"], Value::Null);
    assert_eq!(reply["content"]["isError"], false);
    assert_eq!(reply["content"]["payload"], "true");

    // add â†’ forwarded, reply payload "true".
    let payload = serde_json::to_string(&AddDownloadsFromIntegration {
        items: vec![DownloadCredentials {
            conflict_policy: None,
            kind: "http".into(),
            link: "http://example.invalid/n.bin".into(),
            headers: Default::default(),
            download_page: None,
            suggested_name: Some("n.bin".into()),
        }],
        options: Default::default(),
    })
    .unwrap();
    let request = serde_json::to_vec(&json!({
        "id": "B_456",
        "content": {"action": "add", "isError": false, "payload": payload}
    }))
    .unwrap();
    let reply = native::handle_bytes(fake.as_ref(), &request)
        .await
        .expect("reply");
    let reply: Value = serde_json::from_slice(&reply).unwrap();
    assert_eq!(reply["id"], "B_456");
    assert_eq!(reply["content"]["payload"], "true");
    assert_eq!(
        fake.adds.lock().await.last().map(|l| l.as_str()),
        Some("http://example.invalid/n.bin")
    );

    // Invalid JSON frame â†’ in-band host error with N_ id.
    let reply = native::handle_bytes(fake.as_ref(), b"not json")
        .await
        .expect("reply");
    let reply: Value = serde_json::from_slice(&reply).unwrap();
    assert!(reply["id"].as_str().unwrap().starts_with("N_"));
    assert_eq!(reply["content"]["isError"], true);

    // Unknown action â†’ in-band error echoing the request id.
    let request = serde_json::to_vec(&json!({
        "id": "B_789",
        "content": {"action": "fly"}
    }))
    .unwrap();
    let reply = native::handle_bytes(fake.as_ref(), &request)
        .await
        .expect("reply");
    let reply: Value = serde_json::from_slice(&reply).unwrap();
    assert_eq!(reply["id"], "B_789");
    assert_eq!(reply["content"]["isError"], true);
}

#[tokio::test]
async fn native_host_reaches_running_instance() {
    // Real dispatcher against a live (test) instance: frames in â†’ engine gets
    // the download.
    let app = start_app_labelled(false, "native-live").await;
    let dispatcher = native::AppRpcDispatcher {
        config_dir: app.config_dir.clone(),
        default_folder: app.config_dir.join("Downloads"),
    };
    let payload = serde_json::to_string(&AddDownloadsFromIntegration {
        items: vec![DownloadCredentials {
            conflict_policy: None,
            kind: "http".into(),
            link: "http://example.invalid/host.bin".into(),
            headers: Default::default(),
            download_page: None,
            suggested_name: Some("host.bin".into()),
        }],
        options: Default::default(),
    })
    .unwrap();
    let request = serde_json::to_vec(&json!({
        "id": "B_1",
        "content": {"action": "add", "isError": false, "payload": payload}
    }))
    .unwrap();
    let reply = native::handle_bytes(&dispatcher, &request)
        .await
        .expect("reply");
    let reply: Value = serde_json::from_slice(&reply).unwrap();
    assert_eq!(reply["content"]["payload"], "true");
    assert!(
        app.engine
            .items()
            .await
            .iter()
            .any(|i| i.name == "host.bin"),
        "host add flow landed in the engine"
    );
    stop(&app).await;
}

// ---------------------------------------------------------------- helpers

#[tokio::test]
async fn native_status_checks_rpc_and_custom_folder_reaches_engine() {
    let app = start_app_labelled(false, "native-folder").await;
    let dispatcher = native::AppRpcDispatcher { config_dir: app.config_dir.clone(), default_folder: app.config_dir.join("unused") };
    let request = |action: &str, payload: Value| serde_json::to_vec(&json!({
        "id":"B_folder", "content":{"action":action,"payload":payload.to_string()}
    })).unwrap();
    let reply = native::handle_bytes(&dispatcher, &request("status", Value::Null)).await.unwrap();
    let reply: Value = serde_json::from_slice(&reply).unwrap();
    let status: Value = serde_json::from_str(reply["content"]["payload"].as_str().unwrap()).unwrap();
    assert_eq!(status["connected"], true);
    let default_folder = PathBuf::from(status["defaultFolder"].as_str().unwrap());
    let custom = app.config_dir.join("Pilihan pengguna é");
    for (index, folder) in [Value::Null, json!(custom), json!(""), json!("relative/path")].into_iter().enumerate() {
        let payload = json!({"items":[{"type":"http","link":format!("http://example.invalid/folder-{index}.bin"),"suggestedName":format!("folder-{index}.bin")}],"options":{"silentStart":true,"folder":folder}});
        let reply = native::handle_bytes(&dispatcher, &request("addWithFolder", payload)).await.unwrap();
        let reply: Value = serde_json::from_slice(&reply).unwrap();
        assert_eq!(reply["content"]["isError"], index == 3);
        if index != 3 {
            let items = app.engine.items().await;
            let item = items.iter().find(|item| item.name == format!("folder-{index}.bin")).unwrap();
            assert_eq!(item.folder, if index == 1 { custom.clone() } else { default_folder.clone() });
        }
    }
    assert_eq!(app.engine.items().await.len(), 3);
    stop(&app).await;
    assert!(dispatcher.status().await.is_err(), "host alive alone must not count as connected");
}

/// Unique config dir per test: cargo runs test threads in parallel, and
/// cleanup-races on shared dirs produce cross-test io errors.
async fn start_app_labelled(auth_enforced: bool, label: &str) -> TestApp {
    start_app_with_config(auth_enforced, label, EngineConfig::default()).await
}

async fn start_app_with_config(auth_enforced: bool, label: &str, cfg: EngineConfig) -> TestApp {
    let config_dir = support::temp_dir(label);
    std::fs::create_dir_all(&config_dir).unwrap();
    std::fs::create_dir_all(config_dir.join("Downloads")).unwrap();

    let engine = DownloadEngine::new(config_dir.join("download_db"), cfg).unwrap();

    let shutdown = CancellationToken::new();
    let api = Arc::new(RpcServerApi {
        engine: engine.clone(),
        default_folder: config_dir.join("Downloads"),
        integration_port: Arc::new(AtomicI32::new(rdlm_server::rpc::INTEGRATION_UNKNOWN)),
        exit: shutdown.clone(),
        config_dir: config_dir.clone(),
        torrent_reviews: None,
    });

    let rpc_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let rpc_port = rpc_listener.local_addr().unwrap().port();
    lock::write_port(&config_dir, rpc_port).unwrap();
    let api_clone = api.clone();
    tokio::spawn(rdlm_server::rpc::serve(api, rpc_listener, shutdown.clone()));

    let http_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let http_port = http_listener.local_addr().unwrap().port();
    let http_api = Arc::new(IntegrationApi {
        engine: engine.clone(),
        default_folder: config_dir.join("Downloads"),
        cfg: IntegrationConfig {
            port: http_port,
            api_key: Some("test-key-1234567890".to_owned()),
            auth_enforced,
        },
        torrent_reviews: None,
    });
    tokio::spawn(rdlm_server::http_int::serve(
        http_api,
        http_listener,
        shutdown.clone(),
    ));
    // The real binary registers the integration port on the RPC api; the
    // test harness must do the same.
    api_clone.set_integration_port(Some(http_port));

    TestApp {
        engine,
        config_dir,
        http_port,
        rpc_port,
        shutdown,
        api_key: "test-key-1234567890".to_owned(),
    }
}

async fn stop(app: &TestApp) {
    app.shutdown.cancel();
    app.engine.shutdown().await;
    let _ = std::fs::remove_dir_all(&app.config_dir);
}

/// Minimal HTTP/1.1 client for the tests.
async fn http(
    app: &TestApp,
    method: &str,
    path: &str,
    key: Option<&str>,
    body: &str,
) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", app.http_port))
        .await
        .unwrap();
    let key_header = key
        .map(|k| format!("X-API-Key: {k}\r\n"))
        .unwrap_or_default();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\n{key_header}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw);
    let mut parts = text.splitn(2, "\r\n\r\n");
    let head = parts.next().unwrap_or_default();
    let body = parts.next().unwrap_or_default();
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, body.to_owned())
}

// ------------------------------------------------------------------ end of file
// keep unused-import warnings away from reordered test helpers
#[allow(dead_code)]
fn _touch() {}
