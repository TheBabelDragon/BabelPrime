//! Explicit arithmetic and validation errors for the curve subsystem.

use thiserror::Error;

/// Errors raised by finite-field or elliptic-curve operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CurveError {
    #[error("modulus must be an odd integer greater than 3")]
    InvalidModulus,

    #[error("modulus is not a probable prime (failed Miller–Rabin policy)")]
    CompositeModulus,

    #[error("primality evidence undetermined for modulus")]
    PrimalityUndetermined,

    #[error("curve is singular (discriminant is zero)")]
    SingularCurve,

    #[error("point is not on the curve")]
    PointNotOnCurve,

    #[error("point coordinates are out of field range")]
    CoordinateOutOfRange,

    #[error("scalar is out of valid range")]
    ScalarOutOfRange,

    /// Order of the point divides the claimed `n`, but that does **not**
    /// prove the point lies in a unique cyclic subgroup of order `n`
    /// when cofactor > 1. Used by subgroup membership checks.
    #[error("point is not in the claimed subgroup (order does not divide n)")]
    NotInSubgroup,

    /// Exact-order validation failed: either `nP ≠ O`, or `(n/q)P = O`
    /// for some prime divisor `q` of `n` (proper divisor order).
    #[error("point does not have the claimed exact order n")]
    ExactOrderFailed,

    /// Distinct prime divisors of `n` could not be fully determined.
    /// Exact order is **not** claimed when factorization is incomplete.
    #[error("cannot verify exact order: complete factorization of n is unavailable")]
    ExactOrderFactorizationUnavailable,

    #[error("invalid generator: order check failed")]
    InvalidGenerator,

    #[error("invalid curve parameters: {0}")]
    InvalidParameters(String),

    #[error("parse error: {0}")]
    Parse(String),

    #[error("serialization error: {0}")]
    Serialization(String),

    #[error("inverse does not exist (element not coprime to modulus)")]
    NoInverse,

    #[error("unsupported curve identifier: {0}")]
    UnsupportedCurve(String),

    #[error("ECDLP instance validation failed: {0}")]
    EcdlpValidation(String),

    #[error("unsupported schema version: {0}")]
    UnsupportedSchema(String),
}

pub type Result<T> = std::result::Result<T, CurveError>;
