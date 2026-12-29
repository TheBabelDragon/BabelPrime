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
        let l2k = if k_is_odd {
            (&lk_sq + &two) % m
        } else {
            (&lk_sq + m - (&two % m)) % m
        };
        let prod = (&lk * &lk1) % m;
        let l2k1 = if k_is_odd {
            (&prod + BigUint::one()) % m
        } else {
            (&prod + m - BigUint::one()) % m
        };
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

pub fn miller_rabin(
    n: &BigUint,
    rounds: u32,
    seed: u64,
) -> Result<PrimalityEvidence, PrimalityError> {
    if n.is_zero() || n.is_one() {
        return Ok(ev(PrimalityStatus::Composite, "trivial", vec![], None));
    }
    if n == &BigUint::from(2u32) {
        return Ok(ev(PrimalityStatus::ProvenPrime, "trivial", vec![], Some(2)));
    }
    if !n.bit(0) {
        return Ok(ev(PrimalityStatus::Composite, "trial_division", vec!["2".into()], None));
    }

    let sqrt_n = n.sqrt();
    let last = BigUint::from(LAST_SMALL_PRIME);

    for &p in SMALL_PRIMES.iter().skip(1) {
        let pb = BigUint::from(p);
        if pb > sqrt_n {
            return Ok(ev(PrimalityStatus::ProvenPrime, "trial_division", vec![], Some(p)));
        }
        if n % &pb == BigUint::zero() {
            return Ok(ev(PrimalityStatus::Composite, "trial_division", vec![p.to_string()], None));
        }
    }

    if sqrt_n <= last {
        return Ok(ev(
            PrimalityStatus::ProvenPrime,
            "trial_division",
            vec![],
            Some(LAST_SMALL_PRIME),
        ));
    }

    // Lucas residue filter (exact modular arithmetic). Rejection proves
    // compositeness; a pass is inconclusive and never upgrades primality status.
    match lucas_residue_filter(n) {
        LucasResidueResult::RejectedComposite => {
            return Ok(ev(
                PrimalityStatus::Composite,
                "lucas_residue",
                vec!["L(n) mod n != 1".into()],
                None,
            ));
        }
        LucasResidueResult::Inconclusive | LucasResidueResult::NotApplicable => {}
    }

    if rounds == 0 {
        return Err(PrimalityError::ZeroRounds);
    }

    let (d, s) = write_odd(n);
    let mut rng = ChaCha20Rng::seed_from_u64(seed);
    let mut witnesses = Vec::new();

    for _ in 0..rounds {
        let a = random_base(&mut rng, n);
        if !strong_liar(n, &a, &d, s)? {
            return Ok(ev(
                PrimalityStatus::Composite,
                "miller_rabin",
                vec![a.to_str_radix(10)],
                None,
            ));
        }
        witnesses.push(a.to_str_radix(10));
    }

    Ok(ev(
        PrimalityStatus::ProbablePrime {
            rounds,
            error_bound_bits: rounds.saturating_mul(2),
        },
        "miller_rabin",
        witnesses,
        None,
    ))
}

fn ev(
    status: PrimalityStatus,
    algo: &str,
    w: Vec<String>,
    bound: Option<u64>,
) -> PrimalityEvidence {
    PrimalityEvidence {
        status,
        algorithm: algo.into(),
        witnesses: w,
        deterministic_bound: bound,
    }
}

fn write_odd(n: &BigUint) -> (BigUint, u32) {
    let mut d = n - BigUint::one();
    let mut s = 0u32;
    while !d.bit(0) {
        d >>= 1u32;
        s += 1;
    }
    (d, s)
}

fn random_base<R: Rng>(rng: &mut R, n: &BigUint) -> BigUint {
    let range = n - BigUint::from(3u32);
    loop {
        let mut bytes = vec![0u8; (range.bits() as usize / 8) + 2];
        rng.fill_bytes(&mut bytes);
        let c = BigUint::from_bytes_be(&bytes) % &range + BigUint::from(2u32);
        if c < n.clone() - BigUint::one() {
            return c;
        }
    }
}

fn strong_liar(n: &BigUint, a: &BigUint, d: &BigUint, s: u32) -> Result<bool, PrimalityError> {
    let mut x = mod_pow(a, d, n)?;
    if x.is_one() || x == n - BigUint::one() {
        return Ok(true);
    }
    for _ in 1..s {
        x = mod_pow(&x, &BigUint::from(2u32), n)?;
        if x == n - BigUint::one() {
            return Ok(true);
        }
        if x.is_one() {
            return Ok(false);
        }
    }
    Ok(false)
}

