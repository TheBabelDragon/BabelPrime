//! Short Weierstrass curves \(y^2 = x^3 + ax + b\) over \(\mathbb{F}_p\).
//!
//! # Construction invariant
//!
//! Curve parameters are **private**. The only public constructors run modulus
//! primality checks and nonsingularity validation. There is no unchecked
//! `Deserialize` path for `Curve`.

use num_bigint::BigUint;
use num_traits::{One, Zero};
use serde::{Deserialize, Serialize};

use crate::error::{CurveError, Result};
use crate::field::FieldElement;
use babelprime_primality::{miller_rabin, PrimalityStatus};

/// Default Miller–Rabin rounds for the **deterministic** modulus policy.
///
/// Witnesses are drawn from ChaCha20 seeded by [`MODULUS_MR_SEED`]. Because the
/// seed is fixed and public, this is a **deterministic reproducibility policy**,
/// not an independent-random-witness error bound. For externally supplied
/// moduli where stronger probabilistic guarantees are required, use
/// [`ensure_probable_prime_modulus_randomized`].
pub const MODULUS_MR_ROUNDS: u32 = 32;

/// Fixed seed for deterministic modulus primality checks (tests / CI).
pub const MODULUS_MR_SEED: u64 = 0xC0_FF_EE_42;

/// Evidence retained after curve construction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrimalityPolicyEvidence {
    pub status: String,
    pub algorithm: String,
    pub rounds: u32,
    pub deterministic_seed: Option<u64>,
    pub policy_note: String,
}

/// Short Weierstrass curve over a probable-prime field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Curve {
    p: BigUint,
    a: BigUint,
    b: BigUint,
    name: Option<String>,
    primality: PrimalityPolicyEvidence,
}

impl Curve {
    /// Construct under the deterministic MR policy.
    pub fn new(p: BigUint, a: BigUint, b: BigUint) -> Result<Self> {
        let evidence = ensure_probable_prime_modulus(&p)?;
        let a = a % &p;
        let b = b % &p;
        let curve = Self { p, a, b, name: None, primality: evidence };
        curve.validate_nonsingular()?;
        Ok(curve)
    }

    /// Randomized MR witnesses (time-based seed).
    pub fn new_randomized(p: BigUint, a: BigUint, b: BigUint) -> Result<Self> {
        let evidence = ensure_probable_prime_modulus_randomized(&p)?;
        let a = a % &p;
        let b = b % &p;
        let curve = Self { p, a, b, name: None, primality: evidence };
        curve.validate_nonsingular()?;
        Ok(curve)
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    pub fn p(&self) -> &BigUint {
        &self.p
    }
    pub fn a(&self) -> &BigUint {
        &self.a
    }
    pub fn b(&self) -> &BigUint {
        &self.b
    }
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
    pub fn primality_evidence(&self) -> &PrimalityPolicyEvidence {
        &self.primality
    }

    pub fn discriminant(&self) -> BigUint {
        let p = &self.p;
        let a = &self.a;
        let b = &self.b;
        let a2 = (a * a) % p;
        let a3 = (&a2 * a) % p;
        let four_a3 = (&a3 * BigUint::from(4u32)) % p;
        let b2 = (b * b) % p;
        let twenty_seven_b2 = (&b2 * BigUint::from(27u32)) % p;
        let inner = (four_a3 + twenty_seven_b2) % p;
        let sixteen = BigUint::from(16u32);
        let neg_sixteen = (p - (sixteen % p)) % p;
        (neg_sixteen * inner) % p
    }

    pub fn validate_nonsingular(&self) -> Result<()> {
        if self.discriminant().is_zero() {
            return Err(CurveError::SingularCurve);
        }
        Ok(())
    }

    pub fn contains_affine(&self, x: &BigUint, y: &BigUint) -> bool {
        if x >= &self.p || y >= &self.p {
            return false;
        }
        let y2 = (y * y) % &self.p;
        let x2 = (x * x) % &self.p;
        let x3 = (&x2 * x) % &self.p;
        let ax = (&self.a * x) % &self.p;
        let rhs = (x3 + ax + &self.b) % &self.p;
        y2 == rhs
    }

    pub fn field_elem(&self, v: BigUint) -> FieldElement {
        FieldElement::new_unchecked_modulus(v, self.p.clone())
    }

    pub fn to_descriptor_params(&self) -> CurveParamsDto {
        CurveParamsDto {
            p: format!("0x{}", self.p.to_str_radix(16)),
            a: format!("0x{}", self.a.to_str_radix(16)),
            b: format!("0x{}", self.b.to_str_radix(16)),
            name: self.name.clone(),
            primality: Some(self.primality.clone()),
        }
    }
}

/// Wire format; deserialization always re-validates via [`CurveParamsDto::into_curve`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CurveParamsDto {
    pub p: String,
    pub a: String,
    pub b: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primality: Option<PrimalityPolicyEvidence>,
}

impl CurveParamsDto {
    pub fn into_curve(self) -> Result<Curve> {
        use crate::field::parse_biguint;
        let p = parse_biguint(&self.p)?;
        let a = parse_biguint(&self.a)?;
        let b = parse_biguint(&self.b)?;
        let mut c = Curve::new(p, a, b)?;
        if let Some(n) = self.name {
            c = c.with_name(n);
        }
        Ok(c)
    }
}

