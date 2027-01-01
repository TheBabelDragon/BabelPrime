/// Build a manifest with uniqueness and integrity checks.
pub fn build_manifest(challenges: Vec<ChallengeEntry>) -> Result<ChallengeManifest, ChallengeError> {
    let mut seen = HashSet::new();
    for c in &challenges {
        if !seen.insert(c.id.clone()) {
            return Err(ChallengeError::DuplicateId(c.id.clone()));
        }
        validate_modulus(c.modulus.as_str())?;
        verify_entry_checksum(c)?;
        if c.schema_fields_ok().is_err() {
            return Err(ChallengeError::Schema(format!(
                "entry {} failed field checks",
                c.id
            )));
        }
    }
    let payload = canonical_manifest_challenges_payload(&challenges);
    let manifest_sha256 = sha256_hex(payload.as_bytes());
    Ok(ChallengeManifest {
        schema_version: REGISTRY_SCHEMA_VERSION.to_string(),
        format_version: REGISTRY_FORMAT_VERSION.to_string(),
        challenges,
        manifest_sha256,
    })
}

impl ChallengeEntry {
    fn schema_fields_ok(&self) -> Result<(), ChallengeError> {
        if self.id.trim().is_empty() {
            return Err(ChallengeError::Schema("empty id".into()));
        }
        if self.name.trim().is_empty() {
            return Err(ChallengeError::Schema("empty name".into()));
        }
        if self.modulus_provenance.trim().is_empty() {
            return Err(ChallengeError::Schema("empty modulus_provenance".into()));
        }
        Ok(())
    }
}

/// Verify manifest checksum and all entry checksums + uniqueness.
pub fn verify_manifest(manifest: &ChallengeManifest) -> Result<(), ChallengeError> {
    if manifest.schema_version != REGISTRY_SCHEMA_VERSION {
        return Err(ChallengeError::Schema(format!(
            "unsupported schema_version {}",
            manifest.schema_version
        )));
    }
    let mut seen = HashSet::new();
    for c in &manifest.challenges {
        if !seen.insert(c.id.clone()) {
            return Err(ChallengeError::DuplicateId(c.id.clone()));
        }
        validate_modulus(c.modulus.as_str())?;
        verify_entry_checksum(c)?;
    }
    let payload = canonical_manifest_challenges_payload(&manifest.challenges);
    let got = sha256_hex(payload.as_bytes());
    if got != manifest.manifest_sha256 {
        return Err(ChallengeError::ChecksumMismatch {
            id: "manifest".into(),
            expected: manifest.manifest_sha256.clone(),
            got,
        });
    }
    Ok(())
}

/// Load manifest from JSON string.
pub fn parse_manifest_json(json: &str) -> Result<ChallengeManifest, ChallengeError> {
    let m: ChallengeManifest = serde_json::from_str(json)
        .map_err(|e| ChallengeError::Io(format!("JSON parse: {e}")))?;
    verify_manifest(&m)?;
    Ok(m)
}

/// Load manifest from a file path.
pub fn load_manifest_path(path: &Path) -> Result<ChallengeManifest, ChallengeError> {
    let s = fs::read_to_string(path).map_err(|e| ChallengeError::Io(e.to_string()))?;
    parse_manifest_json(&s)
}

/// Serialize manifest to pretty JSON.
pub fn manifest_to_json(manifest: &ChallengeManifest) -> Result<String, ChallengeError> {
    serde_json::to_string_pretty(manifest).map_err(|e| ChallengeError::Io(e.to_string()))
}
