mod tests {
    use super::*;

    #[test]
    fn schema_default_registry_ok() {
        let m = default_registry().expect("default registry");
        assert_eq!(m.schema_version, REGISTRY_SCHEMA_VERSION);
        verify_manifest(&m).unwrap();
        assert!(m.challenges.len() >= 4);
    }

    #[test]
    fn checksum_stable_for_syn15() {
        let a = synthetic_fixtures().unwrap();
        let b = synthetic_fixtures().unwrap();
        assert_eq!(a[0].entry_sha256, b[0].entry_sha256);
        assert_eq!(a[0].id, "syn-15");
    }

    #[test]
    fn deterministic_fixture_product() {
        let m = default_registry().unwrap();
        let e = find_by_id(&m, "syn-15").unwrap();
        let n = validate_modulus(e.modulus.as_str()).unwrap();
        let pf = e.published_factors.as_ref().unwrap();
        let mut p = BigUint::one();
        for f in &pf.factors {
            p *= validate_modulus(f.as_str()).unwrap();
        }
        assert_eq!(p, n);
        assert_eq!(e.factorization_completeness, FactorizationCompleteness::Complete);
        assert_eq!(e.verification_state, VerificationState::Unverified);
    }

    #[test]
    fn rsa100_modulus_valid_and_factors_multiply() {
        let e = classic_rsa100().unwrap();
        assert_eq!(e.decimal_digits, 100);
        assert_eq!(e.category, ChallengeCategory::Classic);
        verify_entry_checksum(&e).unwrap();
        let n = validate_modulus(e.modulus.as_str()).unwrap();
        let pf = e.published_factors.as_ref().unwrap();
        let mut p = BigUint::one();
        for f in &pf.factors {
            p *= validate_modulus(f.as_str()).unwrap();
        }
        assert_eq!(p, n);
        assert_eq!(e.verification_state, VerificationState::Unverified);
    }

    #[test]
    fn malformed_entry_leading_zero() {
        let err = build_entry(
            "bad",
            "Bad",
            ChallengeCategory::Custom,
            "015",
            "test",
            None,
            FactorizationCompleteness::Unknown,
            VerificationState::Unverified,
        );
        assert!(matches!(err, Err(ChallengeError::InvalidModulus(_))));
    }

    #[test]
    fn malformed_entry_empty_id_rejected_at_manifest() {
        let mut e = build_entry(
            "ok-id",
            "Name",
            ChallengeCategory::Custom,
            "15",
            "test",
            None,
            FactorizationCompleteness::Unknown,
            VerificationState::Unverified,
        )
        .unwrap();
        e.id = "".into();
        let r = build_manifest(vec![e]);
        assert!(r.is_err());
    }

    #[test]
    fn duplicate_id_rejected() {
        let a = build_entry(
            "dup",
            "A",
            ChallengeCategory::Synthetic,
            "15",
            "p",
            None,
            FactorizationCompleteness::Unknown,
            VerificationState::Unverified,
        )
        .unwrap();
        let b = build_entry(
            "dup",
            "B",
            ChallengeCategory::Synthetic,
            "21",
            "p",
            None,
            FactorizationCompleteness::Unknown,
            VerificationState::Unverified,
        )
        .unwrap();
        let err = build_manifest(vec![a, b]);
        assert!(matches!(err, Err(ChallengeError::DuplicateId(_))));
    }

    #[test]
    fn checksum_mismatch_detected() {
        let mut e = classic_rsa100().unwrap();
        e.entry_sha256 = "00".repeat(32);
        let err = verify_entry_checksum(&e);
        assert!(matches!(err, Err(ChallengeError::ChecksumMismatch { .. })));
    }

    #[test]
    fn no_rsa_4018_in_default() {
        let m = default_registry().unwrap();
        assert!(!m.challenges.iter().any(|c| c.id.contains("4018")));
        assert!(!m.challenges.iter().any(|c| c.name.contains("4018")));
    }

    #[test]
    fn round_trip_json() {
        let m = default_registry().unwrap();
        let json = manifest_to_json(&m).unwrap();
        let m2 = parse_manifest_json(&json).unwrap();
        assert_eq!(m.manifest_sha256, m2.manifest_sha256);
        assert_eq!(m.challenges.len(), m2.challenges.len());
    }

    #[test]
    fn factors_must_divide_modulus() {
        let err = build_entry(
            "bad-factors",
            "Bad",
            ChallengeCategory::Synthetic,
            "15",
            "p",
            Some(PublishedFactors {
                factors: vec![CanonicalInteger("4".into())],
                provenance: "intentionally wrong".into(),
                reference: None,
            }),
            FactorizationCompleteness::Complete,
            VerificationState::Unverified,
        );
        assert!(err.is_err());
    }

    #[test]
    fn open_entry_has_unknown_completeness() {
        let m = default_registry().unwrap();
        let e = find_by_id(&m, "syn-143-open").unwrap();
        assert!(e.published_factors.is_none());
        assert_eq!(e.factorization_completeness, FactorizationCompleteness::Unknown);
        assert_eq!(e.verification_state, VerificationState::Unverified);
    }
}
