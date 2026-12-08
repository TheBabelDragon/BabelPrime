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
    #[error("key provider error: {0}")]
    KeyProvider(String),
    #[error("invalid key: {0}")]
    InvalidKey(String),
}

/// Authentication key material. Never logged or serialized.
#[derive(Clone)]
pub struct AuthKey {
    id: String,
    key: Vec<u8>,
}

impl AuthKey {
    pub fn new(id: impl Into<String>, key: impl AsRef<[u8]>) -> Result<Self, CheckpointError> {
        let id = id.into();
        let key = key.as_ref().to_vec();
        if id.is_empty() {
            return Err(CheckpointError::InvalidKey("key id must be non-empty".into()));
        }
        if key.len() < 16 {
            return Err(CheckpointError::InvalidKey("key material must be at least 16 bytes".into()));
        }
        Ok(Self { id, key })
    }

    pub fn id(&self) -> &str {
        &self.id
    }
}

impl std::fmt::Debug for AuthKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthKey").field("id", &self.id).field("key", &"[REDACTED]").finish()
    }
}

/// Where to load the authentication key from.
#[derive(Debug, Clone)]
pub enum AuthKeyProvider {
    Inline(AuthKey),
    Env { key_id: String, var: String },
    KeyFile { key_id: String, path: PathBuf },
}

