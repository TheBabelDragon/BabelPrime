//! Short Weierstrass curves \(y^2 = x^3 + ax + b\) over \(\mathbb{F}_p\).

use num_bigint::BigUint;
use num_traits::{One, Zero};
use serde::{Deserialize, Serialize};

use crate::error::{CurveError, Result};
use crate::field::FieldElement;
use babelprime_primality::{miller_rabin, PrimalityStatus};

/// Default Miller–Rabin rounds for modulus primality policy.
pub const MODULUS_MR_ROUNDS: u32 = 32;

/// Fixed seed for deterministic modulus primality checks.
pub const MODULUS_MR_SEED: u64 = 0xC0_FF_EE_42;

/// Short Weierstrass curve parameters over a prime field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Curve {
    /// Field prime modulus `p`.
    pub p: BigUint,
    /// Coefficient `a`.
    pub a: BigUint,
    /// Coefficient `b`.
    pub b: BigUint,
    /// Optional human-readable name (e.g. "secp256k1").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl Curve {
    /// Construct and validate a nonsingular short Weierstrass curve over a
    /// **probable prime** field.
    ///
    /// Primality policy: the modulus must be an odd integer `> 3` and must
    /// pass Miller–Rabin with [`MODULUS_MR_ROUNDS`] rounds (deterministic seed
    /// [`MODULUS_MR_SEED`]). Status must be `ProvenPrime` or `ProbablePrime`;
    /// `Composite` and `Undetermined` are rejected. Primality is checked once
    /// at construction; field arithmetic does not re-validate.
    pub fn new(p: BigUint, a: BigUint, b: BigUint) -> Result<Self> {
        if p < BigUint::from(5u32) || (&p & BigUint::one()) == BigUint::zero() {
            return Err(CurveError::InvalidModulus);
        }
        let evidence = miller_rabin(&p, MODULUS_MR_ROUNDS, MODULUS_MR_SEED)
            .map_err(|_| CurveError::PrimalityUndetermined)?;
        match evidence.status {
            PrimalityStatus::ProvenPrime | PrimalityStatus::ProbablePrime { .. } => {}
            PrimalityStatus::Composite => return Err(CurveError::CompositeModulus),
            PrimalityStatus::Undetermined => return Err(CurveError::PrimalityUndetermined),
        }
        let a = a % &p;
        let b = b % &p;
        let curve = Self { p, a, b, name: None };
        curve.validate_nonsingular()?;
        Ok(curve)
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Discriminant \(\Delta = -16(4a^3 + 27b^2)\). Non-zero iff nonsingular.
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

    /// Return `true` if affine `(x, y)` satisfies the curve equation.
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

    pub fn field_elem(&self, v: BigUint) -> Result<FieldElement> {
        FieldElement::new(v, self.p.clone())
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
        assert_eq!(c.p, BigUint::from(17u32));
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
                    break;
                }
            }
        }
        assert!(found);
    }
}
