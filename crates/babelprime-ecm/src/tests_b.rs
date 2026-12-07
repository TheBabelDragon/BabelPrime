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
    let params = EcmParams::stage1_only(60, 12, 99);
    let key = AuthKey::new("primary", b"unit-test-secret-key-material!!").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("auth.ckpt");
    let cfg = CheckpointConfig {
        path: path.clone(),
        interval_ops: 1,
        auth_mode: AuthMode::Authenticated,
        auth_key: Some(key.clone()),
    };
    let _ = ecm_run(&n, &params, 35, None, Some(&cfg), None, 0, "455839", "authcfg").unwrap();

    assert!(path.exists(), "authenticated checkpoint must be written");
    let env: CheckpointEnvelope<EcmCheckpointState> =
        load_checkpoint_with_auth(&path, AuthMode::Authenticated, Some(&key))
            .expect("authenticated restore must succeed");
    assert_eq!(env.key_id.as_deref(), Some("primary"));
    assert!(env.auth_mac.is_some());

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

#[test]
fn stage2_mid_prime_interrupt_and_resume() {
    let n = BigUint::from(455839u32);
    let params = EcmParams {
        b1: 10,
        b2: Some(5000),
        max_curves: 5,
        seed: 5,
        max_b1: DEFAULT_MAX_B1,
        max_b2: DEFAULT_MAX_B2,
    };
    let full = ecm_run(&n, &params, 80_000_000, None, None, None, 0, "455839", "midp").unwrap();

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("midp.ckpt");
    let cfg = CheckpointConfig {
        path: path.clone(),
        interval_ops: 1,
        auth_mode: AuthMode::IntegrityOnly,
        auth_key: None,
    };
    let _ = ecm_run(&n, &params, 40, None, Some(&cfg), None, 0, "455839", "midp").unwrap();
    assert!(path.exists(), "checkpoint must exist after mid-prime interrupt");
    let env: CheckpointEnvelope<EcmCheckpointState> = load_checkpoint(&path).unwrap();
    if let Some(ref s2) = env.state.stage2 {
        assert_eq!(s2.b1, params.b1);
        assert_eq!(s2.b2, params.b2.unwrap());
        if s2.ladder_next_bit.is_some() {
            assert!(s2.ladder_r0_x.is_some() && s2.ladder_r1_x.is_some());
        }
    }
    let resumed = ecm_run(
        &n,
        &params,
        80_000_000,
        None,
        None,
        Some(env.state),
        env.operations_consumed,
        "455839",
        "midp",
    )
    .unwrap();
    if let (Some(a), Some(b)) = (full.factor(), resumed.factor()) {
        assert_eq!(a, b);
        assert_eq!(&n % a, BigUint::zero());
    }
}

#[test]
fn stage2_repeated_small_budget_interrupts() {
    let n = BigUint::from(455839u32);
    let params = EcmParams {
        b1: 8,
        b2: Some(3000),
        max_curves: 8,
        seed: 9,
        max_b1: DEFAULT_MAX_B1,
        max_b2: DEFAULT_MAX_B2,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rep.ckpt");
    let mut resume: Option<EcmCheckpointState> = None;
    let mut ops_base = 0u64;
    for step in 0..6 {
        let cfg = CheckpointConfig {
            path: path.clone(),
            interval_ops: 1,
            auth_mode: AuthMode::IntegrityOnly,
            auth_key: None,
        };
        let out = ecm_run(
            &n,
            &params,
            ops_base + 25,
            None,
            Some(&cfg),
            resume.clone(),
            ops_base,
            "455839",
            "rep",
        )
        .unwrap();
        match out {
            EcmOutcome::Interrupted { operations, .. } => {
                ops_base = operations;
                if path.exists() {
                    let env: CheckpointEnvelope<EcmCheckpointState> =
                        load_checkpoint(&path).unwrap();
                    resume = Some(env.state);
                    ops_base = env.operations_consumed.max(ops_base);
                }
            }
            EcmOutcome::Stage1Factor(_) | EcmOutcome::Stage2Factor(_) | EcmOutcome::NoFactor { .. } => {
                return;
            }
            EcmOutcome::InvalidConfig(m) => panic!("invalid at step {step}: {m}"),
        }
    }
    if let Some(st) = resume {
        let _ = ecm_run(
            &n,
            &params,
            50_000_000,
            None,
            None,
            Some(st),
            ops_base,
            "455839",
            "rep",
        )
        .unwrap();
    }
}

#[test]
fn stage2_rejects_corrupted_identity() {
    let n = BigUint::from(455839u32);
    let params = EcmParams {
        b1: 20,
        b2: Some(200),
        max_curves: 3,
        seed: 1,
        max_b1: DEFAULT_MAX_B1,
        max_b2: DEFAULT_MAX_B2,
    };
    let s2 = Stage2CheckpointState {
        modulus: "1".into(),
        curve_index: 0,
        curve_seed: 0,
        a24: "1".into(),
        q_x: "1".into(),
        q_z: "1".into(),
        next_prime: 23,
        b1: 20,
        b2: 200,
        acc: "1".into(),
        batch_z: vec![],
        operations: 10,
        algorithm_version: ECM_ALGORITHM_VERSION.into(),
        checkpoint_schema: babelprime_checkpoint::CHECKPOINT_SCHEMA_VERSION.into(),
        ladder_next_bit: None,
        ladder_r0_x: None,
        ladder_r0_z: None,
        ladder_r1_x: None,
        ladder_r1_z: None,
    };
    let st = EcmCheckpointState {
        b1: params.b1,
        b2: params.b2,
        max_curves: params.max_curves,
        next_curve: 0,
        curves_completed: 0,
        stage: EcmStage::Stage2,
        scalar_mul: None,
        stage2: Some(s2),
    };
    let out = ecm_run(&n, &params, 1_000_000, None, None, Some(st), 10, "455839", "x").unwrap();
    assert!(matches!(out, EcmOutcome::InvalidConfig(_)));
}

#[test]
fn b1_exceeds_max_rejected() {
    let p = EcmParams {
        b1: 5_000_000,
        b2: None,
        max_curves: 2,
        seed: 1,
        max_b1: 1000,
        max_b2: DEFAULT_MAX_B2,
    };
    assert!(p.validate().is_err());
}
