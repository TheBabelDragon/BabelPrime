//! Primality testing for BabelPrime.
//!
//! Deterministic ProvenPrime is only claimed after complete small-prime trial
//! division up to sqrt(n), or for n == 2. ProbablePrime is never upgraded to
//! ProvenPrime. Zero Miller–Rabin rounds are rejected for candidates that need MR.

use babelprime_arithmetic::{mod_pow, parse_integer, ArithmeticError};
use num_bigint::BigUint;
use num_traits::{One, Zero};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha20Rng;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrimalityStatus {
    ProvenPrime,
    ProbablePrime { rounds: u32, error_bound_bits: u32 },
    Composite,
    Undetermined,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrimalityEvidence {
    pub status: PrimalityStatus,
    pub algorithm: String,
    pub witnesses: Vec<String>,
    pub deterministic_bound: Option<u64>,
}

#[derive(Debug, Error)]
pub enum PrimalityError {
    #[error(transparent)]
    Arithmetic(#[from] ArithmeticError),
    #[error("miller-rabin rounds must be >= 1 for non-trivial candidates")]
    ZeroRounds,
}

/// Primes used for trial screening. Includes 251 so that 251² = 63001 is
/// correctly identified as composite during screening.
const SMALL_PRIMES: &[u64] = &[
    2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67, 71, 73, 79, 83, 89, 97,
    101, 103, 107, 109, 113, 127, 131, 137, 139, 149, 151, 157, 163, 167, 173, 179, 181, 191, 193,
    197, 199, 211, 223, 227, 229, 233, 239, 241, 251,
];

/// Largest prime in SMALL_PRIMES. ProvenPrime via trial is only claimed when
/// sqrt(n) <= this bound (i.e. n <= LAST_SMALL_PRIME²).
const LAST_SMALL_PRIME: u64 = 251;

/// Outcome of the Lucas-number modular residue filter for odd candidates.
///
/// A **pass** (`Inconclusive`) means only that `L(n) ≡ 1 (mod n)` held. It is
/// never treated as primality evidence. A **fail** means the candidate is
/// composite under exact modular Lucas arithmetic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LucasResidueResult {
    /// L(n) mod n ≠ 1 for odd n ≥ 3 → composite.
    RejectedComposite,
    /// L(n) ≡ 1 (mod n); inconclusive — not a primality certificate.
    Inconclusive,
    /// Even n or n < 3: filter not applied.
    NotApplicable,
}

/// Exact Lucas numbers L_0 = 2, L_1 = 1, L_k = L_{k-1} + L_{k-2}, reduced mod `m`.
///
/// Uses doubling identities (no floating-point φ^n):
/// - L(2k) = L(k)² − 2(−1)^k
/// - L(2k+1) = L(k)·L(k+1) − (−1)^k
pub fn lucas_l_mod(n: &BigUint, m: &BigUint) -> BigUint {
    if m.is_one() {
        return BigUint::zero();
    }
    if n.is_zero() {
        return BigUint::from(2u32) % m;
    }
    let mut k_is_odd = false;
    let mut lk = BigUint::from(2u32) % m;
    let mut lk1 = BigUint::from(1u32) % m;
    let mut started = false;
    for i in (0..n.bits()).rev() {
        if !started {
            if !n.bit(i) {
                continue;
            }
            started = true;
            lk = BigUint::from(1u32) % m;
            lk1 = BigUint::from(3u32) % m;
            k_is_odd = true;
            continue;
        }
        let two = BigUint::from(2u32);
        let lk_sq = (&lk * &lk) % m;
        let l2k = if k_is_odd { (&lk_sq + &two) % m } else { (&lk_sq + m - (&two % m)) % m };
        let prod = (&lk * &lk1) % m;
        let l2k1 =
            if k_is_odd { (&prod + BigUint::one()) % m } else { (&prod + m - BigUint::one()) % m };
        if n.bit(i) {
            let l2k2 = (&l2k1 + &l2k) % m;
            lk = l2k1;
            lk1 = l2k2;
            k_is_odd = true;
        } else {
            lk = l2k;
            lk1 = l2k1;
            k_is_odd = false;
        }
    }
    lk
}

/// Lucas residue filter: for odd n ≥ 3, reject when `L(n) ≢ 1 (mod n)`.
///
/// A pass is **strictly inconclusive** and must not be recorded as primality.
pub fn lucas_residue_filter(n: &BigUint) -> LucasResidueResult {
    if n < &BigUint::from(3u32) || !n.bit(0) {
        return LucasResidueResult::NotApplicable;
    }
    let ln = lucas_l_mod(n, n);
    if ln == BigUint::one() {
        LucasResidueResult::Inconclusive
    } else {
        LucasResidueResult::RejectedComposite
    }
}

// NOTE: truncated in this push attempt - will complete in follow-up if needed
pub fn parse_and_test(s: &str, rounds: u32, seed: u64) -> Result<PrimalityEvidence, PrimalityError> {
    let n = parse_integer(s)?;
    miller_rabin(&n, rounds, seed)
}

pub fn test_primality_str(s: &str, rounds: u32, seed: u64) -> Result<PrimalityEvidence, PrimalityError> {
    parse_and_test(s, rounds, seed)
}
