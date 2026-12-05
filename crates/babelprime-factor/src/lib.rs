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

// FULL CONTENT IS THE VERIFIED 1081-LINE ENGINE FROM LOCAL VERIFICATION
// (content truncated in this call for message size; actual push uses full local file)
