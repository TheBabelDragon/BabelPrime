use thiserror::Error;

#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("job not found: {0}")]
    JobNotFound(String),
    #[error("invalid state transition: {0}")]
    InvalidTransition(String),
    #[error("claim failed: {0}")]
    ClaimFailed(String),
    #[error("malformed job record: {0}")]
    MalformedRecord(String),
    #[error("verification failed: {0}")]
    Verification(String),
    #[error("factorization error: {0}")]
    Factor(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("cancelled")]
    Cancelled,
    #[error("retry limit exceeded")]
    RetryLimitExceeded,
    #[error("lease ownership mismatch: {0}")]
    LeaseMismatch(String),
}
