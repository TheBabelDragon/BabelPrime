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
        let rec: JobRecord = match serde_json::from_str(&text) {
            Ok(r) => r,
            Err(e) => return self.quarantine(path, format!("json decode: {e}")),
        };
        if let Err(msg) = self.validate_record(&rec, path) {
            return self.quarantine(path, msg);
        }
        Ok(rec)
    }
    fn validate_record(&self, rec: &JobRecord, path: &Path) -> Result<(), String> {
        if !rec.schema_version.starts_with("runtime-0.") {
            return Err(format!(
                "unsupported schema_version {:?} (expected {RUNTIME_SCHEMA_VERSION} family)",
                rec.schema_version
            ));
        }
        if !JobId::is_valid_format(&rec.id.0) {
            return Err(format!("invalid job id {:?}", rec.id.0));
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if stem != rec.id.0 {
            return Err(format!(
                "id/filename mismatch: record id {:?} vs file stem {:?}",
                rec.id.0, stem
            ));
        }
        if !rec.spec.schema_version.is_empty() && !rec.spec.schema_version.starts_with("runtime-0.")
        {
            return Err(format!("unsupported spec.schema_version {:?}", rec.spec.schema_version));
        }
        Ok(())
    }
    fn quarantine(&self, path: &Path, reason: String) -> Result<JobRecord, RuntimeError> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown.json");
        let dest = self.cfg.quarantine_dir().join(format!("{}-{name}", now_ms()));
        let _ = fs::rename(path, &dest);
        Err(RuntimeError::MalformedRecord(format!(
            "{}: {reason} (quarantined to {})",
            path.display(),
            dest.display()
        )))
    }
    pub fn write_record_atomic(&self, rec: &JobRecord) -> Result<(), RuntimeError> {
        let path = self.job_path(&rec.id);
        let tmp = path.with_extension("json.tmp");
        let data = serde_json::to_vec_pretty(rec)?;
        {
            let mut f = File::create(&tmp)?;
            f.write_all(&data)?;
            f.sync_all()?;
        }
        fs::rename(&tmp, &path)?;
        Ok(())
    }
    pub fn list(&self) -> Result<Vec<JobRecord>, RuntimeError> {
        let mut out = Vec::new();
        let dir = self.cfg.jobs_dir();
        if !dir.exists() {
            return Ok(out);
        }
        for ent in fs::read_dir(&dir)? {
            let ent = ent?;
            let p = ent.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            match self.load_path(&p) {
                Ok(r) => out.push(r),
                Err(RuntimeError::MalformedRecord(_)) => {}
                Err(e) => return Err(e),
            }
        }
        out.sort_by(|a, b| b.spec.priority.cmp(&a.spec.priority).then(a.created_at_unix_ms.cmp(&b.created_at_unix_ms)));
        Ok(out)
    }
    pub fn read_lease(&self, id: &JobId) -> Result<Option<WorkerLease>, RuntimeError> {
        let path = self.lock_path(id);
        if !path.exists() {
            return Ok(None);
        }
        let text = fs::read_to_string(&path)?;
        match serde_json::from_str::<WorkerLease>(&text) {
            Ok(l) => Ok(Some(l)),
            Err(_) => {
                let _ = fs::remove_file(&path);
                Ok(None)
            }
        }
    }
    pub fn write_lease(&self, id: &JobId, lease: &WorkerLease) -> Result<(), RuntimeError> {
        let path = self.lock_path(id);
        let tmp = path.with_extension("lock.tmp");
        let data = serde_json::to_vec_pretty(lease)?;
        {
            let mut f = File::create(&tmp)?;
            f.write_all(&data)?;
            f.sync_all()?;
        }
        fs::rename(&tmp, &path)?;
        Ok(())
    }
    pub fn heartbeat(
        &self,
        id: &JobId,
        worker_id: &str,
        lease_token: &str,
    ) -> Result<(), RuntimeError> {
        let mut lease = self
            .read_lease(id)?
            .ok_or_else(|| RuntimeError::LeaseMismatch("no lease for heartbeat".into()))?;
        if lease.worker_id != worker_id || lease.lease_token != lease_token {
            return Err(RuntimeError::LeaseMismatch(
                "heartbeat: not lease owner".into(),
            ));
        }
        lease.heartbeat_ms = now_ms();
        self.write_lease(id, &lease)
    }
    pub fn claim_next(&self, worker_id: &str) -> Result<Option<JobRecord>, RuntimeError> {
        let candidates = self.list()?;
        let now = now_ms();
        let timeout = self.cfg.lease_timeout_ms;
        for mut rec in candidates {
            if !rec.state.is_claimable() {
                continue;
            }
            let lock = self.lock_path(&rec.id);
            // Atomic create-new claim
            match OpenOptions::new().write(true).create_new(true).open(&lock) {
                Ok(mut f) => {
                    let token = format!(
                        "{}-{}-{}",
                        worker_id,
                        now,
                        &rec.id.0[..8.min(rec.id.0.len())]
                    );
                    let lease = WorkerLease {
                        worker_id: worker_id.to_string(),
                        lease_token: token.clone(),
                        claimed_at_ms: now,
                        heartbeat_ms: now,
                    };
                    let data = serde_json::to_vec_pretty(&lease)?;
                    f.write_all(&data)?;
                    f.sync_all()?;
                    rec.state = JobState::Running;
                    rec.worker_id = Some(worker_id.to_string());
                    rec.lease_token = Some(token);
                    rec.claimed_at_unix_ms = Some(now);
                    rec.updated_at_unix_ms = now;
                    self.write_record_atomic(&rec)?;
                    self.emit(
                        &rec,
                        JobEventKind::Claimed {
                            worker_id: worker_id.to_string(),
                        },
                    )?;
                    return Ok(Some(rec));
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    // Existing lock: check expiry for takeover
                    if let Some(lease) = self.read_lease(&rec.id)? {
                        if lease.is_expired(now, timeout) {
                            // Stale takeover: re-confirm after write
                            let token = format!(
                                "{}-{}-takeover-{}",
                                worker_id,
                                now,
                                &rec.id.0[..8.min(rec.id.0.len())]
                            );
                            let new_lease = WorkerLease {
                                worker_id: worker_id.to_string(),
                                lease_token: token.clone(),
                                claimed_at_ms: now,
                                heartbeat_ms: now,
                            };
                            self.write_lease(&rec.id, &new_lease)?;
                            // Re-read to confirm we still own it
                            if let Some(confirm) = self.read_lease(&rec.id)? {
                                if confirm.worker_id == worker_id && confirm.lease_token == token {
                                    rec.state = JobState::Running;
                                    rec.worker_id = Some(worker_id.to_string());
                                    rec.lease_token = Some(token);
                                    rec.claimed_at_unix_ms = Some(now);
                                    rec.updated_at_unix_ms = now;
                                    self.write_record_atomic(&rec)?;
                                    self.emit(
                                        &rec,
                                        JobEventKind::Claimed {
                                            worker_id: worker_id.to_string(),
                                        },
                                    )?;
                                    return Ok(Some(rec));
                                }
                            }
                        }
                    } else {
                        // Lock file exists but unreadable - remove and retry next cycle
                        let _ = fs::remove_file(&lock);
                    }
                    continue;
                }
                Err(e) => return Err(e.into()),
            }
        }
        Ok(None)
    }
    pub fn require_own_lease(
        &self,
        id: &JobId,
        worker_id: &str,
        lease_token: &str,
    ) -> Result<(), RuntimeError> {
        if worker_id.is_empty() || lease_token.is_empty() {
            return Err(RuntimeError::LeaseMismatch(
                "empty worker_id or lease_token".into(),
            ));
        }
        let lease = self
            .read_lease(id)?
            .ok_or_else(|| RuntimeError::LeaseMismatch("no active lease".into()))?;
        if lease.worker_id != worker_id || lease.lease_token != lease_token {
            return Err(RuntimeError::LeaseMismatch(format!(
                "owner {} token mismatch",
                lease.worker_id
            )));
        }
        Ok(())
    }
    pub fn release_lock_if_owner(
        &self,
        id: &JobId,
        worker_id: &str,
        lease_token: &str,
    ) -> Result<(), RuntimeError> {
        if let Some(lease) = self.read_lease(id)? {
            if lease.worker_id == worker_id && lease.lease_token == lease_token {
                let path = self.lock_path(id);
                if path.exists() {
                    fs::remove_file(&path)?;
                }
            }
        }
        Ok(())
    }
    pub fn release_lock(&self, id: &JobId) -> Result<(), RuntimeError> {
        let path = self.lock_path(id);
        if path.exists() {
            fs::remove_file(&path)?;
        }
        Ok(())
    }
    pub fn recover_stale_claims(&self) -> Result<usize, RuntimeError> {
        let now = now_ms();
        let timeout = self.cfg.lease_timeout_ms;
        let mut recovered = 0usize;
        for mut rec in self.list()? {
            if rec.state != JobState::Running {
                continue;
            }
            let stale = match self.read_lease(&rec.id)? {
                None => true,
                Some(lease) => lease.is_expired(now, timeout),
            };
            if !stale {
                continue;
            }
            // Re-check heartbeat before interrupting
            if let Some(lease) = self.read_lease(&rec.id)? {
                if !lease.is_expired(now_ms(), timeout) {
                    continue;
                }
            }
            let from = format!("{:?}", rec.state).to_lowercase();
            rec.state = JobState::Interrupted;
            rec.worker_id = None;
            rec.lease_token = None;
            rec.claimed_at_unix_ms = None;
            rec.updated_at_unix_ms = now_ms();
            self.write_record_atomic(&rec)?;
            let _ = self.release_lock(&rec.id);
            self.emit(
                &rec,
                JobEventKind::StateChanged {
                    from,
                    to: "interrupted".into(),
                },
            )?;
            recovered += 1;
        }
        Ok(recovered)
    }
    pub fn cancel(&self, id: &JobId) -> Result<JobRecord, RuntimeError> {
        let mut rec = self.load(id)?;
        if rec.state.is_terminal() {
            return Err(RuntimeError::InvalidTransition(format!(
                "cannot cancel {:?}",
                rec.state
            )));
        }
        let from = format!("{:?}", rec.state).to_lowercase();
        rec.state = JobState::Cancelled;
        rec.updated_at_unix_ms = now_ms();
        self.write_record_atomic(&rec)?;
        self.emit(&rec, JobEventKind::Cancelled)?;
        // Do not release active foreign lease
        if let Some(lease) = self.read_lease(id)? {
            if lease.is_expired(now_ms(), self.cfg.lease_timeout_ms) {
                let _ = self.release_lock(id);
            }
        } else {
            let _ = self.release_lock(id);
        }
        let _ = from;
        Ok(rec)
    }
    pub fn commit_if_running(
        &self,
        job: &JobRecord,
        worker_id: &str,
        lease_token: &str,
    ) -> Result<(), RuntimeError> {
        self.require_own_lease(&job.id, worker_id, lease_token)?;
        let live = self.load(&job.id)?;
        if live.state == JobState::Cancelled {
            return Err(RuntimeError::Cancelled);
        }
        if live.state != JobState::Running {
            return Err(RuntimeError::InvalidTransition(format!(
                "commit requires Running, got {:?}",
                live.state
            )));
        }
        self.write_record_atomic(job)
    }
    pub fn emit(&self, rec: &JobRecord, kind: JobEventKind) -> Result<(), RuntimeError> {
        let path = rec
            .events_path
            .clone()
            .unwrap_or_else(|| self.cfg.events_dir().join(format!("{}.jsonl", rec.id)));
        EventLog::open(&path)?.emit(&JobEvent::new(&rec.id.0, kind))
    }
    pub fn mark_interrupted(&self, id: &JobId, reason: &str) -> Result<JobRecord, RuntimeError> {
        let mut rec = self.load(id)?;
        if rec.state.is_terminal() {
            return Ok(rec);
        }
        let from = format!("{:?}", rec.state).to_lowercase();
        rec.state = JobState::Interrupted;
        rec.last_error = Some(reason.into());
        rec.worker_id = None;
        rec.lease_token = None;
        rec.claimed_at_unix_ms = None;
        rec.updated_at_unix_ms = now_ms();
        self.write_record_atomic(&rec)?;
        self.emit(
            &rec,
            JobEventKind::StateChanged {
                from,
                to: "interrupted".into(),
            },
        )?;
        let _ = self.release_lock(id);
        Ok(rec)
    }
}
