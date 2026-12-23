//! Shared admission state. The order includes running jobs until they stop.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QueueSettings {
    pub order: Vec<u64>,
    pub max_active: u32,
    pub default_threads: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueSnapshot {
    #[serde(flatten)]
    pub settings: QueueSettings,
    pub running: bool,
    pub active: Vec<u64>,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub shutting_down: bool,
}

pub(crate) struct Admission {
    pub settings: QueueSettings,
    pub enabled: bool,
    pub tokens: HashMap<u64, CancellationToken>,
    pub removing: HashSet<u64>,
    pub last_error: Option<String>,
    pub shutting_down: bool,
}
