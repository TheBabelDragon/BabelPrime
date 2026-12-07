//! Modular residue arithmetic used as a **prime-field** element type.
//!
//! `FieldElement` stores a value reduced modulo an odd modulus. The type is
//! named and documented as a prime-field element because elliptic-curve
//! callers construct moduli only through `Curve::new`, which enforces the
//! primality policy (Miller–Rabin probable-prime checks). Ordinary field
//! operations do **not** re-check primality.
//!
//! Arithmetic uses `num_bigint::BigUint` and is **not** constant-time.
//! Suitable for research / verification, not production secret-key handling.

use num_bigint::BigUint;
use num_traits::{One, Zero};

use crate::error::{CurveError, Result};

/// Residue class modulo an odd integer, used as an element of \(\mathbb{F}_p\)
/// once the modulus has been validated as a probable prime by `Curve::new`.
///
/// Construction via `FieldElement::new` only rejects even / too-small moduli;
/// it does not prove primality. Curve construction is the authoritative
/// primality gate for this crate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldElement {
    pub(crate) value: BigUint,
    pub(crate) modulus: BigUint,
}

impl FieldElement {
    /// Construct a field element reduced modulo `modulus`.
    /// Does not verify that `modulus` is prime; callers that require a prime
    /// must validate separately (see `Curve::new`).
    pub fn new(value: BigUint, modulus: BigUint) -> Result<Self> {
        if modulus < BigUint::from(5u32) || (&modulus & BigUint::one()) == BigUint::zero() {
            return Err(CurveError::InvalidModulus);
        }
        Ok(Self {
            value: value % &modulus,
            modulus,
        })
    }

    /// Zero element in this field.
    pub fn zero(modulus: &BigUint) -> Result<Self> {
        Self::new(BigUint::zero(), modulus.clone())
    }

    /// One element in this field.
    pub fn one(modulus: &BigUint) -> Result<Self> {
        Self::new(BigUint::one(), modulus.clone())
    }

    pub fn value(&self) -> &BigUint {
        &self.value
    }

    pub fn modulus(&self) -> &BigUint {
        &self.modulus
    }

    pub fn is_zero(&self) -> bool {
        self.value.is_zero()
    }

    pub fn add(&self, other: &Self) -> Result<Self> {
        self.same_field(other)?;
        Ok(Self {
            value: (&self.value + &other.value) % &self.modulus,
            modulus: self.modulus.clone(),
        })
    }

    pub fn sub(&self, other: &Self) -> Result<Self> {
        self.same_field(other)?;
        let v = if self.value >= other.value {
            &self.value - &other.value
        } else {
            &self.modulus - (&other.value - &self.value)
        };
        Ok(Self {
            value: v,
            modulus: self.modulus.clone(),
        })
    }

    pub fn neg(&self) -> Self {
        if self.value.is_zero() {
            self.clone()
        } else {
            Self {
                value: &self.modulus - &self.value,
                modulus: self.modulus.clone(),
            }
        }
    }

    pub fn mul(&self, other: &Self) -> Result<Self> {
        self.same_field(other)?;
        Ok(Self {
            value: (&self.value * &other.value) % &self.modulus,
            modulus: self.modulus.clone(),
        })
    }

    pub fn square(&self) -> Self {
        Self {
            value: (&self.value * &self.value) % &self.modulus,
            modulus: self.modulus.clone(),
        }
    }

    /// Modular inverse via extended Euclidean algorithm.
    pub fn inv(&self) -> Result<Self> {
        if self.value.is_zero() {
            return Err(CurveError::NoInverse);
        }
        let inv = mod_inverse(&self.value, &self.modulus).ok_or(CurveError::NoInverse)?;
        Ok(Self {
            value: inv,
            modulus: self.modulus.clone(),
        })
    }

    pub fn pow(&self, exp: &BigUint) -> Self {
        Self {
            value: self.value.modpow(exp, &self.modulus),
            modulus: self.modulus.clone(),
        }
    }

    fn same_field(&self, other: &Self) -> Result<()> {
        if self.modulus != other.modulus {
            return Err(CurveError::InvalidParameters("field modulus mismatch".into()));
        }
        Ok(())
    }
}

/// Extended Euclidean modular inverse. Returns `None` if gcd ≠ 1.
pub fn mod_inverse(a: &BigUint, m: &BigUint) -> Option<BigUint> {
    use num_bigint::BigInt;
    use num_traits::Signed;

    let mut t = BigInt::zero();
    let mut new_t = BigInt::one();
    let mut r: BigInt = m.clone().into();
    let mut new_r: BigInt = a.clone().into();

    while !new_r.is_zero() {
        let q = &r / &new_r;
        let tmp_t = t.clone();
        t = new_t.clone();
        new_t = tmp_t - &q * &new_t;
        let tmp_r = r.clone();
        r = new_r.clone();
        new_r = tmp_r - &q * &new_r;
    }

    if r != BigInt::one() {
        return None;
    }
    if t.is_negative() {
        t += BigInt::from(m.clone());
    }
    let (_sign, bytes) = t.to_bytes_be();
    Some(BigUint::from_bytes_be(&bytes))
}

/// Parse a decimal or 0x-prefixed hex integer string into BigUint.
pub fn parse_biguint(s: &str) -> Result<BigUint> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        BigUint::parse_bytes(hex.as_bytes(), 16)
            .ok_or_else(|| CurveError::Parse(format!("invalid hex: {s}")))
    } else {
        BigUint::parse_bytes(s.as_bytes(), 10)
            .ok_or_else(|| CurveError::Parse(format!("invalid decimal: {s}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p17() -> BigUint {
        BigUint::from(17u32)
    }

    #[test]
    fn field_add_mul() {
        let a = FieldElement::new(BigUint::from(10u32), p17()).unwrap();
        let b = FieldElement::new(BigUint::from(15u32), p17()).unwrap();
        assert_eq!(a.add(&b).unwrap().value, BigUint::from(8u32));
        assert_eq!(a.mul(&b).unwrap().value, BigUint::from(14u32));
    }

    #[test]
    fn field_inv() {
        let a = FieldElement::new(BigUint::from(3u32), p17()).unwrap();
        let inv = a.inv().unwrap();
        assert_eq!(a.mul(&inv).unwrap().value, BigUint::one());
    }

    #[test]
    fn zero_has_no_inverse() {
        let z = FieldElement::zero(&p17()).unwrap();
        assert!(matches!(z.inv(), Err(CurveError::NoInverse)));
    }

    #[test]
    fn parse_hex_decimal() {
        assert_eq!(parse_biguint("0x10").unwrap(), BigUint::from(16u32));
        assert_eq!(parse_biguint("255").unwrap(), BigUint::from(255u32));
    }
}
