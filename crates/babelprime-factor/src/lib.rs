//! Factorization algorithms and job engine for BabelPrime.

use babelprime_arithmetic::{
    bit_length, gcd, mod_pow, parse_integer, perfect_power, ArithmeticError, CanonicalInteger,
};
use babelprime_checkpoint::{
    load_checkpoint, save_checkpoint, CheckpointConfig, CheckpointEnvelope, CheckpointError,
};
use babelprime_ecm::{ecm_stage1, EcmCheckpointState, EcmOutcome, EcmParams, ECM_ALGORITHM_ID};
use babelprime_primality::{is_probable_prime, miller_rabin, PrimalityStatus};
use babelprime_verify::verify_result;
use num_bigint::BigUint;
use num_traits::{One, Zero};
use rand::SeedableRng;
use rand_chacha::ChaCha20Rng;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use thiserror::Error;

pub const SCHEMA_VERSION: &str = "0.1.0";
pub const ALGORITHM_VERSION: &str = "0.2.0";

#[derive(Debug, Error)]
pub enum FactorError {
    #[error(transparent)]
    Arithmetic(#[from] ArithmeticError),
    #[error(transparent)]
    Checkpoint(#[from] CheckpointError),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("primality: {0}")]
    Primality(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Completeness {
    Complete,
    Partial,
    Incomplete,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    Verified,
    Unverified,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorPower {
    pub prime: String,
    pub exponent: u32,
    pub primality: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionMetadata {
    pub algorithms_used: Vec<String>,
    pub operations_estimate: u64,
    pub elapsed_ms: u64,
    pub budget_exhausted: bool,
    pub timed_out: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReproducibilityMetadata {
    pub seed: u64,
    pub config_hash: String,
    pub algorithm_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorizationResult {
    pub schema_version: String,
    pub algorithm_version: String,
    pub input_integer: String,
    pub discovered_factors: Vec<FactorPower>,
    pub primality_status: String,
    pub verification_status: VerificationStatus,
    pub completeness: Completeness,
    pub cofactor: Option<String>,
    pub execution_metadata: ExecutionMetadata,
    pub reproducibility_metadata: ReproducibilityMetadata,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorJobConfig {
    pub seed: u64,
    pub timeout_ms: u64,
    pub operation_budget: u64,
    pub mr_rounds: u32,
    pub trial_bound: u64,
    pub enable_rho: bool,
    pub enable_p1: bool,
    /// Enable ECM Stage 1 after trial / rho / p−1.
    pub enable_ecm: bool,
    /// ECM Stage 1 bound B1.
    pub ecm_b1: u64,
    /// Maximum ECM curves to attempt.
    pub ecm_max_curves: u32,
    /// Optional path for writing job checkpoints (curve-boundary for ECM).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_path: Option<PathBuf>,
    /// Optional path to resume from. Required validation; failure does not start fresh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_path: Option<PathBuf>,
    /// Write a checkpoint at least every this many estimated operations when set.
    #[serde(default)]
    pub checkpoint_interval_ops: u64,
    pub max_depth: u32,
}

impl Default for FactorJobConfig {
    fn default() -> Self {
        Self {
            seed: 0xB4B31,
            timeout_ms: 30_000,
            operation_budget: 10_000_000,
            mr_rounds: 16,
            trial_bound: 100_000,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            ecm_b1: 2_000,
            ecm_max_curves: 20,
            checkpoint_path: None,
            resume_path: None,
            checkpoint_interval_ops: 50_000,
            max_depth: 32,
        }
    }
}

impl FactorJobConfig {
    pub fn config_hash(&self) -> String {
        use sha2::{Digest, Sha256};
        let payload = serde_json::to_vec(self).unwrap_or_default();
        hex::encode(Sha256::digest(&payload))
    }
}

// NOTE: truncated for size — THIS IS WRONG, need full file
