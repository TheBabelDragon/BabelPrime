/// Built-in deterministic synthetic fixtures (small, exact, no external claims).
pub fn synthetic_fixtures() -> Result<Vec<ChallengeEntry>, ChallengeError> {
    let syn15 = build_entry(
        "syn-15",
        "Synthetic 15",
        ChallengeCategory::Synthetic,
        "15",
        "Deterministic fixture: 3 * 5",
        Some(PublishedFactors {
            factors: vec![CanonicalInteger("3".into()), CanonicalInteger("5".into())],
            provenance: "Synthetic product constructed in-repo for tests".into(),
            reference: None,
        }),
        FactorizationCompleteness::Complete,
        VerificationState::Unverified,
    )?;
    let syn91 = build_entry(
        "syn-91",
        "Synthetic 91",
        ChallengeCategory::Synthetic,
        "91",
        "Deterministic fixture: 7 * 13",
        Some(PublishedFactors {
            factors: vec![CanonicalInteger("7".into()), CanonicalInteger("13".into())],
            provenance: "Synthetic product constructed in-repo for tests".into(),
            reference: None,
        }),
        FactorizationCompleteness::Complete,
        VerificationState::Unverified,
    )?;
    let syn143 = build_entry(
        "syn-143-open",
        "Synthetic 143 (factors not recorded)",
        ChallengeCategory::Synthetic,
        "143",
        "Deterministic fixture modulus only; factors intentionally omitted",
        None,
        FactorizationCompleteness::Unknown,
        VerificationState::Unverified,
    )?;
    let syn_readme = build_entry(
        "syn-455839",
        "Synthetic 455839",
        ChallengeCategory::Synthetic,
        "455839",
        "Deterministic fixture matching README example input",
        None,
        FactorizationCompleteness::Unknown,
        VerificationState::Unverified,
    )?;
    Ok(vec![syn15, syn91, syn143, syn_readme])
}

/// Classic RSA-100 from the published RSA Factoring Challenge.
pub fn classic_rsa100() -> Result<ChallengeEntry, ChallengeError> {
    const N: &str =
        "1522605027922533360535618378132637429718068114961380688657908494580122963258952897654000350692006139";
    const P: &str = "37975227936943673922808872755445627854565536638199";
    const Q: &str = "40094690950920881030683735292761468389214899724061";
    build_entry(
        "rsa-100",
        "RSA-100",
        ChallengeCategory::Classic,
        N,
        "RSA Factoring Challenge (RSA Laboratories); 100 decimal digits",
        Some(PublishedFactors {
            factors: vec![CanonicalInteger(P.into()), CanonicalInteger(Q.into())],
            provenance: "Published factorization by Arjen K. Lenstra, 1991-04-01 (RSA Factoring Challenge)".into(),
            reference: Some("https://en.wikipedia.org/wiki/RSA_numbers#RSA-100".into()),
        }),
        FactorizationCompleteness::Complete,
        VerificationState::Unverified,
    )
}

/// Default in-memory registry: synthetic fixtures + RSA-100. RSA-4018 is not included.
pub fn default_registry() -> Result<ChallengeManifest, ChallengeError> {
    let mut list = synthetic_fixtures()?;
    list.push(classic_rsa100()?);
    assert!(
        !list.iter().any(|e| e.id.contains("4018")),
        "RSA-4018 must not appear in default registry"
    );
    build_manifest(list)
}

/// Look up entry by id.
pub fn find_by_id<'a>(manifest: &'a ChallengeManifest, id: &str) -> Option<&'a ChallengeEntry> {
    manifest.challenges.iter().find(|c| c.id == id)
}
