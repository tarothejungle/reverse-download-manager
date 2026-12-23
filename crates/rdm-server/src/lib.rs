//! Integration layer of the reverse download manager:
//!
//! - `http_int` — loopback REST API
//! - `rpc` — single-instance JSON-over-WebSocket RPC
//! - `lock` — `app.lock` / `app.port` single-instance coordination
//! - `native` — native-messaging host (4-byte LE framing)
//! - `config` — `<config_dir>/settings.json`
//!
//! Binaries: `rdm-server` (headless instance), `rdm` (CLI), and
//! `rdm-native-host` (stdio protocol for browsers).

pub mod config;
pub mod http_int;
pub mod lock;
pub mod native;
pub mod proto;
pub mod rpc;
pub mod torrent_review;
pub mod ws;
