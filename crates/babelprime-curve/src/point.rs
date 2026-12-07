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
    pub fn infinity(curve: &Curve) -> Self {
        Self { x: BigUint::zero(), y: BigUint::one(), z: BigUint::zero(), curve: curve.clone() }
    }

    pub fn is_infinity(&self) -> bool {
        self.z.is_zero()
    }

    pub fn curve(&self) -> &Curve {
        &self.curve
    }

    pub fn from_affine(curve: &Curve, x: BigUint, y: BigUint) -> Result<Self> {
        if x >= *curve.p() || y >= *curve.p() {
            return Err(CurveError::CoordinateOutOfRange);
        }
        if !curve.contains_affine(&x, &y) {
            return Err(CurveError::PointNotOnCurve);
        }
        Ok(Self { x, y, z: BigUint::one(), curve: curve.clone() })
    }

    pub fn to_affine(&self) -> Result<AffinePoint> {
        if self.is_infinity() {
            return Ok(AffinePoint::Infinity);
        }
        let z = FieldElement::new_unchecked_modulus(self.z.clone(), self.curve.p().clone());
        let z_inv = z.inv()?;
        let z2 = z_inv.square();
        let z3 = z2.mul(&z_inv)?;
        let x =
            FieldElement::new_unchecked_modulus(self.x.clone(), self.curve.p().clone()).mul(&z2)?;
        let y =
            FieldElement::new_unchecked_modulus(self.y.clone(), self.curve.p().clone()).mul(&z3)?;
        Ok(AffinePoint::Finite { x: x.value, y: y.value })
    }

    pub fn neg(&self) -> Self {
        if self.is_infinity() {
            return self.clone();
        }
        let y = if self.y.is_zero() { BigUint::zero() } else { self.curve.p() - &self.y };
        Self { x: self.x.clone(), y, z: self.z.clone(), curve: self.curve.clone() }
    }

    pub fn double(&self) -> Self {
        if self.is_infinity() || self.y.is_zero() {
            return Self::infinity(&self.curve);
        }
        let p = self.curve.p();
        let a = self.curve.a();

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

        Self { x: x3, y: y3, z: z3, curve: self.curve.clone() }
    }

    pub fn add(&self, other: &Self) -> Result<Self> {
        if self.curve.p() != other.curve.p()
            || self.curve.a() != other.curve.a()
            || self.curve.b() != other.curve.b()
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

        let p = self.curve.p();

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
        let x3 = sub_mod(&sub_mod(&r2, &h3, p), &mul_mod(&BigUint::from(2u32), &u1h2, p), p);
        let y3 = {
            let t = mul_mod(&r, &sub_mod(&u1h2, &x3, p), p);
            let s1h3 = mul_mod(&s1, &h3, p);
            sub_mod(&t, &s1h3, p)
        };
        let z3 = mul_mod(&mul_mod(&h, &self.z, p), &other.z, p);

        Ok(Self { x: x3, y: y3, z: z3, curve: self.curve.clone() })
    }

    /// Scalar multiplication via double-and-add. Non-negative scalars only.
    /// Not constant-time.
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

    /// True if `n * self = O`.
    /// Proves order of `self` **divides** `n`. Does not prove exact order `n`.
    pub fn order_divides(&self, n: &BigUint) -> bool {
        self.scalar_mul(n).is_infinity()
    }

    /// Returns `Ok(true)` iff the order of `self` is **exactly** `n`.
    ///
    /// Criterion: `nP = O` and `(n/q)P != O` for every distinct prime `q | n`.
    /// If prime divisors of `n` cannot be determined, returns
    /// `Err(ExactOrderFactorizationUnavailable)` rather than claiming success.
    pub fn has_exact_order(&self, n: &BigUint) -> Result<bool> {
        if self.is_infinity() || n.is_zero() || n.is_one() {
            return Ok(false);
        }
        if !self.order_divides(n) {
            return Ok(false);
        }
        let primes = distinct_prime_divisors(n)?;
        for q in &primes {
            let n_div_q = n / q;
            if self.order_divides(&n_div_q) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Distinct prime divisors of `n`. Local trial division + primality policy.
/// Does not call or modify `babelprime-factor`.
fn distinct_prime_divisors(n: &BigUint) -> Result<Vec<BigUint>> {
    if n.is_zero() || n.is_one() {
        return Ok(Vec::new());
    }
    match babelprime_primality::miller_rabin(n, 16, 0xC0FFEE) {
        Ok(ev)
            if matches!(
                ev.status,
                babelprime_primality::PrimalityStatus::ProvenPrime
                    | babelprime_primality::PrimalityStatus::ProbablePrime { .. }
            ) =>
        {
            return Ok(vec![n.clone()]);
        }
        Ok(_) => {}
        Err(_) => return Err(CurveError::ExactOrderFactorizationUnavailable),
    }
    let mut m = n.clone();
    let mut primes: Vec<BigUint> = Vec::new();
    if !m.bit(0) {
        primes.push(BigUint::from(2u32));
        while !m.bit(0) {
            m >>= 1;
        }
    }
    let mut d = BigUint::from(3u32);
    while &d * &d <= m {
        if &m % &d == BigUint::zero() {
            primes.push(d.clone());
            while &m % &d == BigUint::zero() {
                m /= &d;
            }
        }
        d += BigUint::from(2u32);
    }
    if m > BigUint::one() {
        match babelprime_primality::miller_rabin(&m, 16, 0xC0FFEE) {
            Ok(ev)
                if matches!(
                    ev.status,
                    babelprime_primality::PrimalityStatus::ProvenPrime
                        | babelprime_primality::PrimalityStatus::ProbablePrime { .. }
                ) =>
            {
                primes.push(m);
            }
            _ => return Err(CurveError::ExactOrderFactorizationUnavailable),
        }
    }
    Ok(primes)
}

/// Subgroup membership: on-curve and order **divides** `n` (when provided).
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

/// Exact-order validation: on-curve and order **exactly** `n`.
pub fn validate_point_exact_order(
    curve: &Curve,
    x: &BigUint,
    y: &BigUint,
    order: &BigUint,
) -> Result<()> {
    let p = JacobianPoint::from_affine(curve, x.clone(), y.clone())?;
    match p.has_exact_order(order)? {
        true => Ok(()),
        false => Err(CurveError::ExactOrderFailed),
    }
}

#[cfg(test)]
fn affine_add_ref(curve: &Curve, p: &AffinePoint, q: &AffinePoint) -> Result<AffinePoint> {
    match (p, q) {
        (AffinePoint::Infinity, r) | (r, AffinePoint::Infinity) => Ok(r.clone()),
        (AffinePoint::Finite { x: x1, y: y1 }, AffinePoint::Finite { x: x2, y: y2 }) => {
            let pmod = curve.p();
            if x1 == x2 {
                if y1 != y2 || y1.is_zero() {
                    return Ok(AffinePoint::Infinity);
                }
                let num = (BigUint::from(3u32) * x1 * x1 + curve.a()) % pmod;
                let den = (BigUint::from(2u32) * y1) % pmod;
                let den_inv = crate::field::mod_inverse(&den, pmod).ok_or(CurveError::NoInverse)?;
                let lam = (&num * &den_inv) % pmod;
                let x3 = (&lam * &lam + pmod - (BigUint::from(2u32) * x1 % pmod) % pmod) % pmod;
                let y3 = (&lam * (x1 + pmod - &x3) % pmod + pmod - y1) % pmod;
                Ok(AffinePoint::Finite { x: x3, y: y3 })
            } else {
                let num = (y2 + pmod - y1) % pmod;
                let den = (x2 + pmod - x1) % pmod;
                let den_inv = crate::field::mod_inverse(&den, pmod).ok_or(CurveError::NoInverse)?;
                let lam = (&num * &den_inv) % pmod;
                let x3 = (&lam * &lam + pmod - x1 + pmod - x2) % pmod;
                let y3 = (&lam * (x1 + pmod - &x3) % pmod + pmod - y1) % pmod;
                Ok(AffinePoint::Finite { x: x3, y: y3 })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small_curve() -> Curve {
        Curve::new(BigUint::from(17u32), BigUint::from(2u32), BigUint::from(2u32)).unwrap()
    }

    fn all_points(c: &Curve) -> Vec<JacobianPoint> {
        let mut pts = Vec::new();
        for x in 0u32..17 {
            for y in 0u32..17 {
                if c.contains_affine(&BigUint::from(x), &BigUint::from(y)) {
                    pts.push(
                        JacobianPoint::from_affine(c, BigUint::from(x), BigUint::from(y)).unwrap(),
                    );
                }
            }
        }
        pts
    }

    #[test]
    fn infinity_identity_both_sides() {
        let c = small_curve();
        let o = JacobianPoint::infinity(&c);
        for pt in all_points(&c) {
            assert_eq!(o.add(&pt).unwrap().to_affine().unwrap(), pt.to_affine().unwrap());
            assert_eq!(pt.add(&o).unwrap().to_affine().unwrap(), pt.to_affine().unwrap());
        }
    }

    #[test]
    fn add_neg_is_infinity() {
        let c = small_curve();
        for pt in all_points(&c) {
            assert!(pt.add(&pt.neg()).unwrap().is_infinity());
        }
    }

    #[test]
    fn double_matches_add() {
        let c = small_curve();
        for pt in all_points(&c) {
            assert_eq!(pt.double().to_affine().unwrap(), pt.add(&pt).unwrap().to_affine().unwrap());
        }
    }

    #[test]
    fn jacobian_matches_affine_ref() {
        let c = small_curve();
        let pts = all_points(&c);
        for i in 0..pts.len().min(4) {
            for j in 0..pts.len().min(4) {
                let a = pts[i].to_affine().unwrap();
                let b = pts[j].to_affine().unwrap();
                let jac = pts[i].add(&pts[j]).unwrap().to_affine().unwrap();
                let reference = affine_add_ref(&c, &a, &b).unwrap();
                assert_eq!(jac, reference);
            }
        }
    }

    #[test]
    fn scalar_zero_one() {
        let c = small_curve();
        for pt in all_points(&c) {
            assert!(pt.scalar_mul(&BigUint::zero()).is_infinity());
            assert_eq!(
                pt.scalar_mul(&BigUint::one()).to_affine().unwrap(),
                pt.to_affine().unwrap()
            );
        }
    }

    #[test]
    fn add_associative_small() {
        let c = small_curve();
        let pts = all_points(&c);
        assert!(pts.len() >= 3);
        for i in 0..3 {
            for j in 0..3 {
                for k in 0..3 {
                    let left = pts[i].add(&pts[j]).unwrap().add(&pts[k]).unwrap();
                    let right = pts[i].add(&pts[j].add(&pts[k]).unwrap()).unwrap();
                    assert_eq!(left.to_affine().unwrap(), right.to_affine().unwrap());
                }
            }
        }
    }

    #[test]
    fn scalar_distributivity() {
        let c = small_curve();
        let pt = &all_points(&c)[0];
        let two = BigUint::from(2u32);
        let three = BigUint::from(3u32);
        let five = BigUint::from(5u32);
        let left = pt.scalar_mul(&five);
        let right = pt.scalar_mul(&two).add(&pt.scalar_mul(&three)).unwrap();
        assert_eq!(left.to_affine().unwrap(), right.to_affine().unwrap());
    }

    #[test]
    fn affine_jacobian_roundtrip() {
        let c = small_curve();
        for pt in all_points(&c) {
            let aff = pt.to_affine().unwrap();
            if let AffinePoint::Finite { x, y } = aff {
                let back = JacobianPoint::from_affine(&c, x, y).unwrap();
                assert_eq!(back.to_affine().unwrap(), pt.to_affine().unwrap());
            }
        }
    }

    #[test]
    fn out_of_range_rejected() {
        let c = small_curve();
        let r = JacobianPoint::from_affine(&c, BigUint::from(100u32), BigUint::from(1u32));
        assert!(matches!(r, Err(CurveError::CoordinateOutOfRange)));
    }

    #[test]
    fn mismatched_curves_rejected() {
        let c1 = small_curve();
        let c2 =
            Curve::new(BigUint::from(19u32), BigUint::from(1u32), BigUint::from(1u32)).unwrap();
        let p1 = all_points(&c1)[0].clone();
        let mut p2 = None;
        for x in 0u32..19 {
            for y in 0u32..19 {
                if c2.contains_affine(&BigUint::from(x), &BigUint::from(y)) {
                    p2 = Some(
                        JacobianPoint::from_affine(&c2, BigUint::from(x), BigUint::from(y))
                            .unwrap(),
                    );
                    break;
                }
            }
            if p2.is_some() {
                break;
            }
        }
        assert!(p1.add(&p2.unwrap()).is_err());
    }

    /// y^2 = x^3 + 1 over F_13: group order 12. Point (2,3) has exact order 6.
    fn composite_order_curve() -> Curve {
        Curve::new(BigUint::from(13u32), BigUint::from(0u32), BigUint::from(1u32)).unwrap()
    }

    fn point_order_six(c: &Curve) -> JacobianPoint {
        JacobianPoint::from_affine(c, BigUint::from(2u32), BigUint::from(3u32)).unwrap()
    }

    #[test]
    fn order_divides_is_weaker_than_exact() {
        let c = composite_order_curve();
        let p = point_order_six(&c);
        let six = BigUint::from(6u32);
        let twelve = BigUint::from(12u32);
        assert!(p.order_divides(&six));
        assert!(p.order_divides(&twelve));
        assert_eq!(p.has_exact_order(&six).unwrap(), true);
        assert_eq!(p.has_exact_order(&twelve).unwrap(), false);
    }

    #[test]
    fn exact_order_rejects_proper_divisor() {
        let c = composite_order_curve();
        let p = point_order_six(&c);
        assert_eq!(p.has_exact_order(&BigUint::from(2u32)).unwrap(), false);
        assert_eq!(p.has_exact_order(&BigUint::from(3u32)).unwrap(), false);
        assert_eq!(p.has_exact_order(&BigUint::from(6u32)).unwrap(), true);
    }

    #[test]
    fn exact_order_false_positive_guard_composite_claim() {
        let c = composite_order_curve();
        let p = point_order_six(&c);
        let twelve = BigUint::from(12u32);
        assert!(p.order_divides(&twelve));
        assert!(!p.is_infinity());
        assert_eq!(p.has_exact_order(&twelve).unwrap(), false);
        let r = validate_point_exact_order(
            &c,
            &BigUint::from(2u32),
            &BigUint::from(3u32),
            &twelve,
        );
        assert!(matches!(r, Err(CurveError::ExactOrderFailed)));
    }

    #[test]
    fn exact_order_infinity_and_trivial_n() {
        let c = composite_order_curve();
        let o = JacobianPoint::infinity(&c);
        assert_eq!(o.has_exact_order(&BigUint::from(6u32)).unwrap(), false);
        let p = point_order_six(&c);
        assert_eq!(p.has_exact_order(&BigUint::zero()).unwrap(), false);
        assert_eq!(p.has_exact_order(&BigUint::one()).unwrap(), false);
    }
}
