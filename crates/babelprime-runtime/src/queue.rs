//! Durable local job queue with lease-based claims and race-safe transitions.
use crate::config::RuntimeConfig;
use crate::error::RuntimeError;
use crate::telemetry::EventLog;
use crate::types::{
    now_ms, parse_job_input, JobEvent, JobEventKind, JobId, JobRecord, JobSpec, JobState,
    RUNTIME_SCHEMA_VERSION,
};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
/// On-disk worker lease (JSON lock file body).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerLease {
    pub worker_id: String,
    pub lease_token: String,
    pub claimed_at_ms: u64,
    pub heartbeat_ms: u64,
}
impl WorkerLease {
    pub fn is_expired(&self, now: u64, timeout_ms: u64) -> bool {
        now.saturating_sub(self.heartbeat_ms) > timeout_ms
    }
}
pub struct JobQueue {
    cfg: RuntimeConfig,
}
impl JobQueue {
    pub fn open(cfg: RuntimeConfig) -> Result<Self, RuntimeError> {
        for d in [
            cfg.jobs_dir(),
            cfg.locks_dir(),
            cfg.checkpoints_dir(),
            cfg.results_dir(),
            cfg.events_dir(),
            cfg.quarantine_dir(),
        ] {
            fs::create_dir_all(&d)?;
        }
        for dir in [cfg.jobs_dir(), cfg.locks_dir()] {
            if let Ok(entries) = fs::read_dir(&dir) {
                for ent in entries.flatten() {
                    let p = ent.path();
                    if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                        if name.ends_with(".tmp") {
                            let _ = fs::remove_file(&p);
                        }
                    }
                }
            }
        }
        Ok(Self { cfg })
    }
    pub fn config(&self) -> &RuntimeConfig {
        &self.cfg
    }
    pub fn submit(&self, spec: JobSpec) -> Result<JobRecord, RuntimeError> {
        let _ = parse_job_input(&spec.input)?;
        let mut rec = JobRecord::new(spec);
        let events = self.cfg.events_dir().join(format!("{}.jsonl", rec.id));
        rec.events_path = Some(events.clone());
        EventLog::open(&events)?.emit(&JobEvent::new(&rec.id.0, JobEventKind::Submitted))?;
        self.write_record_atomic(&rec)?;
        Ok(rec)
    }
}
