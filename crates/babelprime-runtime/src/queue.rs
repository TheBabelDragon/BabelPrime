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
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            if stem != rec.id.0 {
                return Err(format!(
                    "record id {:?} does not match filename stem {:?}",
                    rec.id.0, stem
                ));
            }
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
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "unknown.json".into());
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
    pub fn read_lease(&self, id: &JobId) -> Result<Option<WorkerLease>, RuntimeError> {
        let path = self.lock_path(id);
        if !path.exists() {
            return Ok(None);
        }
        let text = fs::read_to_string(&path)?;
        if let Ok(lease) = serde_json::from_str::<WorkerLease>(&text) {
            return Ok(Some(lease));
        }
        let mut lines = text.lines();
        let worker_id = lines.next().unwrap_or("").to_string();
        let ts: u64 = lines.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        if worker_id.is_empty() {
            return Ok(None);
        }
        Ok(Some(WorkerLease {
            worker_id,
            lease_token: String::new(),
            claimed_at_ms: ts,
            heartbeat_ms: ts,
        }))
    }
    pub fn write_lease(&self, id: &JobId, lease: &WorkerLease) -> Result<(), RuntimeError> {
        let path = self.lock_path(id);
        let tmp = path.with_extension("lock.tmp");
        {
            let mut f = File::create(&tmp)?;
            f.write_all(&serde_json::to_vec_pretty(lease)?)?;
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
        let Some(mut lease) = self.read_lease(id)? else {
            return Err(RuntimeError::LeaseMismatch("no lease".into()));
        };
        if lease.worker_id != worker_id || lease.lease_token != lease_token {
            return Err(RuntimeError::LeaseMismatch(format!(
                "expected {}/{}, got {}/{}",
                lease.worker_id, lease.lease_token, worker_id, lease_token
            )));
        }
        lease.heartbeat_ms = now_ms();
        self.write_lease(id, &lease)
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
    fn new_lease_token() -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(now_ms().to_le_bytes());
        h.update(std::process::id().to_le_bytes());
        hex::encode(&h.finalize()[..16])
    }
    fn try_claim(
        &self,
        rec: &mut JobRecord,
        worker_id: &str,
    ) -> Result<Option<JobRecord>, RuntimeError> {
        let lock = self.lock_path(&rec.id);
        let token = Self::new_lease_token();
        let now = now_ms();
        let lease = WorkerLease {
            worker_id: worker_id.to_string(),
            lease_token: token.clone(),
            claimed_at_ms: now,
            heartbeat_ms: now,
        };
        match OpenOptions::new().write(true).create_new(true).open(&lock) {
            Ok(mut f) => {
                f.write_all(&serde_json::to_vec_pretty(&lease)?)?;
                f.sync_all()?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                match self.read_lease(&rec.id)? {
                    Some(existing) if !existing.is_expired(now_ms(), self.cfg.lease_timeout_ms) => {
                        return Ok(None);
                    }
                    _ => {
                        self.write_lease(&rec.id, &lease)?;
                    }
                }
                match self.read_lease(&rec.id)? {
                    Some(got) if got.worker_id == worker_id && got.lease_token == token => {}
                    _ => return Ok(None),
                }
            }
            Err(e) => return Err(e.into()),
        }
        let mut fresh = self.load(&rec.id)?;
        if !fresh.state.is_claimable() {
            let _ = self.release_lock_if_owner(&rec.id, worker_id, &token);
            return Ok(None);
        }
        let from = format!("{:?}", fresh.state);
        fresh.state = JobState::Running;
        fresh.worker_id = Some(worker_id.to_string());
        fresh.claimed_at_unix_ms = Some(now);
        fresh.lease_token = Some(token);
        fresh.updated_at_unix_ms = now;
        self.write_record_atomic(&fresh)?;
        self.emit(&fresh, JobEventKind::Claimed { worker_id: worker_id.to_string() })?;
        self.emit(&fresh, JobEventKind::StateChanged { from, to: "running".into() })?;
        Ok(Some(fresh))
    }
    /// Fail-closed ownership: worker_id and lease_token must both be non-empty
    /// and match the on-disk lease. A missing lease is not ownership.
    pub fn require_own_lease(
        &self,
        id: &JobId,
        worker_id: &str,
        lease_token: &str,
    ) -> Result<WorkerLease, RuntimeError> {
        if worker_id.is_empty() || lease_token.is_empty() {
            return Err(RuntimeError::LeaseMismatch(
                "worker_id and lease_token are required".into(),
            ));
        }
        let Some(lease) = self.read_lease(id)? else {
            return Err(RuntimeError::LeaseMismatch("no lease present".into()));
        };
        if lease.worker_id != worker_id || lease.lease_token != lease_token {
            return Err(RuntimeError::LeaseMismatch(format!(
                "expected {}/{}, got {}/{}",
                lease.worker_id, lease.lease_token, worker_id, lease_token
            )));
        }
        Ok(lease)
    }
    pub fn release_lock_if_owner(
        &self,
        id: &JobId,
        worker_id: &str,
        lease_token: &str,
    ) -> Result<bool, RuntimeError> {
        match self.read_lease(id)? {
            None => Ok(true),
            Some(lease) => {
                let owns = !worker_id.is_empty()
                    && !lease_token.is_empty()
                    && lease.worker_id == worker_id
                    && lease.lease_token == lease_token;
                let stale = lease.is_expired(now_ms(), self.cfg.lease_timeout_ms);
                if owns || stale {
                    let _ = fs::remove_file(self.lock_path(id));
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
        }
    }
    pub fn release_lock(&self, id: &JobId) -> Result<(), RuntimeError> {
        let lock = self.lock_path(id);
        if lock.exists() {
            fs::remove_file(lock)?;
        }
        Ok(())
    }
    pub fn recover_stale_claims(&self) -> Result<usize, RuntimeError> {
        let mut n = 0;
        let timeout = self.cfg.lease_timeout_ms;
        for rec in self.list()? {
            if rec.state != JobState::Running {
                continue;
            }
            let now = now_ms();
            let abandoned = match self.read_lease(&rec.id)? {
                None => true,
                Some(lease) => lease.is_expired(now, timeout),
            };
            if !abandoned {
                continue;
            }
            let now2 = now_ms();
            let still = match self.read_lease(&rec.id)? {
                None => true,
                Some(lease) => lease.is_expired(now2, timeout),
            };
            if still {
                self.mark_interrupted(&rec.id, "stale claim: lease expired or lock missing")?;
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
        if let Some(lease) = self.read_lease(id)? {
            if lease.is_expired(now_ms(), self.cfg.lease_timeout_ms) {
                let _ = fs::remove_file(self.lock_path(id));
            }
        }
        self.emit(&rec, JobEventKind::Cancelled)?;
        self.emit(&rec, JobEventKind::StateChanged { from, to: "cancelled".into() })?;
        Ok(rec)
    }
    pub fn commit_if_running(
        &self,
        job: &mut JobRecord,
        worker_id: &str,
        lease_token: &str,
    ) -> Result<(), RuntimeError> {
        let fresh = self.load(&job.id)?;
        if fresh.state == JobState::Cancelled {
            return Err(RuntimeError::Cancelled);
        }
        if fresh.state != JobState::Running {
            return Err(RuntimeError::InvalidTransition(format!(
                "expected running, found {:?}",
                fresh.state
            )));
        }
        self.require_own_lease(&job.id, worker_id, lease_token)?;
        self.write_record_atomic(job)?;
        Ok(())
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
            rec.worker_id = None;
            rec.lease_token = None;
            rec.claimed_at_unix_ms = None;
            rec.updated_at_unix_ms = now_ms();
            self.write_record_atomic(&rec)?;
            let _ = fs::remove_file(self.lock_path(id));
            self.emit(&rec, JobEventKind::StateChanged { from, to: "interrupted".into() })?;
            self.emit(&rec, JobEventKind::Error { message: reason.to_string() })?;
        }
        Ok(rec)
    }
}
