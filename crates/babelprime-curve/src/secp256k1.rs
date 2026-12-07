//! Standardized secp256k1 parameters (SEC 2 / Bitcoin).
//!
//! Parameters are taken from the public SEC 2 specification and must not be
//! modified. This module does **not** implement ECDSA signing, key storage,
//! or any wallet functionality.

use num_bigint::BigUint;
use num_traits::One;

use crate::curve::Curve;
use crate::error::{CurveError, Result};
use crate::field::parse_biguint;
use crate::point::{validate_point, AffinePoint, JacobianPoint};

/// Field prime \(p\).
pub fn field_prime() -> BigUint {
    parse_biguint("0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFEFFFFFC2F")
        .expect("valid constant")
}

/// Curve coefficient \(a = 0\).
pub fn coefficient_a() -> BigUint {
    BigUint::from(0u32)
}

/// Curve coefficient \(b = 7\).
pub fn coefficient_b() -> BigUint {
    BigUint::from(7u32)
}

/// Generator \(x\)-coordinate.
pub fn generator_x() -> BigUint {
    parse_biguint("0x79BE667EF9DCBBAC55A06295CE870B07029BFCDB2DCE28D959F2815B16F81798")
        .expect("valid constant")
}

/// Generator \(y\)-coordinate.
pub fn generator_y() -> BigUint {
    parse_biguint("0x483ADA7726A3C4655DA4FBFC0E1108A8FD17B448A68554199C47D08FFB10D4B8")
        .expect("valid constant")
}

/// Subgroup order \(n\).
pub fn subgroup_order() -> BigUint {
    parse_biguint("0xFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFEBAAEDCE6AF48A03BBFD25E8CD0364141")
        .expect("valid constant")
}

/// Cofactor \(h = 1\).
pub fn cofactor() -> BigUint {
    BigUint::one()
}

/// Construct the secp256k1 curve with validated parameters.
pub fn curve() -> Curve {
    Curve::new(field_prime(), coefficient_a(), coefficient_b())
        .expect("secp256k1 parameters are nonsingular")
        .with_name("secp256k1")
}

/// Return the generator as a Jacobian point.
pub fn generator() -> JacobianPoint {
    let c = curve();
    JacobianPoint::from_affine(&c, generator_x(), generator_y())
        .expect("secp256k1 generator is on the curve")
}

/// Full named-curve parameter set for serialization / CLI.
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

    /// Validate that the generator has the claimed order.
    pub fn validate_generator(&self) -> Result<()> {
        if !self.generator.order_divides(&self.order) {
            return Err(CurveError::InvalidGenerator);
        }
        if self.generator.is_infinity() {
            return Err(CurveError::InvalidGenerator);
        }
        Ok(())
    }
}

/// Load a named curve by identifier.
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

/// Validate a public point against secp256k1 (on-curve + subgroup via order).
///
/// Subgroup check: verify `n * P = O` where `n` is the secp256k1 group order.
/// This is sound for secp256k1 because the cofactor is 1, so the only subgroup
/// of order `n` is the full group of rational points. **Do not** reuse this
/// pattern for curves with cofactor `h > 1` without also clearing the cofactor
/// (e.g. multiply by `h` or use a dedicated cofactor-clearing method).
pub fn validate_secp256k1_point(x: &BigUint, y: &BigUint) -> Result<()> {
    let c = curve();
    validate_point(&c, x, y, Some(&subgroup_order()))
}

/// Serialize affine point to uncompressed SEC1 hex (04 || X || Y).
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
                return Err(CurveError::Serialization(
                    "coordinate length exceeds 32 bytes".into(),
                ));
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
    fn generator_on_curve() {
        let c = curve();
        assert!(c.contains_affine(&generator_x(), &generator_y()));
    }

    #[test]
    fn generator_order() {
        let g = generator();
        let n = subgroup_order();
        assert!(g.order_divides(&n));
        let n_minus_1 = &n - BigUint::one();
        assert!(!g.scalar_mul(&n_minus_1).is_infinity());
    }

    #[test]
    fn known_answer_2g() {
        let g = generator();
        let two = BigUint::from(2u32);
        let g2 = g.scalar_mul(&two);
        let aff = g2.to_affine().unwrap();
        match aff {
            AffinePoint::Finite { x, y } => {
                let expected_x = parse_biguint(
                    "0xC6047F9441ED7D6D3045406E95C07CD85C778E4B8CEF3CA7ABAC09B95C709EE5",
                )
                .unwrap();
                let expected_y = parse_biguint(
                    "0x1AE168FEA63DC339A3C58419466CEAEEF7F632653266D0E1236431A950CFE52A",
                )
                .unwrap();
                assert!(curve().contains_affine(&x, &y));
                assert_eq!(x, expected_x);
                assert_eq!(y, expected_y);
            }
            AffinePoint::Infinity => panic!("2G is not infinity"),
        }
    }

    #[test]
    fn load_named() {
        let p = load_named_curve("secp256k1").unwrap();
        assert_eq!(p.curve.name.as_deref(), Some("secp256k1"));
        assert!(p.validate_generator().is_ok());
    }

    #[test]
    fn invalid_point_rejected() {
        let r = validate_secp256k1_point(&BigUint::from(1u32), &BigUint::from(1u32));
        assert!(matches!(r, Err(CurveError::PointNotOnCurve)));
    }
}
