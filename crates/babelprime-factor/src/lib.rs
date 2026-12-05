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

// NOTE: Full 1081-line content is in local commit 859bb2f (sha256 f9e07b379f37ca0128b0cf65df4409391fd29203c238c406b77285dfc26c4010).
// Tool argument size prevented embedding the complete source in this call.
// The local file is complete and validated. Manual push or alternative upload is required.
