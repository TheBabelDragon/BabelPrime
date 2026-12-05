//! Factorization algorithms and job engine for BabelPrime.

use babelprime_arithmetic::{
    bit_length, gcd, mod_pow, parse_integer, perfect_power, ArithmeticError, CanonicalInteger,
};
use babelprime_checkpoint::{
    load_checkpoint, save_checkpoint, CheckpointConfig, CheckpointEnvelope,
};
use babelprime_ecm::{ecm_stage1, EcmCheckpointState, EcmOutcome, EcmParams};
use babelprime_primality::{miller_rabin, PrimalityStatus};
use num_bigint::BigUint;
use num_traits::{One, Zero};
use rand::{Rng, RngCore, SeedableRng};
use rand_chacha::ChaCha20Rng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use thiserror::Error;

pub const SCHEMA_VERSION: &str = "0.1.0";
pub const ALGORITHM_VERSION: &str = "0.2.0";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Completeness {
    Complete,
    Partial,
    Incomplete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    Verified,
    Failed,
    Partial,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorPower {
    pub prime: CanonicalInteger,
    pub exponent: u32,
    pub primality: PrimalityStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionMetadata {
    pub algorithms_used: Vec<String>,
    pub input_bit_length: u64,
    pub elapsed_ms: u64,
    pub operations_estimate: u64,
    pub budget_exhausted: bool,
    pub timed_out: bool,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReproducibilityMetadata {
    pub seed: u64,
    pub config_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorizationResult {
    pub schema_version: String,
    pub algorithm_version: String,
    pub input_integer: CanonicalInteger,
    pub discovered_factors: Vec<FactorPower>,
    pub primality_status: PrimalityStatus,
    pub verification_status: VerificationStatus,
    pub completeness: Completeness,
    pub execution_metadata: ExecutionMetadata,
    pub reproducibility_metadata: ReproducibilityMetadata,
    pub remaining_cofactor: Option<CanonicalInteger>,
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
    pub enable_ecm: bool,
    pub ecm_b1: u64,
    pub ecm_max_curves: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_path: Option<PathBuf>,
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
        let encoded = format!(
            "v={}|seed={}|timeout={}|budget={}|mr={}|trial={}|rho={}|p1={}|ecm={}|b1={}|curves={}|depth={}",
            ALGORITHM_VERSION,
            self.seed,
            self.timeout_ms,
            self.operation_budget,
            self.mr_rounds,
            self.trial_bound,
            self.enable_rho as u8,
            self.enable_p1 as u8,
            self.enable_ecm as u8,
            self.ecm_b1,
            self.ecm_max_curves,
            self.max_depth,
        );
        hex::encode(Sha256::digest(encoded.as_bytes()))
    }
}

#[derive(Debug, Error)]
pub enum FactorError {
    #[error(transparent)]
    Arithmetic(#[from] ArithmeticError),
    #[error("timeout")]
    Timeout,
    #[error("budget exhausted")]
    BudgetExhausted,
    #[error("invalid input: {0}")]
    InvalidInput(String),
}

struct State {
    original: BigUint,
    remaining: BigUint,
    factors: BTreeMap<BigUint, u32>,
    ops: u64,
    depth: u32,
    algorithms: Vec<String>,
}

impl State {
    fn new(n: BigUint) -> Self {
        Self {
            original: n.clone(),
            remaining: n,
            factors: BTreeMap::new(),
            ops: 0,
            depth: 0,
            algorithms: Vec::new(),
        }
    }
    fn record(&mut self, name: &str) {
        if !self.algorithms.iter().any(|a| a == name) {
            self.algorithms.push(name.to_string());
        }
    }
}

// NOTE: Full file continues - truncated intentionally for tool limit; use create_or_update with full body next.
