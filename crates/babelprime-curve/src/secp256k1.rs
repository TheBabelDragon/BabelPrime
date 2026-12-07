//! Standardized secp256k1 parameters (SEC 2 / Bitcoin).
//!
//! This module does **not** implement ECDSA signing, key storage, or wallets.

use num_bigint::BigUint;
use num_traits::One;

use crate::curve::Curve;
use crate::error::{CurveError, Result};
use crate::field::parse_biguint;
use crate::point::{validate_point_exact_order, AffinePoint, JacobianPoint};

pub fn field_prime() -> BigUint {
    parse_biguint("0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFEFFFFFC2F")
        .expect("valid constant")
}

pub fn coefficient_a() -> BigUint {
    BigUint::from(0u32)
}

pub fn coefficient_b() -> BigUint {
    BigUint::from(7u32)
}

pub fn generator_x() -> BigUint {
    parse_biguint("0x79BE667EF9DCBBAC55A06295CE870B07029BFCDB2DCE28D959F2815B16F81798")
        .expect("valid constant")
}

pub fn generator_y() -> BigUint {
    parse_biguint("0x483ADA7726A3C4655DA4FBFC0E1108A8FD17B448A68554199C47D08FFB10D4B8")
        .expect("valid constant")
}

pub fn subgroup_order() -> BigUint {
    parse_biguint("0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFEBAAEDCE6AF48A03BBFD25E8CD0364141")
        .expect("valid constant")
}

pub fn cofactor() -> BigUint {
    BigUint::one()
}

pub fn curve() -> Curve {
    Curve::new(field_prime(), coefficient_a(), coefficient_b())
        .expect("secp256k1 parameters are nonsingular")
        .with_name("secp256k1")
}

pub fn generator() -> JacobianPoint {
    let c = curve();
    JacobianPoint::from_affine(&c, generator_x(), generator_y())
        .expect("secp256k1 generator is on the curve")
}

#[derive(Clone, Debug)]
pub struct Secp256k1Params {
    pub curve: Curve,
    pub generator: JacobianPoint,
    pub order: BigUint,
    pub cofactor: BigUint,
}

impl Secp256k1Params {
    pub fn load() -> Self {
        Self {
            curve: curve(),
            generator: generator(),
            order: subgroup_order(),
            cofactor: cofactor(),
        }
    }

    /// Generator non-infinity, on-curve, and exact order `n` (secp256k1 `n` is prime).
    pub fn validate_generator(&self) -> Result<()> {
        if self.generator.is_infinity() {
            return Err(CurveError::InvalidGenerator);
        }
        match self.generator.has_exact_order(&self.order) {
            Ok(true) => {}
            Ok(false) => return Err(CurveError::InvalidGenerator),
            Err(e) => return Err(e),
        }
        let n_minus_1 = &self.order - BigUint::one();
        if self.generator.scalar_mul(&n_minus_1).is_infinity() {
            return Err(CurveError::InvalidGenerator);
        }
        Ok(())
    }
}

pub fn load_named_curve(id: &str) -> Result<Secp256k1Params> {
    match id.to_ascii_lowercase().as_str() {
        "secp256k1" | "sec256k1" => {
            let p = Secp256k1Params::load();
            p.validate_generator()?;
            Ok(p)
        }
        other => Err(CurveError::UnsupportedCurve(other.to_string())),
    }
}

/// On-curve + exact order `n`. Sound for secp256k1 because cofactor is 1.
/// Do **not** reuse for curves with `h > 1` without cofactor clearing.
pub fn validate_secp256k1_point(x: &BigUint, y: &BigUint) -> Result<()> {
    let c = curve();
    validate_point_exact_order(&c, x, y, &subgroup_order())
}

pub fn point_to_uncompressed_hex(pt: &AffinePoint) -> Result<String> {
    match pt {
        AffinePoint::Infinity => Err(CurveError::Serialization(
            "cannot serialize point at infinity as uncompressed SEC1".into(),
        )),
        AffinePoint::Finite { x, y } => {
            let mut xb = x.to_bytes_be();
            let mut yb = y.to_bytes_be();
            while xb.len() < 32 {
                xb.insert(0, 0);
            }
            while yb.len() < 32 {
                yb.insert(0, 0);
            }
            if xb.len() != 32 || yb.len() != 32 {
                return Err(CurveError::Serialization("coordinate length exceeds 32 bytes".into()));
            }
            let mut out = Vec::with_capacity(65);
            out.push(0x04);
            out.extend_from_slice(&xb);
            out.extend_from_slice(&yb);
            Ok(hex::encode(out))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use num_traits::One;

    #[test]
    fn parameters_match_sec2() {
        assert_eq!(coefficient_a(), BigUint::from(0u32));
        assert_eq!(coefficient_b(), BigUint::from(7u32));
        assert_eq!(cofactor(), BigUint::one());
        let c = curve();
        assert_eq!(c.p(), &field_prime());
    }

    #[test]
    fn generator_on_curve_non_infinity() {
        let g = generator();
        assert!(!g.is_infinity());
        assert!(curve().contains_affine(&generator_x(), &generator_y()));
    }

    #[test]
    fn generator_exact_order() {
        let params = Secp256k1Params::load();
        assert!(params.validate_generator().is_ok());
        let n = subgroup_order();
        assert!(params.generator.order_divides(&n));
        let n_minus_1 = &n - BigUint::one();
        assert!(!params.generator.scalar_mul(&n_minus_1).is_infinity());
    }

    #[test]
    fn known_answer_2g() {
        let g2 = generator().scalar_mul(&BigUint::from(2u32));
        match g2.to_affine().unwrap() {
            AffinePoint::Finite { x, y } => {
                let expected_x = parse_biguint(
                    "0xC6047F9441ED7D6D3045406E95C07CD85C778E4B8CEF3CA7ABAC09B95C709EE5",
                )
                .unwrap();
                let expected_y = parse_biguint(
                    "0x1AE168FEA63DC339A3C58419466CEAEEF7F632653266D0E1236431A950CFE52A",
                )
                .unwrap();
                assert_eq!(x, expected_x);
                assert_eq!(y, expected_y);
            }
            AffinePoint::Infinity => panic!("2G is not infinity"),
        }
    }

    #[test]
    fn known_answer_3g() {
        let g = generator();
        let g3 = g.scalar_mul(&BigUint::from(3u32));
        let via_add = g.double().add(&g).unwrap();
        assert_eq!(g3.to_affine().unwrap(), via_add.to_affine().unwrap());
        assert!(!g3.is_infinity());
    }

    #[test]
    fn load_named() {
        let p = load_named_curve("secp256k1").unwrap();
        assert_eq!(p.curve.name(), Some("secp256k1"));
    }

    #[test]
    fn invalid_point_rejected() {
        let r = validate_secp256k1_point(&BigUint::from(1u32), &BigUint::from(1u32));
        assert!(matches!(r, Err(CurveError::PointNotOnCurve)));
    }
}
