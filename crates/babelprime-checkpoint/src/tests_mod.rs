use super::*;
use serde_json::json;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct DummyState {
    step: u64,
    label: String,
}

fn sample_env(step: u64) -> CheckpointEnvelope<DummyState> {
    CheckpointEnvelope::new(
        DEFAULT_ALGORITHM_VERSION,
        "91",
        "deadbeef",
        42,
        step * 10,
        "dummy",
        DummyState {
            step,
            label: "ok".into(),
        },
    )
    .unwrap()
}

fn test_key(id: &str) -> AuthKey {
    AuthKey::new(id, b"test-secret-key-material-32b!!".to_vec()).unwrap()
}

#[test]
fn round_trip_integrity() {
    let env = sample_env(3);
    env.validate_integrity().unwrap();
    assert_eq!(env.integrity_hash.len(), 64);
    let restored: CheckpointEnvelope<DummyState> =
        serde_json::from_slice(&serde_json::to_vec(&env).unwrap()).unwrap();
    restored.validate_integrity().unwrap();
    assert_eq!(restored.state.step, 3);
}

#[test]
fn reject_tampered_payload() {
    let env = sample_env(1);
    let mut v = serde_json::to_value(&env).unwrap();
    v["state"]["step"] = json!(999);
    let tampered: CheckpointEnvelope<DummyState> = serde_json::from_value(v).unwrap();
    assert!(matches!(
        tampered.validate_integrity(),
        Err(CheckpointError::Integrity { .. })
    ));
}

#[test]
fn reject_version_mismatch() {
    let mut env = sample_env(1);
    env.schema_version = "9.9.9".into();
    env.integrity_hash = env.compute_hash().unwrap();
    assert!(matches!(
        env.validate_integrity(),
        Err(CheckpointError::UnsupportedVersion(_))
    ));
}

#[test]
fn reject_algorithm_version_mismatch() {
    let env = sample_env(1);
    assert!(matches!(
        env.validate_for_job("91", "deadbeef", 42, "dummy", "0.1.0"),
        Err(CheckpointError::Mismatch(_))
    ));
}

#[test]
fn atomic_save_load() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("job.ckpt");
    save_checkpoint(&path, &sample_env(7)).unwrap();
    let loaded: CheckpointEnvelope<DummyState> = load_checkpoint(&path).unwrap();
    assert_eq!(loaded.state.step, 7);
    assert_eq!(loaded.operations_consumed, 70);
}

#[test]
fn reject_empty_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty.ckpt");
    File::create(&path).unwrap();
    assert!(matches!(
        load_checkpoint::<DummyState>(&path),
        Err(CheckpointError::Truncated)
    ));
}

#[test]
fn deterministic_hash() {
    assert_eq!(sample_env(5).integrity_hash, sample_env(5).integrity_hash);
}

#[test]
fn valid_mac() {
    let key = test_key("k1");
    let env = sample_env(2).with_authentication(&key).unwrap();
    env.validate_integrity().unwrap();
    env.validate_authenticity(&key).unwrap();
    assert_eq!(env.key_id.as_deref(), Some("k1"));
    assert!(env.auth_mac.is_some());
}

#[test]
fn modified_state_fails_mac() {
    let key = test_key("k1");
    let env = sample_env(2).with_authentication(&key).unwrap();
    let mut v = serde_json::to_value(&env).unwrap();
    v["state"]["step"] = json!(999);
    let mut tampered: CheckpointEnvelope<DummyState> = serde_json::from_value(v).unwrap();
    assert!(tampered.validate_authenticity(&key).is_err());
    tampered.integrity_hash = tampered.compute_hash().unwrap();
    assert!(matches!(
        tampered.validate_authenticity(&key),
        Err(CheckpointError::Authenticity)
    ));
}

#[test]
fn modified_metadata_fails_mac() {
    let key = test_key("k1");
    let env = sample_env(2).with_authentication(&key).unwrap();
    let mut v = serde_json::to_value(&env).unwrap();
    v["seed"] = json!(99);
    let mut tampered: CheckpointEnvelope<DummyState> = serde_json::from_value(v).unwrap();
    tampered.integrity_hash = tampered.compute_hash().unwrap();
    assert!(matches!(
        tampered.validate_authenticity(&key),
        Err(CheckpointError::Authenticity)
    ));
}

#[test]
fn wrong_key_rejected() {
    let key_a = test_key("k1");
    let key_b = AuthKey::new("k1", b"different-secret-material!!!!".to_vec()).unwrap();
    let env = sample_env(2).with_authentication(&key_a).unwrap();
    assert!(matches!(
        env.validate_authenticity(&key_b),
        Err(CheckpointError::Authenticity)
    ));
}

#[test]
fn unknown_key_id_rejected() {
    let key_a = test_key("k1");
    let key_b = test_key("other");
    let env = sample_env(2).with_authentication(&key_a).unwrap();
    assert!(matches!(
        env.validate_authenticity(&key_b),
        Err(CheckpointError::UnknownKeyId(_))
    ));
}

#[test]
fn missing_mac_rejected_in_authenticated_mode() {
    let key = test_key("k1");
    let env = sample_env(2); // no MAC
    assert!(matches!(
        env.validate_authenticity(&key),
        Err(CheckpointError::MissingAuthentication)
    ));
    assert!(matches!(
        env.validate_with_auth("91", "deadbeef", 42, "dummy", DEFAULT_ALGORITHM_VERSION, AuthMode::Authenticated, Some(&key)),
        Err(CheckpointError::MissingAuthentication)
    ));
}

#[test]
fn integrity_only_accepts_without_mac() {
    let env = sample_env(2);
    env.validate_with_auth(
        "91",
        "deadbeef",
        42,
        "dummy",
        DEFAULT_ALGORITHM_VERSION,
        AuthMode::IntegrityOnly,
        None,
    )
    .unwrap();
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
