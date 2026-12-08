//! Durable checkpoint/resume infrastructure for BabelPrime.
//!
//! # Integrity vs authenticity
//!
//! Checkpoints always carry a **SHA-256** integrity digest over the envelope
//! (excluding the digest field itself). This detects accidental corruption and
//! truncated writes. It is **not** a keyed MAC.
//!
//! Optional **HMAC-SHA-256** authenticity binds the envelope to a secret key
//! provisioned via environment variable or key file. Authenticity is never
//! implied by integrity alone. Restoring under `AuthMode::Authenticated`
//! requires a matching MAC and known key id; integrity-only checkpoints are
//! rejected in that mode.
//!
//! Key material is never serialized into the checkpoint and must never appear
//! in error messages or logs.

use hmac::{Hmac, Mac};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use subtle::ConstantTimeEq;
use thiserror::Error;

type HmacSha256 = Hmac<Sha256>;

pub const CHECKPOINT_SCHEMA_VERSION: &str = "0.3.0";
pub const DEFAULT_ALGORITHM_VERSION: &str = "0.3.0";
pub const AUTH_DOMAIN_SEP: &[u8] = b"BabelPrime-Checkpoint-HMAC-v1";

/// How checkpoint authenticity is treated on load/validate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMode {
    /// SHA-256 integrity only (legacy-compatible). MAC is ignored if present.
    IntegrityOnly,
    /// Require a valid HMAC under a known key id.
    Authenticated,
}

impl Default for AuthMode {
    fn default() -> Self {
        Self::IntegrityOnly
    }
}

#[derive(Debug, Error)]
pub enum CheckpointError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("integrity check failed (SHA-256): expected {expected}, got {actual}")]
    Integrity { expected: String, actual: String },
    #[error("authenticity check failed (HMAC-SHA-256)")]
    Authenticity,
    #[error("authentication required but checkpoint has no MAC")]
    MissingAuthentication,
    #[error("unknown authentication key id: {0}")]
    UnknownKeyId(String),
    #[error("unsupported checkpoint schema version: {0}")]
    UnsupportedVersion(String),
    #[error("checkpoint mismatch: {0}")]
    Mismatch(String),
    #[error("checkpoint truncated or empty")]
    Truncated,
    #[error("malformed checkpoint payload: {0}")]
    Malformed(String),
    #[error("key provider error: {0}")]
    KeyProvider(String),
}

/// Opaque authentication key. Never Debug/Display the raw bytes.
#[derive(Clone)]
pub struct AuthKey {
    id: String,
    key: Vec<u8>,
}

impl AuthKey {
    pub fn new(id: impl Into<String>, key: impl Into<Vec<u8>>) -> Result<Self, CheckpointError> {
        let id = id.into();
        let key = key.into();
        if id.is_empty() {
            return Err(CheckpointError::KeyProvider("empty key id".into()));
        }
        if key.is_empty() {
            return Err(CheckpointError::KeyProvider("empty key material".into()));
        }
        Ok(Self { id, key })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn key_bytes(&self) -> &[u8] {
        &self.key
    }
}

impl std::fmt::Debug for AuthKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthKey").field("id", &self.id).field("key", &"[REDACTED]").finish()
    }
}

/// Resolve authentication keys without accepting raw secrets on CLI argv.
#[derive(Debug, Clone)]
pub enum AuthKeyProvider {
    /// Read key material from an environment variable (value is the secret).
    EnvVar { key_id: String, env_name: String },
    /// Read key material from a file (contents are the secret bytes, trimmed of trailing newline).
    KeyFile { key_id: String, path: PathBuf },
    /// Explicit in-memory key (tests / programmatic use only).
    Inline(AuthKey),
}

