//! Versioned research data model for ECDLP experiments.
//!
//! Schemas describe curve parameters, public points, and ECDLP instances.
//! They deliberately do **not** include private keys, signatures, or wallet material.

use num_bigint::BigUint;
use serde::{Deserialize, Serialize};

use crate::curve::Curve;
use crate::error::{CurveError, Result};
use crate::field::parse_biguint;
use crate::point::{validate_point, AffinePoint, JacobianPoint};
use crate::secp256k1::{load_named_curve, Secp256k1Params};

/// Schema version for curve/ECDLP research documents.
pub const ECDLP_SCHEMA_VERSION: &str = "0.3.0";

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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PublicPoint {
    pub schema_version: String,
    pub curve_id: String,
    pub point_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<String>,
}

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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExperimentConfig {
    pub schema_version: String,
    pub instance: EcdlpInstance,
    pub algorithm: String,
    #[serde(default)]
    pub parameters: serde_json::Map<String, serde_json::Value>,
}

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
            field_prime: format!("0x{}", curve.p().to_str_radix(16)),
            a: format!("0x{}", curve.a().to_str_radix(16)),
            b: format!("0x{}", curve.b().to_str_radix(16)),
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

    pub fn to_affine(&self) -> Result<AffinePoint> {
        match self.point_type.as_str() {
            "infinity" => Ok(AffinePoint::Infinity),
            "finite" => {
                let x = self
                    .x
                    .as_ref()
                    .ok_or_else(|| CurveError::EcdlpValidation("finite point missing x".into()))?;
                let y = self
                    .y
                    .as_ref()
                    .ok_or_else(|| CurveError::EcdlpValidation("finite point missing y".into()))?;
                Ok(AffinePoint::Finite {
                    x: parse_biguint(x)?,
                    y: parse_biguint(y)?,
                })
            }
            other => Err(CurveError::EcdlpValidation(format!(
                "unknown point_type: {other}"
            ))),
        }
    }
}

/// Validated ECDLP instance ready for a future solver.
#[derive(Clone, Debug)]
pub struct ValidatedEcdlpInstance {
    pub curve_id: String,
    pub params: Secp256k1Params,
    pub generator: JacobianPoint,
    pub target: JacobianPoint,
    pub subgroup_order: BigUint,
}

impl EcdlpInstance {
    /// Validate schema, resolve curve, check generator/target/order assumptions.
    pub fn validate(&self) -> Result<ValidatedEcdlpInstance> {
        if self.schema_version != ECDLP_SCHEMA_VERSION {
            return Err(CurveError::UnsupportedSchema(self.schema_version.clone()));
        }
        let params = load_named_curve(&self.curve_id)?;
        let order = parse_biguint(&self.subgroup_order)?;
        if order != params.order {
            return Err(CurveError::EcdlpValidation(
                "subgroup_order does not match named curve order".into(),
            ));
        }
        let gen_aff = self.generator.to_affine()?;
        let generator = match gen_aff {
            AffinePoint::Infinity => {
                return Err(CurveError::EcdlpValidation("generator is infinity".into()));
            }
            AffinePoint::Finite { x, y } => {
                validate_point(&params.curve, &x, &y, Some(&order))?;
                let g = JacobianPoint::from_affine(&params.curve, x, y)?;
                if !g.has_exact_order(&order) {
                    return Err(CurveError::ExactOrderFailed);
                }
                g
            }
        };
        let tgt_aff = self.target.to_affine()?;
        let target = match tgt_aff {
            AffinePoint::Infinity => JacobianPoint::infinity(&params.curve),
            AffinePoint::Finite { x, y } => {
                validate_point(&params.curve, &x, &y, Some(&order))?;
                JacobianPoint::from_affine(&params.curve, x, y)?
            }
        };
        Ok(ValidatedEcdlpInstance {
            curve_id: self.curve_id.clone(),
            params,
            generator,
            target,
            subgroup_order: order,
        })
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secp256k1::{generator_x, generator_y, subgroup_order};

    #[test]
    fn ecdlp_instance_valid_roundtrip() {
        let gen = PublicPoint::from_affine(
            "secp256k1",
            &AffinePoint::Finite {
                x: generator_x(),
                y: generator_y(),
            },
        );
        let g2 = crate::secp256k1::generator().scalar_mul(&BigUint::from(2u32));
        let tgt_aff = g2.to_affine().unwrap();
        let target = PublicPoint::from_affine("secp256k1", &tgt_aff);
        let inst = EcdlpInstance {
            schema_version: ECDLP_SCHEMA_VERSION.into(),
            curve_id: "secp256k1".into(),
            generator: gen,
            target,
            subgroup_order: format!("0x{}", subgroup_order().to_str_radix(16)),
            notes: None,
        };
        let json = serde_json::to_string(&inst).unwrap();
        let back: EcdlpInstance = serde_json::from_str(&json).unwrap();
        assert!(back.validate().is_ok());
    }

    #[test]
    fn ecdlp_rejects_bad_schema() {
        let inst = EcdlpInstance {
            schema_version: "0.0.0".into(),
            curve_id: "secp256k1".into(),
            generator: PublicPoint::from_affine("secp256k1", &AffinePoint::Infinity),
            target: PublicPoint::from_affine("secp256k1", &AffinePoint::Infinity),
            subgroup_order: "1".into(),
            notes: None,
        };
        assert!(matches!(
            inst.validate(),
            Err(CurveError::UnsupportedSchema(_))
        ));
    }

    #[test]
    fn ecdlp_rejects_off_curve_target() {
        let gen = PublicPoint::from_affine(
            "secp256k1",
            &AffinePoint::Finite {
                x: generator_x(),
                y: generator_y(),
            },
        );
        let target = PublicPoint {
            schema_version: ECDLP_SCHEMA_VERSION.into(),
            curve_id: "secp256k1".into(),
            point_type: "finite".into(),
            x: Some("0x1".into()),
            y: Some("0x1".into()),
        };
        let inst = EcdlpInstance {
            schema_version: ECDLP_SCHEMA_VERSION.into(),
            curve_id: "secp256k1".into(),
            generator: gen,
            target,
            subgroup_order: format!("0x{}", subgroup_order().to_str_radix(16)),
            notes: None,
        };
        assert!(inst.validate().is_err());
    }
}
