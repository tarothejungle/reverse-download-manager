//! Engine settings. Defaults: 8 connections,
//! 3 job retries, dynamic splitting on, sparse allocation on,
//! min part 512 KiB (core allows 1 KiB .. 2 GiB).

use std::time::Duration;

#[derive(Clone, Debug)]
pub struct EngineConfig {
    /// Connections used per download by default.
    pub default_threads: u32,
    /// Splitting never produces parts smaller than this (bytes).
    pub min_part_size: u64,
    /// When a part completes, split other parts to use free connection
    /// slots.
    pub dynamic_part_creation: bool,
    /// Job-level retries after internal part retries are exhausted.
    pub max_retries: u32,
    /// Pre-allocate the known-size destination as a sparse file on Windows.
    pub use_sparse_allocation: bool,
    /// Download into `<name>.rdlm` and rename on completion.
    pub append_ext_to_incomplete: bool,
    /// Delay between part-level retries.
    pub part_try_delay: Duration,
    /// Part attempts before the part gives up and the job retries.
    pub part_max_tries: u32,
    /// Delay between job-level retries.
    pub job_retry_delay: Duration,
}

impl Default for EngineConfig {
    fn default() -> Self {
        EngineConfig {
            default_threads: 8,
            min_part_size: 512 * 1024,
            dynamic_part_creation: true,
            max_retries: 3,
            use_sparse_allocation: true,
            append_ext_to_incomplete: false,
            part_try_delay: Duration::from_secs(1),
            part_max_tries: 10,
            job_retry_delay: Duration::from_secs(3),
        }
    }
}