impl AuthKeyProvider {
    pub fn resolve(&self) -> Result<AuthKey, CheckpointError> {
        match self {
            AuthKeyProvider::EnvVar { key_id, env_name } => {
                let val = std::env::var(env_name).map_err(|_| {
                    CheckpointError::KeyProvider(format!(
                        "environment variable '{env_name}' not set"
                    ))
                })?;
                AuthKey::new(key_id.clone(), val.into_bytes())
            }
            AuthKeyProvider::KeyFile { key_id, path } => {
                let mut data = fs::read(path)
                    .map_err(|e| CheckpointError::KeyProvider(format!("read key file: {e}")))?;
                // Trim a single trailing newline common in key files.
                if data.last() == Some(&b'\n') {
                    data.pop();
                    if data.last() == Some(&b'\r') {
                        data.pop();
                    }
                }
                AuthKey::new(key_id.clone(), data)
            }
            AuthKeyProvider::Inline(k) => Ok(k.clone()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CheckpointEnvelope<T> {
    pub schema_version: String,
    pub algorithm_version: String,
    pub input_integer: String,
    pub config_hash: String,
    pub seed: u64,
    pub operations_consumed: u64,
    pub algorithm: String,
    pub state: T,
    pub integrity_hash: String,
    /// Optional key identifier when authenticity is present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_id: Option<String>,
    /// Optional HMAC-SHA-256 (hex) over the authenticity payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_mac: Option<String>,
}

impl<T: Serialize + DeserializeOwned> CheckpointEnvelope<T> {
    pub fn new(
        algorithm_version: &str,
        input_integer: &str,
        config_hash: &str,
        seed: u64,
        operations_consumed: u64,
        algorithm: &str,
        state: T,
    ) -> Result<Self, CheckpointError> {
        let mut env = Self {
            schema_version: CHECKPOINT_SCHEMA_VERSION.into(),
            algorithm_version: algorithm_version.into(),
            input_integer: input_integer.into(),
            config_hash: config_hash.into(),
            seed,
            operations_consumed,
            algorithm: algorithm.into(),
            state,
            integrity_hash: String::new(),
            key_id: None,
            auth_mac: None,
        };
        env.integrity_hash = env.compute_hash()?;
        Ok(env)
    }

    /// Attach HMAC authenticity. Recomputes integrity over the envelope that
    /// includes key_id (auth_mac itself is excluded from both hashes).
    pub fn with_authentication(mut self, key: &AuthKey) -> Result<Self, CheckpointError> {
        self.key_id = Some(key.id().to_string());
        self.auth_mac = None;
        self.integrity_hash = self.compute_hash()?;
        self.auth_mac = Some(self.compute_mac(key)?);
        Ok(self)
    }

    fn payload_for_hash(&self) -> Result<Vec<u8>, CheckpointError> {
        let mut clone = serde_json::to_value(self)?;
        if let Some(obj) = clone.as_object_mut() {
            obj.remove("integrity_hash");
            obj.remove("auth_mac");
        }
        Ok(serde_json::to_vec(&clone)?)
    }

    fn payload_for_mac(&self) -> Result<Vec<u8>, CheckpointError> {
        // Domain-separated: domain || integrity payload (which already excludes
        // integrity_hash and auth_mac, and includes key_id when set).
        let mut out = Vec::with_capacity(AUTH_DOMAIN_SEP.len() + 64);
        out.extend_from_slice(AUTH_DOMAIN_SEP);
        out.extend_from_slice(&self.payload_for_hash()?);
        Ok(out)
    }

    pub fn compute_hash(&self) -> Result<String, CheckpointError> {
        let bytes = self.payload_for_hash()?;
        Ok(hex::encode(Sha256::digest(&bytes)))
    }

    pub fn compute_mac(&self, key: &AuthKey) -> Result<String, CheckpointError> {
        let bytes = self.payload_for_mac()?;
        let mut mac = HmacSha256::new_from_slice(key.key_bytes())
            .map_err(|_| CheckpointError::KeyProvider("invalid HMAC key length".into()))?;
        mac.update(&bytes);
        Ok(hex::encode(mac.finalize().into_bytes()))
    }

    pub fn validate_integrity(&self) -> Result<(), CheckpointError> {
        // Accept current and immediately prior schema for migration of
        // curve-boundary integrity-only checkpoints written under 0.2.0.
        if self.schema_version != CHECKPOINT_SCHEMA_VERSION && self.schema_version != "0.2.0" {
            return Err(CheckpointError::UnsupportedVersion(self.schema_version.clone()));
        }
        let actual = self.compute_hash()?;
        if actual != self.integrity_hash {
            return Err(CheckpointError::Integrity {
                expected: self.integrity_hash.clone(),
                actual,
            });
        }
        Ok(())
    }

    /// Validate authenticity under the given key. Constant-time MAC compare.
    pub fn validate_authenticity(&self, key: &AuthKey) -> Result<(), CheckpointError> {
        let Some(ref mac_hex) = self.auth_mac else {
            return Err(CheckpointError::MissingAuthentication);
        };
        match &self.key_id {
            Some(id) if id == key.id() => {}
            Some(id) => return Err(CheckpointError::UnknownKeyId(id.clone())),
            None => return Err(CheckpointError::MissingAuthentication),
        }
        let expected = self.compute_mac(key)?;
        let a = expected.as_bytes();
        let b = mac_hex.as_bytes();
        if a.len() != b.len() || a.ct_eq(b).unwrap_u8() != 1 {
            return Err(CheckpointError::Authenticity);
        }
        Ok(())
    }

    pub fn validate_for_job(
        &self,
        input_integer: &str,
        config_hash: &str,
        seed: u64,
        algorithm: &str,
        algorithm_version: &str,
    ) -> Result<(), CheckpointError> {
        self.validate_integrity()?;
        if self.input_integer != input_integer {
            return Err(CheckpointError::Mismatch("input mismatch".into()));
        }
        if self.config_hash != config_hash {
            return Err(CheckpointError::Mismatch("config_hash mismatch".into()));
        }
        if self.seed != seed {
            return Err(CheckpointError::Mismatch("seed mismatch".into()));
        }
        if self.algorithm != algorithm {
            return Err(CheckpointError::Mismatch("algorithm mismatch".into()));
        }
        if self.algorithm_version != algorithm_version {
            return Err(CheckpointError::Mismatch("algorithm_version mismatch".into()));
        }
        Ok(())
    }

    /// Full validation under an explicit authenticity policy.
    pub fn validate_with_auth(
        &self,
        input_integer: &str,
        config_hash: &str,
        seed: u64,
        algorithm: &str,
        algorithm_version: &str,
        mode: AuthMode,
        key: Option<&AuthKey>,
    ) -> Result<(), CheckpointError> {
        self.validate_for_job(input_integer, config_hash, seed, algorithm, algorithm_version)?;
        match mode {
            AuthMode::IntegrityOnly => Ok(()),
            AuthMode::Authenticated => {
                let key = key.ok_or_else(|| {
                    CheckpointError::KeyProvider("authenticated mode requires a key".into())
                })?;
                self.validate_authenticity(key)
            }
        }
    }
}

pub fn save_checkpoint<T: Serialize>(
    path: &Path,
    envelope: &CheckpointEnvelope<T>,
) -> Result<(), CheckpointError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let tmp = unique_tmp_path(path);
    let result = (|| {
        let mut f = File::create(&tmp)?;
        f.write_all(&serde_json::to_vec_pretty(envelope)?)?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        Ok::<(), CheckpointError>(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub fn load_checkpoint<T: Serialize + DeserializeOwned>(
    path: &Path,
) -> Result<CheckpointEnvelope<T>, CheckpointError> {
    let mut f = File::open(path)?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)?;
    if buf.is_empty() {
        return Err(CheckpointError::Truncated);
    }
    let env: CheckpointEnvelope<T> = serde_json::from_slice(&buf).map_err(|e| {
        if buf.contains(&b'{') && !buf.ends_with(b"}") {
            CheckpointError::Truncated
        } else {
            CheckpointError::Serde(e)
        }
    })?;
    env.validate_integrity()?;
    Ok(env)
}

/// Load and validate under an explicit authenticity policy.
pub fn load_checkpoint_with_auth<T: Serialize + DeserializeOwned>(
    path: &Path,
    mode: AuthMode,
    key: Option<&AuthKey>,
) -> Result<CheckpointEnvelope<T>, CheckpointError> {
    let env = load_checkpoint(path)?;
    match mode {
        AuthMode::IntegrityOnly => Ok(env),
        AuthMode::Authenticated => {
            let key = key.ok_or_else(|| {
                CheckpointError::KeyProvider("authenticated mode requires a key".into())
            })?;
            env.validate_authenticity(key)?;
            Ok(env)
        }
    }
}

fn unique_tmp_path(path: &Path) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let pid = std::process::id();
    let mut s = path.as_os_str().to_os_string();
    s.push(format!(".{pid}.{nanos}.tmp"));
    PathBuf::from(s)
}

#[derive(Debug, Clone)]
pub struct CheckpointConfig {
    pub path: PathBuf,
    pub interval_ops: u64,
    pub auth_mode: AuthMode,
    pub auth_key: Option<AuthKey>,
}

impl CheckpointConfig {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            interval_ops: 50_000,
            auth_mode: AuthMode::IntegrityOnly,
            auth_key: None,
        }
    }

    pub fn with_auth(mut self, key: AuthKey) -> Self {
        self.auth_mode = AuthMode::Authenticated;
        self.auth_key = Some(key);
        self
    }
}

#[cfg(test)]
#[path = "tests_mod.rs"]
mod tests;
