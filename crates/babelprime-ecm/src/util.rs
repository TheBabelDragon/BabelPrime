//! Shared ECM helpers.
use crate::montgomery::{mod_add, mod_sub, Point};
use crate::{EcmError, EcmStage, ScalarMulState, ECM_ALGORITHM_VERSION};
use babelprime_arithmetic::{gcd, mod_inverse};
use num_bigint::BigUint;
use num_traits::{One, Zero};
use rand::{RngCore, SeedableRng};
use rand_chacha::ChaCha20Rng;

pub(crate) fn suyama_curve(
    sigma: &BigUint,
    n: &BigUint,
    ops: &mut u64,
) -> Result<(BigUint, Point), EcmError> {
    let sigma2 = (sigma * sigma) % n;
    *ops += 1;
    let u = mod_sub(&sigma2, &BigUint::from(5u32), n);
    let v = (BigUint::from(4u32) * sigma) % n;
    let vmu = mod_sub(&v, &u, n);
    let vmu3 = {
        let v2 = (&vmu * &vmu) % n;
        (&v2 * &vmu) % n
    };
    let three_u = (BigUint::from(3u32) * &u) % n;
    let num = (&vmu3 * &mod_add(&three_u, &v, n)) % n;
    let u3 = {
        let u2 = (&u * &u) % n;
        (&u2 * &u) % n
    };
    let den = (BigUint::from(16u32) * &u3 % n * &v) % n;
    *ops += 10;
    if den.is_zero() {
        return Err(EcmError::InvalidParam("suyama den zero".into()));
    }
    let den_inv =
        mod_inverse(&den, n).ok_or_else(|| EcmError::InvalidParam("suyama den".into()))?;
    let a24 = (&num * &den_inv) % n;
    let v3 = {
        let v2 = (&v * &v) % n;
        (&v2 * &v) % n
    };
    *ops += 4;
    Ok((a24, Point { x: u3, z: v3 }))
}

pub(crate) fn derive_sigma(n: &BigUint, curve_seed: u64) -> BigUint {
    let mut rng = ChaCha20Rng::seed_from_u64(curve_seed);
    let range = n - BigUint::from(6u32);
    if range.is_zero() {
        return BigUint::from(6u32);
    }
    let mut bytes = vec![0u8; (range.bits() as usize / 8) + 2];
    rng.fill_bytes(&mut bytes);
    (BigUint::from_bytes_be(&bytes) % &range) + BigUint::from(6u32)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn make_scalar_state(
    n: &BigUint,
    curve_index: u32,
    curve_seed: u64,
    a24: &BigUint,
    k: &BigUint,
    next_bit: i64,
    r0: &Point,
    r1: &Point,
    ops: u64,
) -> ScalarMulState {
    ScalarMulState {
        modulus: n.to_str_radix(10),
        curve_index,
        curve_seed,
        a24: a24.to_str_radix(10),
        scalar: k.to_str_radix(10),
        next_bit,
        r0_x: r0.x.to_str_radix(10),
        r0_z: r0.z.to_str_radix(10),
        r1_x: r1.x.to_str_radix(10),
        r1_z: r1.z.to_str_radix(10),
        operations: ops,
        stage: EcmStage::Stage1,
        algorithm_version: ECM_ALGORITHM_VERSION.into(),
        checkpoint_schema: babelprime_checkpoint::CHECKPOINT_SCHEMA_VERSION.into(),
    }
}

pub(crate) fn parse_point(x: &str, z: &str) -> Result<Point, EcmError> {
    let x = BigUint::parse_bytes(x.as_bytes(), 10)
        .ok_or_else(|| EcmError::InvalidParam("bad point x".into()))?;
    let z = BigUint::parse_bytes(z.as_bytes(), 10)
        .ok_or_else(|| EcmError::InvalidParam("bad point z".into()))?;
    Ok(Point { x, z })
}

pub(crate) fn parse_big(s: &str) -> Result<BigUint, EcmError> {
    BigUint::parse_bytes(s.as_bytes(), 10)
        .ok_or_else(|| EcmError::InvalidParam("bad biguint".into()))
}

pub(crate) fn batch_gcd_check(
    acc: &BigUint,
    batch: &[BigUint],
    n: &BigUint,
    ops: &mut u64,
) -> Option<BigUint> {
    let g = gcd(acc, n);
    *ops += 1;
    if g > BigUint::one() && &g < n {
        return Some(g);
    }
    if &g == n {
        for z in batch {
            let gi = gcd(z, n);
            *ops += 1;
            if gi > BigUint::one() && &gi < n {
                return Some(gi);
            }
        }
    }
    None
}