impl AuthKeyProvider {
    pub fn resolve(&self) -> Result<AuthKey, CheckpointError> {
        match self {
            AuthKeyProvider::Inline(k) => Ok(k.clone()),
            AuthKeyProvider::Env { key_id, var } => {
                let val = std::env::var(var).map_err(|_| {
                    CheckpointError::KeyProvider(format!("env var {var} not set"))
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
        }
    }
}

/// Checkpoint write configuration.
#[derive(Debug, Clone)]
pub struct CheckpointConfig {
    pub path: PathBuf,
    pub interval_ops: u64,
    pub auth_mode: AuthMode,
    pub auth_key: Option<AuthKey>,
}

/// Versioned checkpoint envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointEnvelope<T> {
    pub schema_version: String,
    pub algorithm_version: String,
    pub algorithm_id: String,
    pub input_canonical: String,
    pub config_hash: String,
    pub seed: u64,
    pub operations_consumed: u64,
    pub state: T,
    pub integrity_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_mac: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_id: Option<String>,
}

impl<T: Serialize + DeserializeOwned> CheckpointEnvelope<T> {
    pub fn new(
        algorithm_version: impl Into<String>,
        input_canonical: impl Into<String>,
        config_hash: impl Into<String>,
        seed: u64,
        operations_consumed: u64,
        algorithm_id: impl Into<String>,
        state: T,
    ) -> Result<Self, CheckpointError> {
        let mut env = Self {
            schema_version: CHECKPOINT_SCHEMA_VERSION.into(),
            algorithm_version: algorithm_version.into(),
            algorithm_id: algorithm_id.into(),
            input_canonical: input_canonical.into(),
            config_hash: config_hash.into(),
            seed,
            operations_consumed,
            state,
            integrity_hash: String::new(),
            auth_mac: None,
            key_id: None,
        };
        env.integrity_hash = env.compute_hash()?;
        Ok(env)
    }

    pub fn with_authentication(mut self, key: &AuthKey) -> Result<Self, CheckpointError> {
        self.key_id = Some(key.id.clone());
        self.auth_mac = Some(self.compute_mac(key)?);
        Ok(self)
    }

    fn payload_bytes(&self) -> Result<Vec<u8>, CheckpointError> {
        #[derive(Serialize)]
        struct Payload<'a, T> {
            schema_version: &'a str,
            algorithm_version: &'a str,
            algorithm_id: &'a str,
            input_canonical: &'a str,
            config_hash: &'a str,
            seed: u64,
            operations_consumed: u64,
            state: &'a T,
            key_id: &'a Option<String>,
        }
        let p = Payload {
            schema_version: &self.schema_version,
            algorithm_version: &self.algorithm_version,
            algorithm_id: &self.algorithm_id,
            input_canonical: &self.input_canonical,
            config_hash: &self.config_hash,
            seed: self.seed,
            operations_consumed: self.operations_consumed,
            state: &self.state,
            key_id: &self.key_id,
        };
        Ok(serde_json::to_vec(&p)?)
    }

    pub fn compute_hash(&self) -> Result<String, CheckpointError> {
        let bytes = self.payload_bytes()?;
        let mut hasher = Sha256::new();
        hasher.update(&bytes);
        Ok(format!("{:x}", hasher.finalize()))
    }

    pub fn compute_mac(&self, key: &AuthKey) -> Result<String, CheckpointError> {
        let bytes = self.payload_bytes()?;
        let mut mac = HmacSha256::new_from_slice(&key.key)
            .map_err(|_| CheckpointError::InvalidKey("HMAC key length".into()))?;
        mac.update(AUTH_DOMAIN_SEP);
        mac.update(&bytes);
        Ok(format!("{:x}", mac.finalize().into_bytes()))
    }

    pub fn validate_integrity(&self) -> Result<(), CheckpointError> {
        if self.schema_version != CHECKPOINT_SCHEMA_VERSION
            && self.schema_version != "0.2.0"
            && self.schema_version != "0.1.0"
        {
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

    pub fn validate_authenticity(&self, key: &AuthKey) -> Result<(), CheckpointError> {
        let Some(ref mac_hex) = self.auth_mac else {
            return Err(CheckpointError::MissingAuthentication);
        };
        match &self.key_id {
            Some(id) if id == &key.id => {}
            Some(id) => return Err(CheckpointError::UnknownKeyId(id.clone())),
            None => return Err(CheckpointError::MissingAuthentication),
        }
        let expected = self.compute_mac(key)?;
        let a = expected.as_bytes();
        let b = mac_hex.as_bytes();
        if a.len() != b.len() || !bool::from(a.ct_eq(b)) {
            return Err(CheckpointError::Authenticity);
        }
        Ok(())
    }

    pub fn validate_with_auth(
        &self,
        input_canonical: &str,
        config_hash: &str,
        seed: u64,
        algorithm_id: &str,
        algorithm_version: &str,
        auth_mode: AuthMode,
        auth_key: Option<&AuthKey>,
    ) -> Result<(), CheckpointError> {
        self.validate_integrity()?;
        if self.input_canonical != input_canonical {
            return Err(CheckpointError::Mismatch("input_canonical".into()));
        }
        if self.config_hash != config_hash {
            return Err(CheckpointError::Mismatch("config_hash".into()));
        }
        if self.seed != seed {
            return Err(CheckpointError::Mismatch("seed".into()));
        }
        if self.algorithm_id != algorithm_id {
            return Err(CheckpointError::Mismatch("algorithm_id".into()));
        }
        if self.algorithm_version != algorithm_version {
            return Err(CheckpointError::Mismatch("algorithm_version".into()));
        }
        match auth_mode {
            AuthMode::IntegrityOnly => Ok(()),
            AuthMode::Authenticated => {
                let key = auth_key.ok_or(CheckpointError::MissingAuthentication)?;
                self.validate_authenticity(key)
            }
        }
    }
}

pub fn save_checkpoint<T: Serialize>(path: &Path, env: &CheckpointEnvelope<T>) -> Result<(), CheckpointError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = unique_tmp_path(path);
    let bytes = serde_json::to_vec_pretty(env)?;
    {
        let mut f = File::create(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn load_checkpoint<T: Serialize + DeserializeOwned>(path: &Path) -> Result<CheckpointEnvelope<T>, CheckpointError> {
    load_checkpoint_with_auth(path, AuthMode::IntegrityOnly, None)
}

pub fn load_checkpoint_with_auth<T: Serialize + DeserializeOwned>(
    path: &Path,
    auth_mode: AuthMode,
    auth_key: Option<&AuthKey>,
) -> Result<CheckpointEnvelope<T>, CheckpointError> {
    let mut f = File::open(path)?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf)?;
    if buf.is_empty() {
        return Err(CheckpointError::Truncated);
    }
    let env: CheckpointEnvelope<T> = serde_json::from_slice(&buf)?;
    env.validate_integrity()?;
    if auth_mode == AuthMode::Authenticated {
        let key = auth_key.ok_or(CheckpointError::MissingAuthentication)?;
        env.validate_authenticity(key)?;
    }
    Ok(env)
}

fn unique_tmp_path(path: &Path) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let pid = std::process::id();
    let mut s = path.as_os_str().to_os_string();
    s.push(format!(".{pid}.{nanos}.tmp"));
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
    struct DummyState {
        step: u64,
        label: String,
    }

    fn test_key(id: &str) -> AuthKey {
        AuthKey::new(id, b"test-secret-key-material!!").unwrap()
    }

    fn sample_env(step: u64) -> CheckpointEnvelope<DummyState> {
        CheckpointEnvelope::new(
            DEFAULT_ALGORITHM_VERSION,
            "n=123",
            "cfg",
            42,
            step * 10,
            "dummy",
            DummyState { step, label: "ok".into() },
        )
        .unwrap()
    }

    #[test]
    fn integrity_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("c.ckpt");
        let env = sample_env(1);
        save_checkpoint(&path, &env).unwrap();
        let loaded: CheckpointEnvelope<DummyState> = load_checkpoint(&path).unwrap();
        assert_eq!(loaded.state.step, 1);
        loaded.validate_integrity().unwrap();
    }

    #[test]
    fn integrity_detects_tamper() {
        let mut env = sample_env(2);
        env.validate_integrity().unwrap();
        let mut tampered = env.clone();
        tampered.operations_consumed += 1;
        assert!(matches!(tampered.validate_integrity(), Err(CheckpointError::Integrity { .. })));
    }

    #[test]
    fn unsupported_version() {
        let mut env = sample_env(1);
        env.schema_version = "9.9.9".into();
        env.integrity_hash = env.compute_hash().unwrap();
        assert!(matches!(env.validate_integrity(), Err(CheckpointError::UnsupportedVersion(_))));
    }

    #[test]
    fn truncated_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("empty.ckpt");
        File::create(&path).unwrap();
        assert!(matches!(load_checkpoint::<DummyState>(&path), Err(CheckpointError::Truncated)));
    }

    #[test]
    fn auth_round_trip() {
        let key = test_key("k1");
        let env = sample_env(3).with_authentication(&key).unwrap();
        env.validate_authenticity(&key).unwrap();
        env.validate_integrity().unwrap();
    }

    #[test]
    fn auth_detects_state_tamper() {
        let key = test_key("k1");
        let env = sample_env(3).with_authentication(&key).unwrap();
        let mut tampered = env.clone();
        tampered.state.step = 99;
        tampered.integrity_hash = tampered.compute_hash().unwrap();
        assert!(matches!(tampered.validate_authenticity(&key), Err(CheckpointError::Authenticity)));
    }

    #[test]
    fn auth_detects_mac_tamper() {
        let key = test_key("k1");
        let mut tampered = sample_env(3).with_authentication(&key).unwrap();
        if let Some(ref mut m) = tampered.auth_mac {
            m.push('0');
        }
        assert!(matches!(tampered.validate_authenticity(&key), Err(CheckpointError::Authenticity)));
    }

    #[test]
    fn auth_wrong_key() {
        let key_a = test_key("k1");
        let key_b = AuthKey::new("k1", b"different-secret-material!").unwrap();
        let env = sample_env(3).with_authentication(&key_a).unwrap();
        assert!(matches!(env.validate_authenticity(&key_b), Err(CheckpointError::Authenticity)));
    }

    #[test]
    fn auth_unknown_key_id() {
        let key_a = test_key("k1");
        let key_b = test_key("other");
        let env = sample_env(3).with_authentication(&key_a).unwrap();
        assert!(matches!(env.validate_authenticity(&key_b), Err(CheckpointError::UnknownKeyId(_))));
    }

    #[test]
    fn auth_key_rotation() {
        let old = test_key("old");
        let new = test_key("new");
        let env_old = sample_env(1).with_authentication(&old).unwrap();
        let env_new = sample_env(2).with_authentication(&new).unwrap();
        env_old.validate_authenticity(&old).unwrap();
        env_new.validate_authenticity(&new).unwrap();
        assert!(env_old.validate_authenticity(&new).is_err());
        assert!(env_new.validate_authenticity(&old).is_err());
    }

    #[test]
    fn auth_serialization_round_trip() {
        let key = test_key("k1");
        let env = sample_env(5).with_authentication(&key).unwrap();
        let bytes = serde_json::to_vec(&env).unwrap();
        let restored: CheckpointEnvelope<DummyState> = serde_json::from_slice(&bytes).unwrap();
        restored.validate_integrity().unwrap();
        restored.validate_authenticity(&key).unwrap();
        let s = String::from_utf8_lossy(&bytes);
        assert!(!s.contains("test-secret-key-material"));
    }

    #[test]
    fn auth_key_debug_redacts() {
        let key = test_key("k1");
        let d = format!("{key:?}");
        assert!(d.contains("REDACTED"));
        assert!(!d.contains("test-secret"));
    }

    #[test]
    fn load_with_auth_modes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auth.ckpt");
        let key = test_key("k1");
        let env = sample_env(3).with_authentication(&key).unwrap();
        save_checkpoint(&path, &env).unwrap();

        let loaded: CheckpointEnvelope<DummyState> =
            load_checkpoint_with_auth(&path, AuthMode::Authenticated, Some(&key)).unwrap();
        assert_eq!(loaded.state.step, 3);

        let wrong = AuthKey::new("k1", b"wrong-key-material-xxxxxxxxx").unwrap();
        assert!(load_checkpoint_with_auth::<DummyState>(
            &path,
            AuthMode::Authenticated,
            Some(&wrong)
        )
        .is_err());

        let _: CheckpointEnvelope<DummyState> =
            load_checkpoint_with_auth(&path, AuthMode::IntegrityOnly, None).unwrap();
    }

    #[test]
    fn key_provider_inline() {
        let key = test_key("inline");
        let p = AuthKeyProvider::Inline(key.clone());
        let resolved = p.resolve().unwrap();
        assert_eq!(resolved.id(), "inline");
    }

    #[test]
    fn schema_0_2_0_integrity_still_loads() {
        let mut env = sample_env(1);
        env.schema_version = "0.2.0".into();
        env.integrity_hash = env.compute_hash().unwrap();
        env.validate_integrity().unwrap();
    }
}
