//! Elliptic-curve points in Jacobian coordinates.
//!
//! Affine \((x, y)\) corresponds to Jacobian \((X : Y : Z)\) with
//! \(x = X / Z^2\), \(y = Y / Z^3\). The point at infinity is \(Z = 0\).

use num_bigint::BigUint;
use num_traits::{One, Zero};
use serde::{Deserialize, Serialize};

use crate::curve::Curve;
use crate::error::{CurveError, Result};
use crate::field::FieldElement;

#[inline]
fn sub_mod(a: &BigUint, b: &BigUint, p: &BigUint) -> BigUint {
    if a >= b {
        a - b
    } else {
        p - (b - a)
    }
}

#[inline]
fn add_mod(a: &BigUint, b: &BigUint, p: &BigUint) -> BigUint {
    (a + b) % p
}

#[inline]
fn mul_mod(a: &BigUint, b: &BigUint, p: &BigUint) -> BigUint {
    (a * b) % p
}

/// Affine point representation (or infinity).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AffinePoint {
    Infinity,
    Finite { x: BigUint, y: BigUint },
}

/// Jacobian projective point on a curve.
#[derive(Clone, Debug)]
pub struct JacobianPoint {
    pub(crate) x: BigUint,
    pub(crate) y: BigUint,
    pub(crate) z: BigUint,
    pub(crate) curve: Curve,
}

impl JacobianPoint {
    /// Point at infinity on `curve`.
    pub fn infinity(curve: &Curve) -> Self {
        Self {
            x: BigUint::zero(),
            y: BigUint::one(),
            z: BigUint::zero(),
            curve: curve.clone(),
        }
    }

    pub fn is_infinity(&self) -> bool {
        self.z.is_zero()
    }

    /// Construct from validated affine coordinates.
    pub fn from_affine(curve: &Curve, x: BigUint, y: BigUint) -> Result<Self> {
        if x >= curve.p || y >= curve.p {
            return Err(CurveError::CoordinateOutOfRange);
        }
        if !curve.contains_affine(&x, &y) {
            return Err(CurveError::PointNotOnCurve);
        }
        Ok(Self {
            x,
            y,
            z: BigUint::one(),
            curve: curve.clone(),
        })
    }

    /// Convert to affine coordinates. Returns `AffinePoint::Infinity` when Z = 0.
    pub fn to_affine(&self) -> Result<AffinePoint> {
        if self.is_infinity() {
            return Ok(AffinePoint::Infinity);
        }
        let z = FieldElement::new(self.z.clone(), self.curve.p.clone())?;
        let z_inv = z.inv()?;
        let z2 = z_inv.square();
        let z3 = z2.mul(&z_inv)?;
        let x = FieldElement::new(self.x.clone(), self.curve.p.clone())?.mul(&z2)?;
        let y = FieldElement::new(self.y.clone(), self.curve.p.clone())?.mul(&z3)?;
        Ok(AffinePoint::Finite {
            x: x.value,
            y: y.value,
        })
    }

    /// Point negation: \((X : Y : Z) \mapsto (X : -Y : Z)\).
    pub fn neg(&self) -> Self {
        if self.is_infinity() {
            return self.clone();
        }
        let y = if self.y.is_zero() {
            BigUint::zero()
        } else {
            &self.curve.p - &self.y
        };
        Self {
            x: self.x.clone(),
            y,
            z: self.z.clone(),
            curve: self.curve.clone(),
        }
    }

    /// Point doubling in Jacobian coordinates.
    pub fn double(&self) -> Self {
        if self.is_infinity() || self.y.is_zero() {
            return Self::infinity(&self.curve);
        }
        let p = &self.curve.p;
        let a = &self.curve.a;

        let xx = mul_mod(&self.x, &self.x, p);
        let yy = mul_mod(&self.y, &self.y, p);
        let yyyy = mul_mod(&yy, &yy, p);
        let s = mul_mod(&mul_mod(&BigUint::from(4u32), &self.x, p), &yy, p);
        let z2 = mul_mod(&self.z, &self.z, p);
        let z4 = mul_mod(&z2, &z2, p);
        let m = add_mod(&mul_mod(&BigUint::from(3u32), &xx, p), &mul_mod(a, &z4, p), p);
        let m2 = mul_mod(&m, &m, p);
        let x3 = sub_mod(&m2, &mul_mod(&BigUint::from(2u32), &s, p), p);
        let y3 = {
            let t1 = mul_mod(&m, &sub_mod(&s, &x3, p), p);
            let t2 = mul_mod(&BigUint::from(8u32), &yyyy, p);
            sub_mod(&t1, &t2, p)
        };
        let z3 = mul_mod(&mul_mod(&BigUint::from(2u32), &self.y, p), &self.z, p);

        Self {
            x: x3,
            y: y3,
            z: z3,
            curve: self.curve.clone(),
        }
    }