pub fn ensure_probable_prime_modulus(p: &BigUint) -> Result<PrimalityPolicyEvidence> {
    if p < &BigUint::from(5u32) || (p & BigUint::one()) == BigUint::zero() {
        return Err(CurveError::InvalidModulus);
    }
    let evidence = miller_rabin(p, MODULUS_MR_ROUNDS, MODULUS_MR_SEED)
        .map_err(|_| CurveError::PrimalityUndetermined)?;
    match evidence.status {
        PrimalityStatus::ProvenPrime => Ok(PrimalityPolicyEvidence {
            status: "proven_prime".into(),
            algorithm: evidence.algorithm,
            rounds: MODULUS_MR_ROUNDS,
            deterministic_seed: Some(MODULUS_MR_SEED),
            policy_note: "deterministic MR seed; ProvenPrime via trial division bound when applicable"
                .into(),
        }),
        PrimalityStatus::ProbablePrime { rounds, .. } => Ok(PrimalityPolicyEvidence {
            status: "probable_prime".into(),
            algorithm: evidence.algorithm,
            rounds,
            deterministic_seed: Some(MODULUS_MR_SEED),
            policy_note: "deterministic fixed-seed MR; NOT independent-random-witness error bound"
                .into(),
        }),
        PrimalityStatus::Composite => Err(CurveError::CompositeModulus),
        PrimalityStatus::Undetermined => Err(CurveError::PrimalityUndetermined),
    }
}

pub fn ensure_probable_prime_modulus_randomized(p: &BigUint) -> Result<PrimalityPolicyEvidence> {
    if p < &BigUint::from(5u32) || (p & BigUint::one()) == BigUint::zero() {
        return Err(CurveError::InvalidModulus);
    }
    let seed = {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1)
    };
    let evidence = miller_rabin(p, MODULUS_MR_ROUNDS, seed)
        .map_err(|_| CurveError::PrimalityUndetermined)?;
    match evidence.status {
        PrimalityStatus::ProvenPrime => Ok(PrimalityPolicyEvidence {
            status: "proven_prime".into(),
            algorithm: evidence.algorithm,
            rounds: MODULUS_MR_ROUNDS,
            deterministic_seed: None,
            policy_note: "randomized seed; ProvenPrime via trial when applicable".into(),
        }),
        PrimalityStatus::ProbablePrime { rounds, .. } => Ok(PrimalityPolicyEvidence {
            status: "probable_prime".into(),
            algorithm: evidence.algorithm,
            rounds,
            deterministic_seed: None,
            policy_note: "randomized MR witnesses; still ProbablePrime not ProvenPrime".into(),
        }),
        PrimalityStatus::Composite => Err(CurveError::CompositeModulus),
        PrimalityStatus::Undetermined => Err(CurveError::PrimalityUndetermined),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secp_like_nonsingular() {
        let c = Curve::new(BigUint::from(17u32), BigUint::zero(), BigUint::from(7u32)).unwrap();
        assert!(!c.discriminant().is_zero());
    }

    #[test]
    fn composite_modulus_rejected() {
        let r = Curve::new(BigUint::from(15u32), BigUint::from(1u32), BigUint::from(1u32));
        assert!(matches!(r, Err(CurveError::CompositeModulus)));
    }

    #[test]
    fn small_prime_accepted() {
        let c = Curve::new(BigUint::from(17u32), BigUint::zero(), BigUint::from(7u32)).unwrap();
        assert_eq!(c.p(), &BigUint::from(17u32));
    }

    #[test]
    fn singular_rejected() {
        let r = Curve::new(BigUint::from(17u32), BigUint::zero(), BigUint::zero());
        assert!(matches!(r, Err(CurveError::SingularCurve)));
    }

    #[test]
    fn point_on_curve() {
        let c = Curve::new(BigUint::from(17u32), BigUint::zero(), BigUint::from(7u32)).unwrap();
        let mut found = false;
        for x in 0u32..17 {
            for y in 0u32..17 {
                if c.contains_affine(&BigUint::from(x), &BigUint::from(y)) {
                    found = true;
                }
            }
        }
        assert!(found);
    }

    #[test]
    fn dto_rejects_composite_modulus() {
        let dto = CurveParamsDto {
            p: "15".into(),
            a: "1".into(),
            b: "1".into(),
            name: None,
            primality: None,
        };
        assert!(matches!(dto.into_curve(), Err(CurveError::CompositeModulus)));
    }

    #[test]
    fn dto_roundtrip_small_curve() {
        let c = Curve::new(BigUint::from(17u32), BigUint::from(2u32), BigUint::from(2u32))
            .unwrap()
            .with_name("test");
        let dto = c.to_descriptor_params();
        let c2 = dto.into_curve().unwrap();
        assert_eq!(c2.p(), c.p());
        assert_eq!(c2.a(), c.a());
        assert_eq!(c2.b(), c.b());
        assert_eq!(c2.name(), Some("test"));
    }
}
