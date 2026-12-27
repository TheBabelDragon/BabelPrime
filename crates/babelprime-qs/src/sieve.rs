#![allow(
    unknown_lints,
    clippy::needless_range_loop,
    clippy::collapsible_if,
    clippy::single_match,
    clippy::needless_question_mark
)]
//! Correctness-first single-polynomial Quadratic Sieve.
//!
//! Scope (v0.1): relation collection around √n with exact smoothness trial
//! division over a Legendre/Tonelli–Shanks factor base, GF(2) dependency
//! extraction, and X² ≡ Y² (mod n) factor recovery via gcd(|X±Y|, n).
//! This is intentionally not a performance-oriented logarithmic sieve; the
//! polynomial is evaluated densely over a bounded interval and every candidate
//! is verified by exact division. Signed relations and exponent parity are
//! preserved throughout.
use babelprime_arithmetic::gcd;
use babelprime_linear_algebra::{BitRow, Gf2Matrix};
use num_bigint::{BigInt, BigUint, Sign};
use num_traits::{One, Signed, Zero};
use std::collections::BTreeSet;
use std::time::Instant;
use thiserror::Error;

pub const QS_ALGORITHM_ID: &str = "quadratic_sieve";
pub const QS_ALGORITHM_VERSION: &str = "0.1.0";

/// Hard caps to prevent unbounded allocation from oversized configuration.
pub const MAX_FACTOR_BASE_BOUND: u64 = 50_000;
pub const MAX_SIEVE_INTERVAL: u64 = 2_000_000;
pub const MAX_RELATIONS_HARD: usize = 50_000;
pub const MAX_DEPENDENCIES_HARD: usize = 4_096;
pub const MAX_OFFSET_BLOCKS: i64 = 64;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum QsError {
    #[error("invalid QS configuration: {0}")]
    InvalidConfig(String),
    #[error("operation budget exhausted")]
    BudgetExhausted,
    #[error("QS timed out")]
    Timeout,
    #[error("no factor found")]
    NoFactor,
    #[error("input too small for QS")]
    InputTooSmall,
    #[error("linear algebra: {0}")]
    LinAlg(String),
}
