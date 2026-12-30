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
        !s.is_empty() && (8..=128).contains(&s.len()) && s.chars().all(|c| c.is_ascii_hexdigit())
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
        matches!(self, JobState::Completed | JobState::Failed | JobState::Cancelled)
    }

    pub fn is_claimable(self) -> bool {
        matches!(self, JobState::Queued | JobState::Interrupted | JobState::Paused)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrategyProfile {
    #[default]
    Baseline,
    Conservative,
    Balanced,
    Research,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobSpec {
    pub schema_version: String,
    pub input: String,
    pub priority: i32,
    pub profile: StrategyProfile,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_override: Option<FactorJobConfig>,
    #[serde(default)]
    pub max_attempts: u32,
}

impl JobSpec {
    pub fn new(input: impl Into<String>) -> Self {
        Self {
            schema_version: RUNTIME_SCHEMA_VERSION.to_string(),
            input: input.into(),
            priority: 0,
            profile: StrategyProfile::Baseline,
            config_override: None,
            max_attempts: 3,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyDecision {
    pub profile: StrategyProfile,
    pub reason: String,
    pub config_hash: String,
    pub enable_qs: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerificationRecord {
    pub passed: bool,
    pub message: String,
    pub checked_at_unix_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobRecord {
    pub schema_version: String,
    pub id: JobId,
    pub spec: JobSpec,
    pub state: JobState,
    pub created_at_unix_ms: u64,
    pub updated_at_unix_ms: u64,
    pub attempt_count: u32,
    pub worker_id: Option<String>,
    pub claimed_at_unix_ms: Option<u64>,
    pub strategy: Option<StrategyDecision>,
    pub effective_config: Option<FactorJobConfig>,
    pub checkpoint_path: Option<PathBuf>,
    pub result_path: Option<PathBuf>,
    pub result: Option<FactorizationResult>,
    pub verification: Option<VerificationRecord>,
    pub last_error: Option<String>,
    pub events_path: Option<PathBuf>,
    /// Opaque claim ownership token for the current worker lease.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lease_token: Option<String>,
}

impl JobRecord {
    pub fn new(spec: JobSpec) -> Self {
        let now = now_ms();
        Self {
            schema_version: RUNTIME_SCHEMA_VERSION.to_string(),
            id: JobId::new(),
            spec,
            state: JobState::Queued,
            created_at_unix_ms: now,
            updated_at_unix_ms: now,
            attempt_count: 0,
            worker_id: None,
            claimed_at_unix_ms: None,
            strategy: None,
            effective_config: None,
            checkpoint_path: None,
            result_path: None,
            result: None,
            verification: None,
            last_error: None,
            events_path: None,
            lease_token: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum JobEventKind {
    Submitted,
    Claimed {
        worker_id: String,
    },
    StrategySelected {
        reason: String,
        profile: String,
    },
    AttemptStarted {
        attempt: u32,
    },
    CheckpointWritten {
        path: String,
    },
    ResumeAttempt {
        path: String,
    },
    AttemptFinished {
        attempt: u32,
        completeness: String,
        elapsed_ms: u64,
        operations: u64,
        budget_exhausted: bool,
        timed_out: bool,
    },
    Verification {
        passed: bool,
        message: String,
    },
    StateChanged {
        from: String,
        to: String,
    },
    RetryScheduled {
        attempt: u32,
        reason: String,
    },
    Cancelled,
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobEvent {
    pub schema_version: String,
    pub job_id: String,
    pub at_unix_ms: u64,
    #[serde(flatten)]
    pub kind: JobEventKind,
}

impl JobEvent {
    pub fn new(job_id: &str, kind: JobEventKind) -> Self {
        Self {
            schema_version: RUNTIME_SCHEMA_VERSION.to_string(),
            job_id: job_id.to_string(),
            at_unix_ms: now_ms(),
            kind,
        }
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