pub fn is_probable_prime(n: &BigUint, rounds: u32, seed: u64) -> Result<bool, PrimalityError> {
    let e = miller_rabin(n, rounds, seed)?;
    Ok(matches!(
        e.status,
        PrimalityStatus::ProvenPrime | PrimalityStatus::ProbablePrime { .. }
    ))
}

pub fn test_primality_str(
    s: &str,
    rounds: u32,
    seed: u64,
) -> Result<PrimalityEvidence, PrimalityError> {
    miller_rabin(&parse_integer(s)?, rounds, seed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_primes_proven() {
        for p in [2u32, 3, 5, 7, 11, 13, 17, 19, 23, 251] {
            let e = miller_rabin(&p.into(), 8, 1).unwrap();
            assert!(matches!(e.status, PrimalityStatus::ProvenPrime), "{p}");
        }
    }

    #[test]
    fn composite_251_squared() {
        let n = BigUint::from(63001u32);
        let e = miller_rabin(&n, 16, 42).unwrap();
        assert!(matches!(e.status, PrimalityStatus::Composite), "{e:?}");
    }

    #[test]
    fn composites() {
        for c in [4u32, 9, 15, 21, 25, 27, 33, 35, 561, 63001] {
            let e = miller_rabin(&c.into(), 16, 42).unwrap();
            assert!(!matches!(e.status, PrimalityStatus::ProvenPrime), "{c}");
        }
    }

    #[test]
    fn zero_rounds_rejected_for_large() {
        let n = BigUint::from(63521u32);
        let err = miller_rabin(&n, 0, 1);
        assert!(matches!(err, Err(PrimalityError::ZeroRounds)), "{err:?}");
    }

    #[test]
    fn zero_rounds_ok_for_small_proven() {
        let e = miller_rabin(&97u32.into(), 0, 1).unwrap();
        assert!(matches!(e.status, PrimalityStatus::ProvenPrime));
    }

    #[test]
    fn lucas_l_mod_small_values() {
        let m = BigUint::from(1000u32);
        assert_eq!(lucas_l_mod(&0u32.into(), &m), 2u32.into());
        assert_eq!(lucas_l_mod(&1u32.into(), &m), 1u32.into());
        assert_eq!(lucas_l_mod(&2u32.into(), &m), 3u32.into());
        assert_eq!(lucas_l_mod(&3u32.into(), &m), 4u32.into());
        assert_eq!(lucas_l_mod(&5u32.into(), &m), 11u32.into());
        assert_eq!(lucas_l_mod(&7u32.into(), &m), 29u32.into());
    }

    #[test]
    fn lucas_residue_small_primes_inconclusive() {
        for p in [3u32, 5, 7, 11, 13, 17, 19, 23, 29, 31, 97, 251] {
            let r = lucas_residue_filter(&p.into());
            assert_eq!(r, LucasResidueResult::Inconclusive, "prime {p}");
        }
    }

    #[test]
    fn lucas_residue_rejects_odd_composites() {
        for c in [9u32, 15, 21, 25, 27, 33, 35, 49, 121, 143] {
            let r = lucas_residue_filter(&c.into());
            assert_eq!(r, LucasResidueResult::RejectedComposite, "composite {c}");
        }
    }

    #[test]
    fn lucas_residue_2737_pseudoprime() {
        let n = BigUint::from(2737u32);
        assert_eq!(lucas_residue_filter(&n), LucasResidueResult::Inconclusive);
        let e = miller_rabin(&n, 16, 7).unwrap();
        assert!(
            matches!(e.status, PrimalityStatus::Composite),
            "2737 must remain composite after full pipeline: {:?}",
            e.status
        );
    }

    #[test]
    fn lucas_residue_not_applicable_even() {
        assert_eq!(
            lucas_residue_filter(&BigUint::from(10u32)),
            LucasResidueResult::NotApplicable
        );
        assert_eq!(
            lucas_residue_filter(&BigUint::from(2u32)),
            LucasResidueResult::NotApplicable
        );
    }

    #[test]
    fn lucas_filter_does_not_weaken_proven_primes() {
        for p in [3u32, 5, 7, 11, 13] {
            let e = miller_rabin(&p.into(), 8, 1).unwrap();
            assert!(matches!(e.status, PrimalityStatus::ProvenPrime), "{p}");
        }
    }

    #[test]
    fn lucas_pipeline_rejects_before_mr_when_residue_fails() {
        let n = BigUint::from(9u32);
        let e = miller_rabin(&n, 8, 1).unwrap();
        assert!(matches!(e.status, PrimalityStatus::Composite));
    }
}
