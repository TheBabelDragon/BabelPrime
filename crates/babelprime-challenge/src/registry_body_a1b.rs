/// Validate modulus string: non-empty, decimal digits only, no leading zero
/// (unless value is zero, which is rejected), value >= 2, odd preferred for RSA
/// but even is allowed for synthetic demos with explicit category.
pub fn validate_modulus(s: &str) -> Result<BigUint, ChallengeError> {
    if s.is_empty() {
        return Err(ChallengeError::InvalidModulus("empty".into()));
    }
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ChallengeError::InvalidModulus(format!(
            "non-decimal characters in {s}"
        )));
    }
    if s.len() > 1 && s.starts_with('0') {
        return Err(ChallengeError::InvalidModulus(format!(
            "leading zero in {s}"
        )));
    }
    let n = parse_integer(s)?;
    if n < BigUint::from(2u32) {
        return Err(ChallengeError::InvalidModulus(format!(
            "modulus must be >= 2, got {s}"
        )));
    }
    Ok(n)
}

/// Build an entry and compute its integrity hash.
pub fn build_entry(
    id: impl Into<String>,
    name: impl Into<String>,
    category: ChallengeCategory,
    modulus: &str,
    modulus_provenance: impl Into<String>,
    published_factors: Option<PublishedFactors>,
    factorization_completeness: FactorizationCompleteness,
    verification_state: VerificationState,
) -> Result<ChallengeEntry, ChallengeError> {
    let n = validate_modulus(modulus)?;
    let decimal_digits = modulus.len() as u32;
    let bit_length = n.bits();

    if let Some(ref pf) = published_factors {
        if pf.factors.is_empty() {
            return Err(ChallengeError::Schema(
                "published_factors must be non-empty when present".into(),
            ));
        }
        if pf.provenance.trim().is_empty() {
            return Err(ChallengeError::Schema(
                "published_factors.provenance must be non-empty".into(),
            ));
        }
        let mut product = BigUint::one();
        for f in &pf.factors {
            let p = validate_modulus(f.as_str())?;
            if &n % &p != BigUint::zero() {
                return Err(ChallengeError::Schema(format!(
                    "factor {} does not divide modulus {}",
                    f.as_str(),
                    modulus
                )));
            }
            product *= p;
        }
        match factorization_completeness {
            FactorizationCompleteness::Complete => {
                if product != n {
                    return Err(ChallengeError::Schema(format!(
                        "product of published factors != modulus for id payload"
                    )));
                }
            }
            FactorizationCompleteness::Partial => {
                if product >= n {
                    return Err(ChallengeError::Schema(
                        "partial factors product must be < modulus".into(),
                    ));
                }
            }
            FactorizationCompleteness::Unknown => {
                return Err(ChallengeError::Schema(
                    "published_factors present but completeness is unknown".into(),
                ));
            }
        }
        if verification_state == VerificationState::Verified {
            // Allowed only if caller intentionally set it after external verify.
        }
    } else if factorization_completeness != FactorizationCompleteness::Unknown {
        return Err(ChallengeError::Schema(
            "completeness complete/partial requires published_factors".into(),
        ));
    }

    let mut entry = ChallengeEntry {
        id: id.into(),
        name: name.into(),
        category,
        modulus: CanonicalInteger(modulus.to_string()),
        decimal_digits,
        bit_length,
        modulus_provenance: modulus_provenance.into(),
        published_factors,
        factorization_completeness,
        verification_state,
        entry_sha256: String::new(),
    };
    let payload = canonical_entry_payload(&entry);
    entry.entry_sha256 = sha256_hex(payload.as_bytes());
    Ok(entry)
}

/// Recompute and check entry SHA-256.
pub fn verify_entry_checksum(entry: &ChallengeEntry) -> Result<(), ChallengeError> {
    let payload = canonical_entry_payload(entry);
    let got = sha256_hex(payload.as_bytes());
    if got != entry.entry_sha256 {
        return Err(ChallengeError::ChecksumMismatch {
            id: entry.id.clone(),
            expected: entry.entry_sha256.clone(),
            got,
        });
    }
    Ok(())
}

fn canonical_manifest_challenges_payload(challenges: &[ChallengeEntry]) -> String {
    let parts: Vec<String> = challenges
        .iter()
        .map(|e| {
            format!(
                "{{\"id\":{},\"entry_sha256\":{}}}",
                serde_json::to_string(&e.id).unwrap(),
                serde_json::to_string(&e.entry_sha256).unwrap()
            )
        })
        .collect();
    format!("[{}]", parts.join(","))
}
