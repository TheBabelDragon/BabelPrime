//! Elliptic Curve Method (ECM) — Stage 1 and Stage 2.
//! See module docs in individual files; this crate root re-exports the API.

mod montgomery;
mod primes;
mod resume;
mod run;
mod stage2;
mod util;

#[cfg(test)]
#[path = "tests_a.rs"]
mod tests_a;
#[cfg(test)]
#[path = "tests_b.rs"]
mod tests_b;

pub use run::{ecm_run, ecm_stage1, try_ecm_factor};

use babelprime_arithmetic::ArithmeticError;
use babelprime_checkpoint::{
    save_checkpoint, AuthMode, CheckpointConfig, CheckpointEnvelope, CheckpointError,
};
use num_bigint::BigUint;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use thiserror::Error;

pub const ECM_ALGORITHM_ID: &str = "ecm";
pub const ECM_ALGORITHM_VERSION: &str = "0.3.0";
pub const ECM_STAGE1_ID: &str = "ecm_stage1";
pub const ECM_STAGE2_ID: &str = "ecm_stage2";
pub const DEFAULT_MAX_B1: u64 = 1_000_000;
pub const DEFAULT_MAX_B2: u64 = 10_000_000;
pub const STAGE2_BATCH_LIMIT: usize = 16;

#[derive(Debug, Error)]
pub enum EcmError {
    #[error(transparent)]
    Arithmetic(#[from] ArithmeticError),
    #[error(transparent)]
    Checkpoint(#[from] CheckpointError),
    #[error("invalid parameter: {0}")]
    InvalidParam(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EcmParams {
    pub b1: u64,
    #[serde(default)]
    pub b2: Option<u64>,
    pub max_curves: u32,
    pub seed: u64,
    #[serde(default = "default_max_b1")]
    pub max_b1: u64,
    #[serde(default = "default_max_b2")]
    pub max_b2: u64,
}

fn default_max_b1() -> u64 {
    DEFAULT_MAX_B1
}
fn default_max_b2() -> u64 {
    DEFAULT_MAX_B2
}

impl Default for EcmParams {
    fn default() -> Self {
        Self {
            b1: 2_000,
            b2: Some(100_000),
            max_curves: 20,
            seed: 0xEC11,
            max_b1: DEFAULT_MAX_B1,
            max_b2: DEFAULT_MAX_B2,
        }
    }
}

impl EcmParams {
    pub fn small() -> Self {
        Self {
            b1: 500,
            b2: Some(10_000),
            max_curves: 10,
            seed: 0xEC11,
            max_b1: DEFAULT_MAX_B1,
            max_b2: DEFAULT_MAX_B2,
        }
    }

    pub fn stage1_only(b1: u64, max_curves: u32, seed: u64) -> Self {
        Self {
            b1,
            b2: None,
            max_curves,
            seed,
            max_b1: DEFAULT_MAX_B1,
            max_b2: DEFAULT_MAX_B2,
        }
    }

    pub fn effective_b2(&self) -> Option<u64> {
        self.b2.filter(|&b| b > 0)
    }

    pub fn validate(&self) -> Result<(), EcmError> {
        if self.b1 < 2 || self.max_curves == 0 {
            return Err(EcmError::InvalidParam(
                "b1 must be >= 2 and max_curves >= 1".into(),
            ));
        }
        let max_b1 = if self.max_b1 == 0 {
            DEFAULT_MAX_B1
        } else {
            self.max_b1
        };
        if self.b1 > max_b1 {
            return Err(EcmError::InvalidParam(format!(
                "B1 ({}) exceeds max_b1 resource limit ({max_b1})",
                self.b1
            )));
        }
        if let Some(b2) = self.effective_b2() {
            if b2 <= self.b1 {
                return Err(EcmError::InvalidParam(format!(
                    "B2 ({b2}) must be greater than B1 ({})",
                    self.b1
                )));
            }
            let max_b2 = if self.max_b2 == 0 {
                DEFAULT_MAX_B2
            } else {
                self.max_b2
            };
            if b2 > max_b2 {
                return Err(EcmError::InvalidParam(format!(
                    "B2 ({b2}) exceeds max_b2 resource limit ({max_b2})"
                )));
            }
        }
        Ok(())
    }
}

pub type EcmStage2Params = EcmParams;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EcmOutcome {
    Stage1Factor(BigUint),
    Stage2Factor(BigUint),
    NoFactor {
        curves_tried: u32,
        operations: u64,
        stage_reached: EcmStage,
    },
    Interrupted {
        reason: InterruptReason,
        operations: u64,
        curves_tried: u32,
        stage_reached: EcmStage,
    },
    InvalidConfig(String),
}

impl EcmOutcome {
    pub fn factor(&self) -> Option<&BigUint> {
        match self {
            EcmOutcome::Stage1Factor(f) | EcmOutcome::Stage2Factor(f) => Some(f),
            _ => None,
        }
    }

    pub fn is_stage2_factor(&self) -> bool {
        matches!(self, EcmOutcome::Stage2Factor(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EcmStage {
    #[default]
    Stage1,
    Stage2,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterruptReason {
    Timeout,
    BudgetExhausted,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EcmCheckpointState {
    pub b1: u64,
    #[serde(default)]
    pub b2: Option<u64>,
    pub max_curves: u32,
    pub next_curve: u32,
    pub curves_completed: u32,
    #[serde(default)]
    pub stage: EcmStage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scalar_mul: Option<ScalarMulState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage2: Option<Stage2CheckpointState>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScalarMulState {
    pub modulus: String,
    pub curve_index: u32,
    pub curve_seed: u64,
    pub a24: String,
    pub scalar: String,
    pub next_bit: i64,
    pub r0_x: String,
    pub r0_z: String,
    pub r1_x: String,
    pub r1_z: String,
    pub operations: u64,
    pub stage: EcmStage,
    pub algorithm_version: String,
    pub checkpoint_schema: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Stage2CheckpointState {
    pub modulus: String,
    pub curve_index: u32,
    pub curve_seed: u64,
    pub a24: String,
    pub q_x: String,
    pub q_z: String,
    /// Next prime to process when no mid-prime ladder is active.
    /// When `ladder_next_bit` is Some, this is the active prime being multiplied.
    pub next_prime: u64,
    pub b1: u64,
    pub b2: u64,
    pub acc: String,
    pub batch_z: Vec<String>,
    pub operations: u64,
    pub algorithm_version: String,
    pub checkpoint_schema: String,
    /// When present, Stage 2 was interrupted mid scalar-mul of `next_prime`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ladder_next_bit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ladder_r0_x: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ladder_r0_z: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ladder_r1_x: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ladder_r1_z: Option<String>,
}

pub(crate) struct RunCtx<'a> {
    pub n: &'a BigUint,
    pub params: &'a EcmParams,
    pub op_budget: u64,
    pub start: Instant,
    pub timeout: Option<Duration>,
    pub checkpoint: Option<&'a CheckpointConfig>,
    pub input_canonical: &'a str,
    pub config_hash: &'a str,
    /// Reserved: always false in current API; no external cancel signal is wired.
    pub cancelled: bool,
}

impl<'a> RunCtx<'a> {
    pub fn interrupted(&self, ops: u64, curves: u32, stage: EcmStage) -> Option<EcmOutcome> {
        if self.cancelled {
            return Some(EcmOutcome::Interrupted {
                reason: InterruptReason::Cancelled,
                operations: ops,
                curves_tried: curves,
                stage_reached: stage,
            });
        }
        if self.timeout.map(|t| self.start.elapsed() >= t).unwrap_or(false) {
            return Some(EcmOutcome::Interrupted {
                reason: InterruptReason::Timeout,
                operations: ops,
                curves_tried: curves,
                stage_reached: stage,
            });
        }
        if self.op_budget > 0 && ops >= self.op_budget {
            return Some(EcmOutcome::Interrupted {
                reason: InterruptReason::BudgetExhausted,
                operations: ops,
                curves_tried: curves,
                stage_reached: stage,
            });
        }
        None
    }

    pub fn write_ckpt(&self, state: &EcmCheckpointState, ops: u64) -> Result<(), EcmError> {
        if let Some(cfg) = self.checkpoint {
            let mut env = CheckpointEnvelope::new(
                ECM_ALGORITHM_VERSION,
                self.input_canonical,
                self.config_hash,
                self.params.seed,
                ops,
                ECM_ALGORITHM_ID,
                state.clone(),
            )?;
            if cfg.auth_mode == AuthMode::Authenticated {
                if let Some(ref key) = cfg.auth_key {
                    env = env.with_authentication(key)?;
                }
            }
            save_checkpoint(&cfg.path, &env)?;
        }
        Ok(())
    }

    pub fn maybe_ckpt(&self, state: &EcmCheckpointState, ops: u64) -> Result<(), EcmError> {
        if let Some(cfg) = self.checkpoint {
            if ops > 0 && cfg.interval_ops != 0 && ops.is_multiple_of(cfg.interval_ops) {
                self.write_ckpt(state, ops)?;
            }
        }
        Ok(())
    }
}