    /// Point addition in Jacobian coordinates.
    pub fn add(&self, other: &Self) -> Result<Self> {
        if self.curve.p != other.curve.p
            || self.curve.a != other.curve.a
            || self.curve.b != other.curve.b
        {
            return Err(CurveError::InvalidParameters(
                "cannot add points on different curves".into(),
            ));
        }
        if self.is_infinity() {
            return Ok(other.clone());
        }
        if other.is_infinity() {
            return Ok(self.clone());
        }

        let p = &self.curve.p;

        let z2z2 = mul_mod(&other.z, &other.z, p);
        let u1 = mul_mod(&self.x, &z2z2, p);
        let z1z1 = mul_mod(&self.z, &self.z, p);
        let u2 = mul_mod(&other.x, &z1z1, p);
        let z2z2z2 = mul_mod(&z2z2, &other.z, p);
        let s1 = mul_mod(&self.y, &z2z2z2, p);
        let z1z1z1 = mul_mod(&z1z1, &self.z, p);
        let s2 = mul_mod(&other.y, &z1z1z1, p);

        if u1 == u2 {
            if s1 != s2 {
                return Ok(Self::infinity(&self.curve));
            }
            return Ok(self.double());
        }

        let h = sub_mod(&u2, &u1, p);
        let r = sub_mod(&s2, &s1, p);
        let h2 = mul_mod(&h, &h, p);
        let h3 = mul_mod(&h2, &h, p);
        let r2 = mul_mod(&r, &r, p);
        let u1h2 = mul_mod(&u1, &h2, p);
        let x3 = sub_mod(
            &sub_mod(&r2, &h3, p),
            &mul_mod(&BigUint::from(2u32), &u1h2, p),
            p,
        );
        let y3 = {
            let t = mul_mod(&r, &sub_mod(&u1h2, &x3, p), p);
            let s1h3 = mul_mod(&s1, &h3, p);
            sub_mod(&t, &s1h3, p)
        };
        let z3 = mul_mod(&mul_mod(&h, &self.z, p), &other.z, p);

        Ok(Self {
            x: x3,
            y: y3,
            z: z3,
            curve: self.curve.clone(),
        })
    }

    /// Scalar multiplication via double-and-add (left-to-right).
    /// Not constant-time. Only non-negative scalars are supported.
    pub fn scalar_mul(&self, k: &BigUint) -> Self {
        if k.is_zero() || self.is_infinity() {
            return Self::infinity(&self.curve);
        }
        let mut result = Self::infinity(&self.curve);
        let mut addend = self.clone();
        let mut exp = k.clone();
        while !exp.is_zero() {
            if (&exp & BigUint::one()) == BigUint::one() {
                result = result.add(&addend).expect("same curve");
            }
            addend = addend.double();
            exp >>= 1;
        }
        result
    }

    /// Verify that `n * self = O` (order divides `n`).
    pub fn order_divides(&self, n: &BigUint) -> bool {
        self.scalar_mul(n).is_infinity()
    }
}

/// Validate that affine point is on curve and, if `order` is given, that
/// `order * P = O`.
pub fn validate_point(
    curve: &Curve,
    x: &BigUint,
    y: &BigUint,
    order: Option<&BigUint>,
) -> Result<()> {
    let p = JacobianPoint::from_affine(curve, x.clone(), y.clone())?;
    if let Some(n) = order {
        if !p.order_divides(n) {
            return Err(CurveError::NotInSubgroup);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small_curve() -> Curve {
        Curve::new(BigUint::from(17u32), BigUint::from(2u32), BigUint::from(2u32)).unwrap()
    }

    fn any_point(c: &Curve) -> JacobianPoint {
        for x in 0u32..17 {
            for y in 0u32..17 {
                if c.contains_affine(&BigUint::from(x), &BigUint::from(y)) {
                    return JacobianPoint::from_affine(c, BigUint::from(x), BigUint::from(y))
                        .unwrap();
                }
            }
        }
        panic!("no point");
    }

    #[test]
    fn infinity_identity() {
        let c = small_curve();
        let o = JacobianPoint::infinity(&c);
        let pt = any_point(&c);
        let sum = o.add(&pt).unwrap();
        assert_eq!(sum.to_affine().unwrap(), pt.to_affine().unwrap());
    }

    #[test]
    fn add_neg_is_infinity() {
        let c = small_curve();
        let pt = any_point(&c);
        assert!(pt.add(&pt.neg()).unwrap().is_infinity());
    }

    #[test]
    fn double_matches_add() {
        let c = small_curve();
        let pt = any_point(&c);
        assert_eq!(pt.double().to_affine().unwrap(), pt.add(&pt).unwrap().to_affine().unwrap());
    }

    #[test]
    fn scalar_zero_is_infinity() {
        let pt = any_point(&small_curve());
        assert!(pt.scalar_mul(&BigUint::zero()).is_infinity());
    }

    #[test]
    fn scalar_one_is_self() {
        let pt = any_point(&small_curve());
        assert_eq!(pt.scalar_mul(&BigUint::one()).to_affine().unwrap(), pt.to_affine().unwrap());
    }

    #[test]
    fn add_associative_small() {
        let c = small_curve();
        let mut pts = Vec::new();
        for x in 0u32..17 {
            for y in 0u32..17 {
                if c.contains_affine(&BigUint::from(x), &BigUint::from(y)) {
                    pts.push(
                        JacobianPoint::from_affine(&c, BigUint::from(x), BigUint::from(y))
                            .unwrap(),
                    );
                    if pts.len() >= 3 {
                        break;
                    }
                }
            }
            if pts.len() >= 3 {
                break;
            }
        }
        let (a, b, d) = (&pts[0], &pts[1], &pts[2]);
        let left = a.add(b).unwrap().add(d).unwrap();
        let right = a.add(&b.add(d).unwrap()).unwrap();
        assert_eq!(left.to_affine().unwrap(), right.to_affine().unwrap());
    }

    #[test]
    fn scalar_distributivity() {
        let pt = any_point(&small_curve());
        let two = BigUint::from(2u32);
        let three = BigUint::from(3u32);
        let five = BigUint::from(5u32);
        let left = pt.scalar_mul(&five);
        let right = pt.scalar_mul(&two).add(&pt.scalar_mul(&three)).unwrap();
        assert_eq!(left.to_affine().unwrap(), right.to_affine().unwrap());
    }
}
