//! Versioned runtime job types.

use babelprime_factor::{FactorJobConfig, FactorizationResult};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const RUNTIME_SCHEMA_VERSION: &str = "runtime-0.1.0";

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct JobId(pub String);

impl JobId {
    pub fn new() -> Self {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        h.update(t.to_le_bytes());
        h.update(std::process::id().to_le_bytes());
        let addr = &h as *const _ as usize;
        h.update(addr.to_le_bytes());
        Self(hex::encode(&h.finalize()[..16]))
    }

    /// Non-empty ASCII hex id, 8–128 chars.
    pub fn is_valid_format(s: &str) -> bool {
        let s = s.trim();
        !s.is_empty()
            && (8..=128).contains(&s.len())
            && s.chars().all(|c| c.is_ascii_hexdigit())
    }
}

impl Default for JobId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for JobId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Parse decimal or `0x`/`0X` hex. Never substitutes zero on failure.
pub fn parse_job_input(input: &str) -> Result<num_bigint::BigUint, crate::error::RuntimeError> {
    use num_traits::Num;
    let s = input.trim();
    if s.is_empty() {
        return Err(crate::error::RuntimeError::InvalidInput("empty input".into()));
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if hex.is_empty() || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(crate::error::RuntimeError::InvalidInput(format!(
                "invalid hexadecimal input: {s}"
            )));
        }
        return num_bigint::BigUint::from_str_radix(hex, 16).map_err(|e| {
            crate::error::RuntimeError::InvalidInput(format!("invalid hexadecimal input: {e}"))
        });
    }
    if !s.chars().all(|c| c.is_ascii_digit()) {
        return Err(crate::error::RuntimeError::InvalidInput(format!(
            "invalid decimal input: {s}"
        )));
    }
    s.parse::<num_bigint::BigUint>().map_err(|e| {
        crate::error::RuntimeError::InvalidInput(format!("invalid decimal input: {e}"))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Running,
    Paused,
    Interrupted,
    Completed,
    Partial,
    Failed,
    Cancelled,
}

impl JobState {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            JobState::Completed | JobState::Failed | JobState::Cancelled
        )
    }

    pub fn is_claimable(self) -> bool {
        matches!(
            self,
            JobState::Queued | JobState::Interrupted | JobState::Paused
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobLease {
    pub worker_id: String,
    pub lease_token: String,
    pub claimed_at_ms: u64,
    pub heartbeat_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointRef {
    pub path: PathBuf,
    pub integrity: String,
    pub algorithm: String,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerificationRecord {
    pub verified: bool,
    pub method: String,
    pub detail: String,
    pub verified_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobRecord {
    pub schema_version: String,
    pub id: JobId,
    pub input: String,
    pub state: JobState,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub attempt: u32,
    pub max_attempts: u32,
    pub lease: Option<JobLease>,
    pub checkpoint: Option<CheckpointRef>,
    pub result_path: Option<PathBuf>,
    pub verification: Option<VerificationRecord>,
    pub last_error: Option<String>,
    pub config: FactorJobConfig,
    pub strategy_hint: Option<String>,
}

impl JobRecord {
    pub fn new(input: impl Into<String>, config: FactorJobConfig) -> Self {
        let now = now_ms();
        Self {
            schema_version: RUNTIME_SCHEMA_VERSION.to_string(),
            id: JobId::new(),
            input: input.into(),
            state: JobState::Queued,
            created_at_ms: now,
            updated_at_ms: now,
            attempt: 0,
            max_attempts: 3,
            lease: None,
            checkpoint: None,
            result_path: None,
            verification: None,
            last_error: None,
            config,
            strategy_hint: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobEvent {
    pub job_id: JobId,
    pub ts_ms: u64,
    pub kind: JobEventKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum JobEventKind {
    Submitted,
    Claimed { worker_id: String },
    Heartbeat { worker_id: String },
    CheckpointSaved { path: String },
    Retry { attempt: u32, reason: String },
    Cancelled { reason: String },
    Verified { ok: bool, detail: String },
    Completed,
    Failed { reason: String },
    Recovered { from: String },
    Quarantined { reason: String },
    Error { message: String },
    Interrupted { reason: String },
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
