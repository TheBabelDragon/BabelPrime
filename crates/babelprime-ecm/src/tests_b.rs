//! ECM unit tests (part B).
use super::*;
use crate::montgomery::{MontCurve, Point};
use crate::util::batch_gcd_check;
use babelprime_checkpoint::{load_checkpoint, load_checkpoint_with_auth, AuthKey};
use num_traits::{One, Zero};

#[test]
fn mid_curve_multiple_forced_positions() {
    let n = BigUint::from(455839u32);
    let params = EcmParams::stage1_only(45, 6, 11);
    let budgets = [15u64, 28, 45, 70];
    let mut saw_scalar = false;
    for &budget in &budgets {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pos.ckpt");
        let cfg = CheckpointConfig {
            path: path.clone(),
            interval_ops: 1,
            auth_mode: AuthMode::IntegrityOnly,
            auth_key: None,
        };
        let _ = ecm_run(&n, &params, budget, None, Some(&cfg), None, 0, "455839", "pos").unwrap();
        if path.exists() {
            let env: CheckpointEnvelope<EcmCheckpointState> = load_checkpoint(&path).unwrap();
            if let Some(sm) = env.state.scalar_mul {
                saw_scalar = true;
                assert!(sm.next_bit >= -1);
                let out = ecm_run(
                    &n,
                    &params,
                    5_000_000,
                    None,
                    None,
                    Some(EcmCheckpointState {
                        scalar_mul: Some(sm),
                        ..env.state
                    }),
                    env.operations_consumed,
                    "455839",
                    "pos",
                )
                .unwrap();
                assert!(!matches!(out, EcmOutcome::InvalidConfig(_)));
            }
        }
    }
    assert!(saw_scalar, "at least one budget must produce scalar_mul state");
}

#[test]
fn authenticated_checkpoint_must_write_and_load() {
    let n = BigUint::from(455839u32);
    let params = EcmParams {
        b1: 25,
        b2: Some(600),
        max_curves: 12,
        seed: 99,
        max_b1: DEFAULT_MAX_B1,
        max_b2: DEFAULT_MAX_B2,
    };
    let key = AuthKey::new("primary", b"unit-test-secret-key-material!!").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("auth.ckpt");

    let uninterrupted =
        ecm_run(&n, &params, 80_000_000, None, None, None, 0, "455839", "authcfg").unwrap();

    let cfg = CheckpointConfig {
        path: path.clone(),
        interval_ops: 1,
        auth_mode: AuthMode::Authenticated,
        auth_key: Some(key.clone()),
    };
    let interrupted =
        ecm_run(&n, &params, 40, None, Some(&cfg), None, 0, "455839", "authcfg").unwrap();
    assert!(
        path.exists(),
        "authenticated checkpoint must be written: {interrupted:?}"
    );

    let env: CheckpointEnvelope<EcmCheckpointState> =
        load_checkpoint_with_auth(&path, AuthMode::Authenticated, Some(&key))
            .expect("authenticated restore must succeed");
    assert_eq!(env.key_id.as_deref(), Some("primary"));
    assert!(env.auth_mac.is_some());

    let resumed = ecm_run(
        &n,
        &params,
        80_000_000,
        None,
        None,
        Some(env.state.clone()),
        env.operations_consumed,
        "455839",
        "authcfg",
    )
    .unwrap();

    match (uninterrupted.factor(), resumed.factor()) {
        (Some(a), Some(b)) => {
            assert_eq!(a, b, "auth-resume factor must match uninterrupted");
            assert_eq!(&n % a, BigUint::zero());
        }
        (None, None) => {}
        (a, b) => panic!("auth-resume mismatch full={a:?} resumed={b:?}"),
    }

    let wrong = AuthKey::new("primary", b"wrong-secret-key-material!!!!!!").unwrap();
    assert!(load_checkpoint_with_auth::<EcmCheckpointState>(
        &path,
        AuthMode::Authenticated,
        Some(&wrong),
    )
    .is_err());
    let unknown = AuthKey::new("other", b"unit-test-secret-key-material!!").unwrap();
    assert!(load_checkpoint_with_auth::<EcmCheckpointState>(
        &path,
        AuthMode::Authenticated,
        Some(&unknown),
    )
    .is_err());

    let plain = CheckpointEnvelope::new(
        ECM_ALGORITHM_VERSION,
        "455839",
        "authcfg",
        params.seed,
        1,
        ECM_ALGORITHM_ID,
        env.state.clone(),
    )
    .unwrap();
    assert!(plain
        .validate_with_auth(
            "455839",
            "authcfg",
            params.seed,
            ECM_ALGORITHM_ID,
            ECM_ALGORITHM_VERSION,
            AuthMode::Authenticated,
            Some(&key),
        )
        .is_err());

    // Tampered payload must be rejected under authenticated mode.
    {
        let raw = std::fs::read_to_string(&path).expect("read auth ckpt");
        let mut chars: Vec<char> = raw.chars().collect();
        let mid = chars.len() / 2;
        if chars[mid].is_ascii_digit() {
            chars[mid] = if chars[mid] == '0' { '1' } else { '0' };
        } else if chars[mid].is_ascii_alphabetic() {
            chars[mid] = if chars[mid] == 'a' { 'b' } else { 'a' };
        } else {
            chars[mid] = 'X';
        }
        let tampered: String = chars.into_iter().collect();
        let tamper_path = dir.path().join("auth_tampered.ckpt");
        std::fs::write(&tamper_path, tampered).unwrap();
        assert!(
            load_checkpoint_with_auth::<EcmCheckpointState>(
                &tamper_path,
                AuthMode::Authenticated,
                Some(&key),
            )
            .is_err(),
            "tampered authenticated checkpoint must be rejected"
        );
    }
}

#[test]
fn ecm_stage1_only_regression() {
    let n = BigUint::from(143u32);
    let params = EcmParams::stage1_only(80, 30, 3);
    let a = try_ecm_factor(&n, &params, 2_000_000, None).unwrap();
    let b = try_ecm_factor(&n, &params, 2_000_000, None).unwrap();
    assert_eq!(a, b);
}

#[test]
fn ecm_prime_no_factor() {
    let n = BigUint::from(97u32);
    let params = EcmParams::stage1_only(50, 5, 1);
    let out = ecm_run(&n, &params, 500_000, None, None, None, 0, "97", "h").unwrap();
    assert!(out.factor().is_none());
}

#[test]
fn batch_gcd_isolation() {
    let n = BigUint::from(143u32);
    let mut ops = 0u64;
    let batch = vec![
        BigUint::from(2u32),
        BigUint::from(22u32),
        BigUint::from(3u32),
    ];
    let acc = batch.iter().fold(BigUint::one(), |a, z| (&a * z) % &n);
    let f = batch_gcd_check(&acc, &batch, &n, &mut ops);
    assert_eq!(f, Some(BigUint::from(11u32)));
}

#[test]
fn differential_add_uses_difference() {
    let n = BigUint::from(97u32);
    let curve = MontCurve {
        n: &n,
        a24: BigUint::from(3u32),
    };
    let p = Point {
        x: BigUint::from(5u32),
        z: BigUint::one(),
    };
    let mut ops = 0;
    let p2 = curve.double(&p, &mut ops);
    let p3_via_add = curve.add(&p2, &p, &p, &mut ops);
    let p3_via_scalar = curve.scalar_mul(&p, &BigUint::from(3u32), &mut ops);
    assert_eq!(
        (&p3_via_add.x * &p3_via_scalar.z) % &n,
        (&p3_via_scalar.x * &p3_via_add.z) % &n
    );
}
