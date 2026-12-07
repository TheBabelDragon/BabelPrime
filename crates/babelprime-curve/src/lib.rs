//! Elliptic-curve arithmetic foundation for BabelPrime.
//!
//! # Scope
//!
//! Research-grade short-Weierstrass curve arithmetic over probable-prime fields,
//! including secp256k1 parameters and group operations for future ECDLP experiments.
//!
//! # Security notice
//!
//! Arithmetic uses generic `BigUint` and is **not** constant-time.
//! This is research software, not production cryptography or a wallet library.
//! No discrete-log solver is provided in this crate.
//!
//! # Prime-modulus policy
//!
//! `Curve::new` uses deterministic Miller–Rabin (fixed seed) for reproducibility.
//! That policy is **not** an independent-random-witness error bound.
//! `Curve::new_randomized` uses a time-based seed for stronger external-modulus
//! checks. Probable primes are never silently upgraded to proven primes.

#![forbid(unsafe_code)]

pub mod curve;
pub mod error;
pub mod field;
pub mod model;
pub mod point;
pub mod secp256k1;

pub use curve::{
    ensure_probable_prime_modulus, ensure_probable_prime_modulus_randomized, Curve, CurveParamsDto,
    PrimalityPolicyEvidence, MODULUS_MR_ROUNDS, MODULUS_MR_SEED,
};
pub use error::{CurveError, Result};
pub use field::{parse_biguint, FieldElement};
pub use model::{
    CurveCommandResult, CurveDescriptor, EcdlpInstance, ExperimentConfig, PublicPoint,
    ValidatedEcdlpInstance, VerificationResult, ECDLP_SCHEMA_VERSION,
};
pub use point::{validate_point, validate_point_exact_order, AffinePoint, JacobianPoint};
pub use secp256k1::{
    cofactor, curve as secp256k1_curve, field_prime, generator, generator_x, generator_y,
    load_named_curve, point_to_uncompressed_hex, subgroup_order, validate_secp256k1_point,
    Secp256k1Params,
};

pub const CURVE_VERSION: &str = env!("CARGO_PKG_VERSION");
