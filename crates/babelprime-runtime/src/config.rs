use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeConfig {
    pub data_dir: PathBuf,
    pub max_concurrent_jobs: usize,
    pub poll_interval_ms: u64,
    pub retry_budget_multiplier: f64,
    pub retry_timeout_multiplier: f64,
    pub worker_max_runtime_ms: u64,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            data_dir: PathBuf::from(".babelprime-runtime"),
            max_concurrent_jobs: 1,
            poll_interval_ms: 200,
            retry_budget_multiplier: 2.0,
            retry_timeout_multiplier: 2.0,
            worker_max_runtime_ms: 0,
        }
    }
}

impl RuntimeConfig {
    pub fn jobs_dir(&self) -> PathBuf { self.data_dir.join("jobs") }
    pub fn locks_dir(&self) -> PathBuf { self.data_dir.join("locks") }
    pub fn checkpoints_dir(&self) -> PathBuf { self.data_dir.join("checkpoints") }
    pub fn results_dir(&self) -> PathBuf { self.data_dir.join("results") }
    pub fn events_dir(&self) -> PathBuf { self.data_dir.join("events") }
    pub fn quarantine_dir(&self) -> PathBuf { self.data_dir.join("quarantine") }
}
