//! Short Weierstrass curves \(y^2 = x^3 + ax + b\) over \(\mathbb{F}_p\).

use num_bigint::BigUint;
use num_traits::{One, Zero};
use serde::{Deserialize, Serialize};

use crate::error::{CurveError, Result};
use crate::field::FieldElement;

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
    /// Construct and validate a nonsingular short Weierstrass curve.
    pub fn new(p: BigUint, a: BigUint, b: BigUint) -> Result<Self> {
        if p < BigUint::from(5u32) || (&p & BigUint::one()) == BigUint::zero() {
            return Err(CurveError::InvalidModulus);
        }
        let a = a % &p;
        let b = b % &p;
        let curve = Self {
            p,
            a,
            b,
            name: None,
        };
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
        // 4 a^3
        let a2 = (a * a) % p;
        let a3 = (&a2 * a) % p;
        let four_a3 = (&a3 * BigUint::from(4u32)) % p;
        // 27 b^2
        let b2 = (b * b) % p;
        let twenty_seven_b2 = (&b2 * BigUint::from(27u32)) % p;
        let inner = (four_a3 + twenty_seven_b2) % p;
        // -16 * inner  mod p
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
        // y^2 == x^3 + a x + b  (mod p)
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
        // y^2 = x^3 + 7 over a small prime
        let c = Curve::new(BigUint::from(17u32), BigUint::zero(), BigUint::from(7u32)).unwrap();
        assert!(!c.discriminant().is_zero());
    }

    #[test]
    fn singular_rejected() {
        // y^2 = x^3  (a=0,b=0) is singular
        let r = Curve::new(BigUint::from(17u32), BigUint::zero(), BigUint::zero());
        assert!(matches!(r, Err(CurveError::SingularCurve)));
    }

    #[test]
    fn point_on_curve() {
        let c = Curve::new(BigUint::from(17u32), BigUint::zero(), BigUint::from(7u32)).unwrap();
        // Find a point by search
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
