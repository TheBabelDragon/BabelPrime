//! Elliptic-curve arithmetic foundation for BabelPrime.
//!
//! # Scope
//!
//! This crate provides research-grade short-Weierstrass curve arithmetic over
//! prime fields, including secp256k1 parameters and group operations needed for
//! future Elliptic-Curve Discrete Logarithm Problem (ECDLP) experiments.
//!
//! # Security notice
//!
//! Arithmetic uses generic `BigUint` operations and is **not** constant-time.
//! This is research software, not a production cryptography / wallet library.
//! It does not implement private-key storage, signing, or transaction handling.
//!
//! Integer factorization (existing BabelPrime crates) and ECDLP remain separate
//! mathematical subsystems.

#![forbid(unsafe_code)]

pub mod curve;
pub mod error;
pub mod field;
pub mod model;
pub mod point;
pub mod secp256k1;

pub use curve::Curve;
pub use error::{CurveError, Result};
pub use field::{parse_biguint, FieldElement};
pub use model::{
    CurveCommandResult, CurveDescriptor, EcdlpInstance, ExperimentConfig, PublicPoint,
    VerificationResult, ECDLP_SCHEMA_VERSION,
};
pub use point::{validate_point, AffinePoint, JacobianPoint};
pub use secp256k1::{
    cofactor, curve as secp256k1_curve, field_prime, generator, generator_x, generator_y,
    load_named_curve, point_to_uncompressed_hex, subgroup_order, validate_secp256k1_point,
    Secp256k1Params,
};

/// Crate / algorithm version string for this subsystem.
pub const CURVE_VERSION: &str = env!("CARGO_PKG_VERSION");
