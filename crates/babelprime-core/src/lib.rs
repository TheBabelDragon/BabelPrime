//! BabelPrime computational core.

pub use babelprime_arithmetic::*;
pub use babelprime_checkpoint::{
    load_checkpoint, load_checkpoint_with_auth, save_checkpoint, AuthKey, AuthKeyProvider,
    AuthMode, CheckpointConfig, CheckpointEnvelope, CheckpointError, CHECKPOINT_SCHEMA_VERSION,
};
pub use babelprime_curve::{
    load_named_curve, parse_biguint, point_to_uncompressed_hex, secp256k1_curve, validate_point,
    validate_point_exact_order, validate_secp256k1_point, AffinePoint, Curve, CurveCommandResult,
    CurveDescriptor, CurveError, EcdlpInstance, FieldElement, JacobianPoint, PublicPoint,
    Secp256k1Params, ValidatedEcdlpInstance, CURVE_VERSION, ECDLP_SCHEMA_VERSION,
};
pub use babelprime_ecm::{
    ecm_run, ecm_stage1, try_ecm_factor, EcmCheckpointState, EcmError, EcmOutcome, EcmParams,
    EcmStage, ScalarMulState, ECM_ALGORITHM_ID, ECM_ALGORITHM_VERSION, ECM_STAGE1_ID,
    ECM_STAGE2_ID,
};
pub use babelprime_factor::{
    factorize, factorize_str, future, Completeness, ExecutionMetadata, FactorError,
    FactorJobConfig, FactorPower, FactorizationResult, ReproducibilityMetadata, VerificationStatus,
    ALGORITHM_VERSION, SCHEMA_VERSION,
};
pub use babelprime_linear_algebra::{BitRow, Gf2Matrix, LinAlgError};
pub use babelprime_primality::{
    is_probable_prime, miller_rabin, test_primality_str, PrimalityError, PrimalityEvidence,
    PrimalityStatus,
};
pub use babelprime_qs::{
    build_factor_base, legendre, primes_upto, quadratic_sieve, tonelli_shanks, QsError, QsOutcome,
    QsParams, QS_ALGORITHM_ID, QS_ALGORITHM_VERSION,
};
pub use babelprime_truncatable::{
    classify_truncatable, generate_left_truncatable, generate_right_truncatable, prove,
    verify_left_truncatable, verify_right_truncatable, NumeralBase, PrimeChain, PrimeProof,
    SequenceIndex, TruncatableClass, TruncatableConfig, TruncatableError, TruncationDirection,
    TruncationStep,
};
pub use babelprime_challenge::{
    build_entry, build_manifest, classic_rsa100, default_registry, find_by_id, load_manifest_path,
    manifest_to_json, parse_manifest_json, sha256_hex, synthetic_fixtures, validate_modulus,
    verify_entry_checksum, verify_manifest, ChallengeCategory, ChallengeEntry, ChallengeError,
    ChallengeManifest, FactorizationCompleteness, PublishedFactors, VerificationState,
    REGISTRY_FORMAT_VERSION, REGISTRY_SCHEMA_VERSION,
};

pub use babelprime_verify::{recheck_primality, verify_json, verify_result, VerifyError};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn factor_to_json(input: &str, config: Option<FactorJobConfig>) -> Result<String, String> {
    let res = factorize_str(input, config).map_err(|e| e.to_string())?;
    serde_json::to_string_pretty(&res).map_err(|e| e.to_string())
}

pub fn primality_to_json(input: &str, rounds: u32, seed: u64) -> Result<String, String> {
    let n = parse_integer(input).map_err(|e| e.to_string())?;
    let ev = miller_rabin(&n, rounds, seed).map_err(|e| e.to_string())?;
    serde_json::to_string_pretty(&ev).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_to_end_json() {
        let json = factor_to_json("143", None).unwrap();
        assert!(json.contains("schema_version"));
        let res: FactorizationResult = serde_json::from_str(&json).unwrap();
        assert!(verify_result(&res).is_ok());
    }

    #[test]
    fn challenge_registry_default() {
        let m = default_registry().expect("registry");
        assert_eq!(m.schema_version, REGISTRY_SCHEMA_VERSION);
        verify_manifest(&m).unwrap();
        assert!(find_by_id(&m, "rsa-100").is_some());
        assert!(!m.challenges.iter().any(|c| c.id.contains("4018")));
    }

    #[test]
    fn ecm_available() {
        assert!(future::ecm_available());
        assert!(future::ecm_stage2_available());
        assert!(future::checkpoint_resume_available());
        assert!(future::checkpoint_auth_available());
        assert!(future::mid_curve_resume_available());
        assert!(future::qs_available());
    }
}
