//! ECM unit tests (part C — conclusive Stage 2 / resource bounds).
use super::*;
use babelprime_checkpoint::load_checkpoint;
use num_traits::{One, Zero};

#[test]
fn stage2_mid_prime_interrupt_and_resume() {
    let n = BigUint::from(455839u32);
    let params = EcmParams {
        b1: 10,
        b2: Some(8000),
        max_curves: 4,
        seed: 5,
        max_b1: DEFAULT_MAX_B1,
        max_b2: DEFAULT_MAX_B2,
    };
    let full =
        ecm_run(&n, &params, 80_000_000, None, None, None, 0, "455839", "midp").unwrap();

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("midp.ckpt");

    let mut resume: Option<EcmCheckpointState> = None;
    let mut ops_base = 0u64;
    let mut reached_stage2 = false;
    for budget in [200u64, 400, 800, 1_600, 3_200, 6_400, 12_800] {
        let cfg = CheckpointConfig {
            path: path.clone(),
            interval_ops: 1,
            auth_mode: AuthMode::IntegrityOnly,
            auth_key: None,
        };
        let out = ecm_run(
            &n,
            &params,
            budget,
            None,
            Some(&cfg),
            resume.clone(),
            ops_base,
            "455839",
            "midp",
        )
        .unwrap();
        match out {
            EcmOutcome::Interrupted { operations, .. } => {
                ops_base = operations;
                assert!(path.exists());
                let env: CheckpointEnvelope<EcmCheckpointState> =
                    load_checkpoint(&path).unwrap();
                ops_base = env.operations_consumed.max(ops_base);
                if env.state.stage2.is_some() {
                    reached_stage2 = true;
                    resume = Some(env.state);
                    break;
                }
                resume = Some(env.state);
            }
            EcmOutcome::Stage1Factor(_)
            | EcmOutcome::Stage2Factor(_)
            | EcmOutcome::NoFactor { .. } => {
                return;
            }
            EcmOutcome::InvalidConfig(m) => panic!("invalid: {m}"),
        }
    }
    assert!(reached_stage2, "must reach Stage 2 under growing budgets");

    let mut ladder_seen = false;
    let mut saved_bit: Option<i64> = None;
    for step in 0..10 {
        let cfg = CheckpointConfig {
            path: path.clone(),
            interval_ops: 1,
            auth_mode: AuthMode::IntegrityOnly,
            auth_key: None,
        };
        let out = ecm_run(
            &n,
            &params,
            ops_base + 5,
            None,
            Some(&cfg),
            resume.clone(),
            ops_base,
            "455839",
            "midp",
        )
        .unwrap();
        match out {
            EcmOutcome::Interrupted { operations, .. } => {
                ops_base = operations;
                assert!(path.exists(), "checkpoint after mid-prime interrupt");
                let env: CheckpointEnvelope<EcmCheckpointState> =
                    load_checkpoint(&path).unwrap();
                let s2 = env
                    .state
                    .stage2
                    .as_ref()
                    .expect("Stage 2 checkpoint required after Stage 2 interrupt");
                assert_eq!(s2.modulus, n.to_str_radix(10));
                assert_eq!(s2.b1, params.b1);
                assert_eq!(s2.b2, params.b2.unwrap());
                if let Some(bit) = s2.ladder_next_bit {
                    assert!(bit >= 0, "ladder_next_bit must be non-negative");
                    assert!(s2.ladder_r0_x.is_some(), "ladder_r0_x required");
                    assert!(s2.ladder_r0_z.is_some(), "ladder_r0_z required");
                    assert!(s2.ladder_r1_x.is_some(), "ladder_r1_x required");
                    assert!(s2.ladder_r1_z.is_some(), "ladder_r1_z required");
                    if let Some(prev) = saved_bit {
                        assert!(
                            bit <= prev,
                            "resumed bit must not go backwards: was {prev}, now {bit}"
                        );
                    }
                    saved_bit = Some(bit);
                    ladder_seen = true;
                }
                ops_base = env.operations_consumed.max(ops_base);
                resume = Some(env.state);
                if ladder_seen && step >= 2 {
                    break;
                }
            }
            EcmOutcome::Stage1Factor(_)
            | EcmOutcome::Stage2Factor(_)
            | EcmOutcome::NoFactor { .. } => break,
            EcmOutcome::InvalidConfig(m) => panic!("invalid: {m}"),
        }
    }
    assert!(
        ladder_seen,
        "must observe complete mid-prime ladder fields in Stage 2 checkpoint"
    );

    let final_out = ecm_run(
        &n,
        &params,
        80_000_000,
        None,
        None,
        resume,
        ops_base,
        "455839",
        "midp",
    )
    .unwrap();
    match (full.factor(), final_out.factor()) {
        (Some(a), Some(b)) => {
            assert_eq!(a, b, "resumed factor must equal uninterrupted factor");
            assert_eq!(&n % a, BigUint::zero());
        }
        (None, None) => {
            assert!(
                matches!(full, EcmOutcome::NoFactor { .. })
                    && matches!(final_out, EcmOutcome::NoFactor { .. }),
                "both must be no-factor when neither finds a factor"
            );
        }
        (a, b) => panic!("outcome mismatch full={a:?} resumed={b:?}"),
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
            EcmOutcome::Stage1Factor(_)
            | EcmOutcome::Stage2Factor(_)
            | EcmOutcome::NoFactor { .. } => {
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
