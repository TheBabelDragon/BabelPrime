//! Durable local job queue with atomic claim and state transitions.

use crate::config::RuntimeConfig;
use crate::error::RuntimeError;
use crate::telemetry::EventLog;
use crate::types::{now_ms, JobEvent, JobEventKind, JobId, JobRecord, JobSpec, JobState};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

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
        Ok(Self { cfg })
    }

    pub fn config(&self) -> &RuntimeConfig {
        &self.cfg
    }

    pub fn submit(&self, spec: JobSpec) -> Result<JobRecord, RuntimeError> {
        if spec.input.trim().is_empty() {
            return Err(RuntimeError::InvalidInput("empty input".into()));
        }
        let mut rec = JobRecord::new(spec);
        let events = self.cfg.events_dir().join(format!("{}.jsonl", rec.id));
        rec.events_path = Some(events.clone());
        EventLog::open(&events)?.emit(&JobEvent::new(&rec.id.0, JobEventKind::Submitted))?;
        self.write_record_atomic(&rec)?;
        Ok(rec)
    }

    pub fn job_path(&self, id: &JobId) -> PathBuf {
        self.cfg.jobs_dir().join(format!("{}.json", id.0))
    }

    pub fn lock_path(&self, id: &JobId) -> PathBuf {
        self.cfg.locks_dir().join(format!("{}.lock", id.0))
    }

    pub fn load(&self, id: &JobId) -> Result<JobRecord, RuntimeError> {
        let path = self.job_path(id);
        if !path.exists() {
            return Err(RuntimeError::JobNotFound(id.0.clone()));
        }
        self.load_path(&path)
    }

    fn load_path(&self, path: &Path) -> Result<JobRecord, RuntimeError> {
        let text = fs::read_to_string(path)?;
        match serde_json::from_str::<JobRecord>(&text) {
            Ok(r) => Ok(r),
            Err(e) => {
                let name = path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "unknown.json".into());
                let dest = self
                    .cfg
                    .quarantine_dir()
                    .join(format!("{}-{name}", now_ms()));
                let _ = fs::rename(path, &dest);
                Err(RuntimeError::MalformedRecord(format!(
                    "{}: {e} (quarantined to {})",
                    path.display(),
                    dest.display()
                )))
            }
        }
    }

    pub fn write_record_atomic(&self, rec: &JobRecord) -> Result<(), RuntimeError> {
        let path = self.job_path(&rec.id);
        let tmp = path.with_extension("json.tmp");
        {
            let mut f = File::create(&tmp)?;
            f.write_all(&serde_json::to_vec_pretty(rec)?)?;
            f.sync_all()?;
        }
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<JobRecord>, RuntimeError> {
        let mut out = Vec::new();
        for ent in fs::read_dir(self.cfg.jobs_dir())? {
            let path = ent?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            match self.load_path(&path) {
                Ok(r) => out.push(r),
                Err(RuntimeError::MalformedRecord(_)) => continue,
                Err(e) => return Err(e),
            }
        }
        out.sort_by(|a, b| {
            b.spec
                .priority
                .cmp(&a.spec.priority)
                .then_with(|| a.created_at_unix_ms.cmp(&b.created_at_unix_ms))
        });
        Ok(out)
    }

    pub fn claim_next(&self, worker_id: &str) -> Result<Option<JobRecord>, RuntimeError> {
        for mut rec in self.list()? {
            if !rec.state.is_claimable() {
                continue;
            }
            if let Some(c) = self.try_claim(&mut rec, worker_id)? {
                return Ok(Some(c));
            }
        }
        Ok(None)
    }

    fn try_claim(
        &self,
        rec: &mut JobRecord,
        worker_id: &str,
    ) -> Result<Option<JobRecord>, RuntimeError> {
        let lock = self.lock_path(&rec.id);
        match OpenOptions::new().write(true).create_new(true).open(&lock) {
            Ok(mut f) => {
                f.write_all(format!("{worker_id}\n{}\n", now_ms()).as_bytes())?;
                f.sync_all()?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        let mut fresh = self.load(&rec.id)?;
        if !fresh.state.is_claimable() {
            let _ = fs::remove_file(&lock);
            return Ok(None);
        }
        let from = format!("{:?}", fresh.state);
        fresh.state = JobState::Running;
        fresh.worker_id = Some(worker_id.to_string());
        fresh.claimed_at_unix_ms = Some(now_ms());
        fresh.updated_at_unix_ms = now_ms();
        self.write_record_atomic(&fresh)?;
        self.emit(
            &fresh,
            JobEventKind::Claimed {
                worker_id: worker_id.to_string(),
            },
        )?;
        self.emit(
            &fresh,
            JobEventKind::StateChanged {
                from,
                to: "running".into(),
            },
        )?;
        Ok(Some(fresh))
    }

    pub fn release_lock(&self, id: &JobId) -> Result<(), RuntimeError> {
        let lock = self.lock_path(id);
        if lock.exists() {
            fs::remove_file(lock)?;
        }
        Ok(())
    }

    /// Running jobs whose lock file is missing (crashed worker) → Interrupted.
    pub fn recover_stale_claims(&self) -> Result<usize, RuntimeError> {
        let mut n = 0;
        for rec in self.list()? {
            if rec.state != JobState::Running {
                continue;
            }
            if !self.lock_path(&rec.id).exists() {
                self.mark_interrupted(&rec.id, "stale claim: lock missing on recovery")?;
                n += 1;
            }
        }
        Ok(n)
    }

    pub fn cancel(&self, id: &JobId) -> Result<JobRecord, RuntimeError> {
        let mut rec = self.load(id)?;
        if rec.state.is_terminal() {
            return Err(RuntimeError::InvalidTransition(format!(
                "cannot cancel terminal {:?}",
                rec.state
            )));
        }
        let from = format!("{:?}", rec.state);
        rec.state = JobState::Cancelled;
        rec.updated_at_unix_ms = now_ms();
        self.write_record_atomic(&rec)?;
        self.release_lock(id)?;
        self.emit(&rec, JobEventKind::Cancelled)?;
        self.emit(
            &rec,
            JobEventKind::StateChanged {
                from,
                to: "cancelled".into(),
            },
        )?;
        Ok(rec)
    }

    pub fn emit(&self, rec: &JobRecord, kind: JobEventKind) -> Result<(), RuntimeError> {
        let path = rec
            .events_path
            .clone()
            .unwrap_or_else(|| self.cfg.events_dir().join(format!("{}.jsonl", rec.id)));
        EventLog::open(path)?.emit(&JobEvent::new(&rec.id.0, kind))?;
        Ok(())
    }

    pub fn mark_interrupted(&self, id: &JobId, reason: &str) -> Result<JobRecord, RuntimeError> {
        let mut rec = self.load(id)?;
        if rec.state == JobState::Running || rec.state == JobState::Paused {
            let from = format!("{:?}", rec.state);
            rec.state = JobState::Interrupted;
            rec.last_error = Some(reason.to_string());
            rec.updated_at_unix_ms = now_ms();
            self.write_record_atomic(&rec)?;
            self.release_lock(id)?;
            self.emit(
                &rec,
                JobEventKind::StateChanged {
                    from,
                    to: "interrupted".into(),
                },
            )?;
            self.emit(
                &rec,
                JobEventKind::Error {
                    message: reason.to_string(),
                },
            )?;
        }
        Ok(rec)
    }
}
