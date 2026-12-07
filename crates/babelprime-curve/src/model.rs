//! Versioned research data model for ECDLP experiments.
//!
//! These schemas describe curve parameters, public points, and ECDLP instances.
//! They deliberately do **not** include private keys, signatures, or wallet material.

use num_bigint::BigUint;
use serde::{Deserialize, Serialize};

use crate::curve::Curve;
use crate::error::{CurveError, Result};
use crate::point::AffinePoint;

/// Schema version for curve/ECDLP research documents.
pub const ECDLP_SCHEMA_VERSION: &str = "0.3.0";

/// Curve identifier and parameters.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CurveDescriptor {
    pub schema_version: String,
    pub id: String,
    pub field_prime: String,
    pub a: String,
    pub b: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cofactor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generator: Option<PublicPoint>,
}

/// A public point on a named or explicit curve.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PublicPoint {
    pub schema_version: String,
    pub curve_id: String,
    /// "infinity" or "finite"
    pub point_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<String>,
}

/// An ECDLP instance: find k such that Q = k·G on the given curve.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EcdlpInstance {
    pub schema_version: String,
    pub curve_id: String,
    pub generator: PublicPoint,
    pub target: PublicPoint,
    pub subgroup_order: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// Experiment configuration (no solver is provided in v0.3).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExperimentConfig {
    pub schema_version: String,
    pub instance: EcdlpInstance,
    pub algorithm: String,
    #[serde(default)]
    pub parameters: serde_json::Map<String, serde_json::Value>,
}

/// Verification result for a claimed discrete log (if a future solver produces one).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VerificationResult {
    pub schema_version: String,
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_relation: Option<String>,
}

impl CurveDescriptor {
    pub fn from_curve(
        id: &str,
        curve: &Curve,
        order: Option<&BigUint>,
        cofactor: Option<&BigUint>,
        generator: Option<&AffinePoint>,
    ) -> Self {
        Self {
            schema_version: ECDLP_SCHEMA_VERSION.into(),
            id: id.into(),
            field_prime: format!("0x{}", curve.p.to_str_radix(16)),
            a: format!("0x{}", curve.a.to_str_radix(16)),
            b: format!("0x{}", curve.b.to_str_radix(16)),
            order: order.map(|n| format!("0x{}", n.to_str_radix(16))),
            cofactor: cofactor.map(|h| format!("0x{}", h.to_str_radix(16))),
            generator: generator.map(|g| PublicPoint::from_affine(id, g)),
        }
    }
}

impl PublicPoint {
    pub fn from_affine(curve_id: &str, pt: &AffinePoint) -> Self {
        match pt {
            AffinePoint::Infinity => Self {
                schema_version: ECDLP_SCHEMA_VERSION.into(),
                curve_id: curve_id.into(),
                point_type: "infinity".into(),
                x: None,
                y: None,
            },
            AffinePoint::Finite { x, y } => Self {
                schema_version: ECDLP_SCHEMA_VERSION.into(),
                curve_id: curve_id.into(),
                point_type: "finite".into(),
                x: Some(format!("0x{}", x.to_str_radix(16))),
                y: Some(format!("0x{}", y.to_str_radix(16))),
            },
        }
    }
}

/// CLI / API JSON response envelope.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CurveCommandResult {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

impl CurveCommandResult {
    pub fn ok(data: serde_json::Value) -> Self {
        Self {
            success: true,
            error: None,
            data: Some(data),
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            success: false,
            error: Some(msg.into()),
            data: None,
        }
    }
}

pub fn to_json<T: Serialize>(v: &T) -> Result<String> {
    serde_json::to_string_pretty(v).map_err(|e| CurveError::Serialization(e.to_string()))
}
