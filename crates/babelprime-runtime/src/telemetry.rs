//! Structured persistent job lifecycle events (no secrets).

use crate::error::RuntimeError;
use crate::types::{now_ms, JobEvent, JobEventKind, JobId};
use serde_json;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

pub struct EventLog {
    dir: PathBuf,
}

impl EventLog {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn ensure_dir(&self) -> Result<(), RuntimeError> {
        fs::create_dir_all(&self.dir)?;
        Ok(())
    }

    pub fn append(&self, job_id: &JobId, kind: JobEventKind) -> Result<(), RuntimeError> {
        self.ensure_dir()?;
        let event = JobEvent {
            job_id: job_id.clone(),
            ts_ms: now_ms(),
            kind,
        };
        let path = self.dir.join(format!("{}.jsonl", job_id.0));
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)?;
        let line = serde_json::to_string(&event)?;
        writeln!(f, "{}", line)?;
        f.sync_all()?;
        Ok(())
    }

    pub fn read_all(&self, job_id: &JobId) -> Result<Vec<JobEvent>, RuntimeError> {
        let path = self.dir.join(format!("{}.jsonl", job_id.0));
        if !path.exists() {
            return Ok(vec![]);
        }
        let text = fs::read_to_string(&path)?;
        let mut events = Vec::new();
        for line in text.lines() {
            if line.trim().is_empty() {
                continue;
            }
            events.push(serde_json::from_str(line)?);
        }
        Ok(events)
    }
}
