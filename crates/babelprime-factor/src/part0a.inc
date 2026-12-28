
use babelprime_arithmetic::{
    bit_length, gcd, mod_pow, parse_integer, perfect_power, ArithmeticError, CanonicalInteger,
};
use babelprime_checkpoint::{
    load_checkpoint_with_auth, save_checkpoint, AuthKey, AuthKeyProvider,
    AuthMode, CheckpointConfig, CheckpointEnvelope,
};
use babelprime_ecm::{ecm_run, EcmCheckpointState, EcmOutcome, EcmParams, EcmStage};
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
pub const ALGORITHM_VERSION: &str = "0.4.0";

fn default_qs_fb() -> u64 { 100 }
fn default_qs_interval() -> u64 { 5000 }
fn default_qs_max_rel() -> u64 { 200 }
fn default_qs_max_deps() -> u64 { 32 }
fn default_qs_budget() -> u64 { 0 }  // 0 => use remaining global budget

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
    /// Stage 2 bound. 0 or absent => Stage 1 only.
    #[serde(default)]
    pub ecm_b2: u64,
    pub ecm_max_curves: u32,
    /// Opt-in Quadratic Sieve (disabled by default for stable existing behavior).
    #[serde(default)]
    pub enable_qs: bool,
    #[serde(default = "default_qs_fb")]
    pub qs_factor_base_bound: u64,
    #[serde(default = "default_qs_interval")]
    pub qs_sieve_interval: u64,
    #[serde(default = "default_qs_max_rel")]
    pub qs_max_relations: u64,
    #[serde(default = "default_qs_max_deps")]
    pub qs_max_dependencies: u64,
    /// Soft QS operation budget; 0 means use remaining global operation_budget.
    #[serde(default = "default_qs_budget")]
    pub qs_operation_budget: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_path: Option<PathBuf>,
    #[serde(default)]
    pub checkpoint_interval_ops: u64,
    /// Integrity-only (default) or require authenticated checkpoints.
    #[serde(default)]
    pub checkpoint_auth: AuthMode,
    /// Key id for authenticated checkpoints (material from env/file, never argv).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_key_id: Option<String>,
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
            ecm_b2: 0,
            ecm_max_curves: 20,
            enable_qs: false,
            qs_factor_base_bound: 100,
            qs_sieve_interval: 5000,
            qs_max_relations: 200,
            qs_max_dependencies: 32,
            qs_operation_budget: 0,
            checkpoint_path: None,
            resume_path: None,
            checkpoint_interval_ops: 50_000,
            checkpoint_auth: AuthMode::IntegrityOnly,
            checkpoint_key_id: None,
            max_depth: 32,
        }
    }
}

impl FactorJobConfig {
    pub fn config_hash(&self) -> String {
        // Algorithmic configuration only. Runtime limits (operation_budget,
        // timeout_ms) are excluded so a checkpoint written under a tight
        // interrupt budget can be resumed with a larger budget under the same
        // algorithm settings.
        let auth = match self.checkpoint_auth {
            AuthMode::IntegrityOnly => "integrity",
            AuthMode::Authenticated => "authenticated",
        };
        let encoded = format!(
            "v={}|seed={}|mr={}|trial={}|rho={}|p1={}|ecm={}|b1={}|b2={}|curves={}|qs={}|qsb={}|qsi={}|qsr={}|qsd={}|qso={}|depth={}|auth={}|kid={}",
            ALGORITHM_VERSION,
            self.seed,
            self.mr_rounds,
            self.trial_bound,
            self.enable_rho as u8,
            self.enable_p1 as u8,
            self.enable_ecm as u8,
            self.ecm_b1,
            self.ecm_b2,
            self.ecm_max_curves,
            self.enable_qs as u8,
            self.qs_factor_base_bound,
            self.qs_sieve_interval,
            self.qs_max_relations,
            self.qs_max_dependencies,
            self.qs_operation_budget,
            self.max_depth,
            auth,
            self.checkpoint_key_id.as_deref().unwrap_or("-"),
        );
        hex::encode(Sha256::digest(encoded.as_bytes()))
    }

    pub fn resolve_auth_key(&self) -> Result<Option<AuthKey>, FactorError> {
        if self.checkpoint_auth != AuthMode::Authenticated {
            return Ok(None);
        }
        let kid = self
            .checkpoint_key_id
            .clone()
            .unwrap_or_else(|| "default".into());
        if let Ok(path) = std::env::var("BABELPRIME_CHECKPOINT_KEY_FILE") {
            let provider = AuthKeyProvider::KeyFile {
                key_id: kid,
                path: PathBuf::from(path),
            };
            return provider
                .resolve()
                .map(Some)
                .map_err(|e| FactorError::InvalidInput(e.to_string()));
        }
        if let Ok(secret) = std::env::var("BABELPRIME_CHECKPOINT_KEY") {
            return AuthKey::new(kid, secret.into_bytes())
                .map(Some)
                .map_err(|e| FactorError::InvalidInput(e.to_string()));
        }
        Err(FactorError::InvalidInput(
            "checkpoint auth required but neither BABELPRIME_CHECKPOINT_KEY nor BABELPRIME_CHECKPOINT_KEY_FILE is set"
                .into(),
        ))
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
