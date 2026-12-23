//! Persisted policy is not permission to open a network session.

use anyhow::{bail, Result};
use librqbit::limits::LimitsConfig;
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;

// librqbit acquires one quota token per payload byte, in blocks up to 16 KiB.
pub const MIN_RATE_BPS: u32 = 16 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TransferPolicy {
    pub seed_after_complete: bool,
    pub download_bps: Option<NonZeroU32>,
    pub upload_bps: Option<NonZeroU32>,
}

impl TransferPolicy {
    pub fn validate(&self) -> Result<()> {
        for limit in [self.download_bps, self.upload_bps].into_iter().flatten() {
            if limit.get() < MIN_RATE_BPS {
                bail!("Batas kecepatan nonnol minimum 16 KiB/s; gunakan 0 untuk tanpa batas");
            }
        }
        Ok(())
    }

    pub(crate) fn limits(self) -> LimitsConfig {
        LimitsConfig {
            download_bps: self.download_bps,
            upload_bps: self.upload_bps,
        }
    }
}

#[derive(Default)]
pub(crate) struct UploadCounter {
    pub total: u64,
    pub live_observed: u64,
}

impl UploadCounter {
    pub fn observe(&mut self, uploaded: u64) -> u64 {
        self.total = self.total.saturating_add(uploaded.saturating_sub(self.live_observed));
        self.live_observed = self.live_observed.max(uploaded);
        self.total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_defaults_are_conservative_and_sub_block_limits_are_rejected() {
        assert_eq!(serde_json::from_str::<TransferPolicy>("{}").unwrap(), TransferPolicy::default());
        assert!(!TransferPolicy::default().seed_after_complete);
        for bps in [1, MIN_RATE_BPS - 1] {
            assert!(TransferPolicy { upload_bps: NonZeroU32::new(bps), ..Default::default() }.validate().is_err());
        }
        assert!(TransferPolicy { download_bps: NonZeroU32::new(MIN_RATE_BPS), upload_bps: NonZeroU32::new(u32::MAX), ..Default::default() }.validate().is_ok());
        assert!(serde_json::from_str::<TransferPolicy>(r#"{"upload_bps":0}"#).is_err());
        assert!(serde_json::from_str::<TransferPolicy>(r#"{"automatic_start":true}"#).is_err());
    }

    #[test]
    fn uploaded_bytes_accumulate_once_per_observed_live_interval() {
        let mut counter = UploadCounter::default();
        assert_eq!(counter.observe(4096), 4096);
        assert_eq!(counter.observe(4096), 4096);
        assert_eq!(counter.observe(8192), 8192);
        counter.live_observed = 0;
        assert_eq!(counter.observe(1024), 9216);
    }
}
