//! rdlm-gui: the desktop app entrypoint.
//!
//! Takes the single-instance lock (so `app.lock`/`app.port` are shared with
//! the `rdlm-server` binary; only one RDLM instance runs at a time), opens
//! the engine, starts the bridge thread (engine + integration HTTP API +
//! single-instance RPC), then runs the egui event loop.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod bridge;
mod browser;
mod theme;
mod torrent;
#[cfg(windows)]
mod tray;

use std::path::PathBuf;
use std::process::exit;

use rdlm_core::{DownloadEngine, EngineConfig};
use rdlm_server::config::{self, IntegrationSettings};
use rdlm_server::lock;

fn main() {
    let config_dir: PathBuf = std::env::var_os("RDLM_CONFIG_DIR")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(config::default_config_dir);

    let exit_code = run(config_dir);
    if exit_code != 0 {
        exit(exit_code);
    }
}

fn run(config_dir: PathBuf) -> i32 {
    // Single instance coordination. Failures must be visible before any
    // window appears, so keep stdout/stderr (debug builds only; release
    // builds have windows_subsystem=windows).
    let _lock_instance = match lock::acquire(&config_dir) {
        Ok(lock_instance) => lock_instance,
        Err(e) => {
            eprintln!("rdlm-gui: {e}");
            return 2;
        }
    };

    let engine = match DownloadEngine::new(
        config_dir.join("download_db"),
        EngineConfig {
            append_ext_to_incomplete: false,
            ..EngineConfig::default()
        },
    ) {
        Ok(engine) => engine,
        Err(e) => {
            eprintln!("rdlm-gui: membuka engine: {e}");
            return 3;
        }
    };

    // Settings (created with an API key on first run, like the headless
    // server does).
    let mut settings: IntegrationSettings = rdlm_server::config::load_settings(&config_dir);
    if !config::settings_path(&config_dir).exists() {
        settings.api_key = Some(config::generate_api_key());
        if let Err(e) = config::save_settings(&config_dir, &settings) {
            eprintln!("rdlm-gui: menyimpan settings: {e}");
            return 3;
        }
    }
    let config_dir_str = config_dir.display().to_string();

    // egui options: icon/title/size.
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_icon(eframe::egui::IconData {
                rgba: include_bytes!("../../../branding/rdlm-icon-64.rgba").to_vec(),
                width: 64,
                height: 64,
            })
            .with_title(format!(
                "Reverse Download Manager · RDM {}",
                env!("CARGO_PKG_VERSION")
            ))
            .with_inner_size([1100.0, 760.0])
            .with_min_inner_size([380.0, 480.0]),
        ..Default::default()
    };

    let result = eframe::run_native(
        "Reverse Download Manager",
        options,
        Box::new(move |cc| {
            theme::install_fonts(&cc.egui_ctx);
            let bridge = bridge::spawn(config_dir, engine, settings.clone(), cc.egui_ctx.clone());
            Ok(Box::new(app::App::new(bridge, settings, config_dir_str)) as Box<dyn eframe::App>)
        }),
    );

    // eframe returned (window closed). Give the bridge a moment to cut
    // loose (servers / port cleanup); the join in shutdown() writes it.
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("rdlm-gui: eframe: {e}");
            4
        }
    }
}
