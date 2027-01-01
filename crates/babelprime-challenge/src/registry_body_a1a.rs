use std::collections::HashSet;
use std::fs;
use std::path::Path;

use babelprime_arithmetic::{parse_integer, ArithmeticError, CanonicalInteger};
use num_bigint::BigUint;
use num_traits::{One, Zero};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Schema version for the challenge registry document.
pub const REGISTRY_SCHEMA_VERSION: &str = "0.1.0";

/// Algorithm / registry format version (independent of engine ALGORITHM_VERSION).
pub const REGISTRY_FORMAT_VERSION: &str = "0.1.0";

/// Error type for challenge registry operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ChallengeError {
    /// Invalid modulus encoding or value.
    #[error("invalid modulus: {0}")]
    InvalidModulus(String),
    /// Duplicate challenge id in registry.
    #[error("duplicate challenge id: {0}")]
    DuplicateId(String),
    /// Schema or structural validation failure.
    #[error("schema error: {0}")]
    Schema(String),
    /// SHA-256 integrity mismatch.
    #[error("checksum mismatch for {id}: expected {expected}, got {got}")]
    ChecksumMismatch {
        /// Entry or manifest id.
        id: String,
        /// Expected hex digest.
        expected: String,
        /// Computed hex digest.
        got: String,
    },
    /// I/O or parse failure.
    #[error("io/parse: {0}")]
    Io(String),
    /// Arithmetic helper failure.
    #[error(transparent)]
    Arithmetic(#[from] ArithmeticError),
}

/// Challenge category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChallengeCategory {
    /// Published RSA Factoring Challenge (or related public challenge) number.
    Classic,
    /// Deterministic synthetic semiprime for tests and demos.
    Synthetic,
    /// User- or experiment-supplied modulus (not claimed authentic).
    Custom,
}

/// Whether a complete factor list is known in the public / fixture record.
///
/// This is **not** local verification. A complete public record still requires
/// independent native verification before `verification_state` may become
/// `verified`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactorizationCompleteness {
    /// Two (or more) factors whose product equals the modulus are recorded
    /// with provenance; not yet necessarily verified locally.
    Complete,
    /// Some factors known; cofactor remains.
    Partial,
    /// No factors recorded in the registry.
    Unknown,
}

/// Local verification status relative to `babelprime-verify` (or equivalent).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationState {
    /// Structural reconstruction has been confirmed by the native verifier.
    Verified,
    /// Factors present but not yet verified, or verification incomplete.
    Unverified,
    /// Verification attempted and failed.
    Failed,
}

/// Optional published factors with external provenance only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublishedFactors {
    /// Canonical decimal prime factors (sorted ascending when loaded).
    pub factors: Vec<CanonicalInteger>,
    /// Human-readable provenance (publication, date, team). Never invent.
    pub provenance: String,
    /// Optional reference URL or citation key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
}

/// Single challenge entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeEntry {
    /// Stable unique id (e.g. `rsa-100`, `syn-15`, `custom-demo-1`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Category.
    pub category: ChallengeCategory,
    /// Canonical decimal modulus (no leading zeros).
    pub modulus: CanonicalInteger,
    /// Decimal digit count of modulus.
    pub decimal_digits: u32,
    /// Bit length of modulus.
    pub bit_length: u64,
    /// Provenance of the modulus itself.
    pub modulus_provenance: String,
    /// Optional published factors (external record only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_factors: Option<PublishedFactors>,
    /// Public-record completeness (independent of local verification).
    pub factorization_completeness: FactorizationCompleteness,
    /// Local verification state (native verifier authority).
    pub verification_state: VerificationState,
    /// SHA-256 hex of the canonical entry payload (excluding this field).
    pub entry_sha256: String,
}

/// Registry manifest (top-level document).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeManifest {
    /// Document schema version.
    pub schema_version: String,
    /// Registry format version.
    pub format_version: String,
    /// Ordered list of challenge entries.
    pub challenges: Vec<ChallengeEntry>,
    /// SHA-256 of the canonical challenges array (deterministic serialization).
    pub manifest_sha256: String,
}

/// Canonical JSON for hashing: deliberately ordered string form.
fn canonical_entry_payload(entry: &ChallengeEntry) -> String {
    let factors_json = match &entry.published_factors {
        None => "null".to_string(),
        Some(pf) => {
            let fs: Vec<String> = pf.factors.iter().map(|c| c.as_str().to_string()).collect();
            let ref_s = pf
                .reference
                .as_ref()
                .map(|r| format!(",\"reference\":{}", serde_json::to_string(r).unwrap()))
                .unwrap_or_default();
            format!(
                "{{\"factors\":{},\"provenance\":{}{}}}",
                serde_json::to_string(&fs).unwrap(),
                serde_json::to_string(&pf.provenance).unwrap(),
                ref_s
            )
        }
    };
    format!(
        "{{\"id\":{},\"name\":{},\"category\":{},\"modulus\":{},\"decimal_digits\":{},\"bit_length\":{},\"modulus_provenance\":{},\"published_factors\":{},\"factorization_completeness\":{},\"verification_state\":{}}}",
        serde_json::to_string(&entry.id).unwrap(),
        serde_json::to_string(&entry.name).unwrap(),
        serde_json::to_string(&entry.category).unwrap(),
        serde_json::to_string(entry.modulus.as_str()).unwrap(),
        entry.decimal_digits,
        entry.bit_length,
        serde_json::to_string(&entry.modulus_provenance).unwrap(),
        factors_json,
        serde_json::to_string(&entry.factorization_completeness).unwrap(),
        serde_json::to_string(&entry.verification_state).unwrap(),
    )
}

/// SHA-256 hex digest of bytes.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    hex::encode(h.finalize())
}
