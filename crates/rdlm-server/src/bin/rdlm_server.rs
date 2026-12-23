//! Headless instance binary: takes the single-instance lock, opens the
//! engine, serves the integration HTTP API and the single-instance RPC, and
//! shuts down on Ctrl+C or the RPC `exit()` call.

use std::path::PathBuf;
use std::sync::atomic::AtomicI32;
use std::sync::Arc;

use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use rdlm_core::{DownloadEngine, EngineConfig};
use rdlm_server::config::{
    self, default_config_dir, load_settings, save_settings, IntegrationSettings,
};
use rdlm_server::http_int::{serve as serve_http, IntegrationApi, IntegrationConfig};
use rdlm_server::lock;
use rdlm_server::rpc::{self, serve as serve_rpc, RpcServerApi};

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let config_dir: PathBuf = std::env::var_os("RDLM_CONFIG_DIR")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(default_config_dir);

    if let Err(e) = run(config_dir).await {
        eprintln!("rdlm-server: {e}");
        std::process::exit(1);
    }
}

async fn run(config_dir: PathBuf) -> Result<(), String> {
    let _lock_instance = lock::acquire(&config_dir).map_err(|e| e.to_string())?;

    let db_dir = config_dir.join("download_db");
    let engine = DownloadEngine::new(
        db_dir,
        EngineConfig {
            append_ext_to_incomplete: false,
            ..EngineConfig::default()
        },
    )
    .map_err(|e| format!("opening engine: {e}"))?;

    // Create the settings file with an API key on first run.
    let mut settings: IntegrationSettings = load_settings(&config_dir);
    if !config::settings_path(&config_dir).exists() {
        settings.api_key = Some(config::generate_api_key());
        save_settings(&config_dir, &settings).map_err(|e| format!("saving settings: {e}"))?;
        println!(
            "rdlm-server: settings created at {}",
            config::settings_path(&config_dir).display()
        );
    }
    let downloads_dir: PathBuf = settings
        .download_dir
        .as_deref()
        .filter(|d| !d.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| config_dir.join("Downloads"));

    let shutdown = CancellationToken::new();
    let api = Arc::new(RpcServerApi {
        engine: engine.clone(),
        default_folder: downloads_dir.clone(),
        integration_port: Arc::new(AtomicI32::new(rdlm_server::rpc::INTEGRATION_UNKNOWN)),
        exit: shutdown.clone(),
        config_dir: config_dir.clone(),
        torrent_reviews: None,
    });

    // Single-instance RPC (ephemeral port, documented in app.port).
    let rpc_listener: TcpListener = rpc::bind()
        .await
        .map_err(|e| format!("binding rpc port: {e}"))?;
    let rpc_port = rpc_listener
        .local_addr()
        .map_err(|e| format!("reading rpc port: {e}"))?
        .port();
    lock::write_port(&config_dir, rpc_port).map_err(|e| format!("writing app.port: {e}"))?;

    let rpc_api = api.clone();
    let rpc_shutdown = shutdown.clone();
    tokio::spawn(serve_rpc(rpc_api, rpc_listener, rpc_shutdown));

    // Integration HTTP API.
    let http_port = if settings.api_enabled {
        let listener = match config::bind_integration(settings.port).await {
            Ok(listener) => listener,
            Err(e) => {
                // The most common cause is another app using the port.
                // Clean up app.port so the CLI doesn't find a dead port.
                lock::remove_port(&config_dir);
                return Err(format!(
                    "binding integration port {}: {e}\n\
                     is another app (or another RDM instance) already \
                     running on port {}? either close it, or set a different \
                     \"port\" in {} and start rdlm-server again",
                    settings.port,
                    settings.port,
                    config::settings_path(&config_dir).display()
                ));
            }
        };
        let port = listener
            .local_addr()
            .map_err(|e| format!("reading integration port: {e}"))?
            .port();
        let http_api = Arc::new(IntegrationApi {
            engine: engine.clone(),
            default_folder: downloads_dir.clone(),
            torrent_reviews: None,
            cfg: IntegrationConfig {
                port,
                api_key: settings.api_key.clone(),
                auth_enforced: settings.api_auth_enabled,
            },
        });
        let http_shutdown = shutdown.clone();
        tokio::spawn(serve_http(http_api, listener, http_shutdown));
        api.set_integration_port(Some(port));
        Some(port)
    } else {
        api.set_integration_port(None);
        None
    };

    match http_port {
        Some(port) => println!("rdlm-server: integration api on 127.0.0.1:{port}"),
        None => println!("rdlm-server: integration api disabled"),
    }
    println!("rdlm-server: rpc on 127.0.0.1:{rpc_port} (app.port written)");

    // Wait for Ctrl+C or RPC exit().
    tokio::select! {
        _ = shutdown.cancelled() => {}
        _ = wait_ctrl_c() => shutdown.cancel(),
    };
    engine.shutdown().await;
    lock::remove_port(&config_dir);
    println!("rdlm-server: shutdown complete");
    Ok(())
}

async fn wait_ctrl_c() {
    if let Err(e) = tokio::signal::ctrl_c().await {
        eprintln!("rdlm-server: ctrl_c unavailable: {e}");
    }
}
