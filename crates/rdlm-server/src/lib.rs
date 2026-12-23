//! Integration layer of the reverse download manager:
//!
//! - `http_int` — loopback REST API
//! - `rpc` — single-instance JSON-over-WebSocket RPC
//! - `lock` — `app.lock` / `app.port` single-instance coordination
//! - `native` — native-messaging host (4-byte LE framing)
//! - `config` — `<config_dir>/settings.json`
//!
//! Binaries: `rdlm-server` (headless instance), `rdlm` (CLI), and
//! `rdlm-native-host` (stdio protocol for browsers).

pub mod config;
pub mod http_int;
pub mod lock;
pub mod native;
pub mod proto;
pub mod rpc;
pub mod torrent_review;
pub mod ws;
