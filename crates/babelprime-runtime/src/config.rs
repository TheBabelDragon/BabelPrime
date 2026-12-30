//! Runtime configuration.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeConfig {
    pub data_dir: PathBuf,
    /// Sequential batch limit for one `run_once` / poll cycle.
    ///
    /// v0.1 executes **one job at a time** (no parallel workers inside a process).
    /// This field caps how many jobs are claimed sequentially per call — it is
    /// **not** a claim of concurrent execution.
    #[serde(alias = "max_jobs_per_batch")]
    pub max_concurrent_jobs: usize,
    pub poll_interval_ms: u64,
    pub retry_budget_multiplier: f64,
    pub retry_timeout_multiplier: f64,
    pub worker_max_runtime_ms: u64,
    /// A claim is considered abandoned when its lock heartbeat is older than this
    /// many milliseconds (or the lock file is missing). Default 5s.
    #[serde(default = "default_lease_timeout_ms")]
    pub lease_timeout_ms: u64,
}

fn default_lease_timeout_ms() -> u64 {
    5_000
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            data_dir: PathBuf::from(".babelprime-runtime"),
            max_concurrent_jobs: 1,
            poll_interval_ms: 500,
            retry_budget_multiplier: 1.5,
            retry_timeout_multiplier: 1.5,
            worker_max_runtime_ms: 300_000,
            lease_timeout_ms: default_lease_timeout_ms(),
        }
    }
}

impl RuntimeConfig {
    pub fn with_data_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.data_dir = dir.into();
        self
    }
}
