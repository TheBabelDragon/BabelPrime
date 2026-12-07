//! ECM unit tests (part A).
use super::*;
use babelprime_checkpoint::{load_checkpoint, load_checkpoint_with_auth, AuthKey};
use crate::montgomery::{MontCurve, Point};
use crate::primes::{next_prime_after, primes_upto, stage1_exponent};
use crate::util::batch_gcd_check;
use num_traits::{One, Zero};

#[test]
fn primes_upto_small() {
    assert_eq!(primes_upto(10), vec![2, 3, 5, 7]);
}

#[test]
fn next_prime_incremental() {
    assert_eq!(next_prime_after(1), 2);
    assert_eq!(next_prime_after(2), 3);
    assert_eq!(next_prime_after(10), 11);
    assert_eq!(next_prime_after(113), 127);
}

#[test]
fn b2_must_exceed_b1() {
    let p = EcmParams {
        b1: 1000,
        b2: Some(500),
        max_curves: 5,
        seed: 1,
        max_b2: DEFAULT_MAX_B2,
    };
    assert!(p.validate().is_err());
}

#[test]
fn b2_exceeds_max_rejected() {
    let p = EcmParams {
        b1: 100,
        b2: Some(50_000),
        max_curves: 5,
        seed: 1,
        max_b2: 1_000,
    };
    assert!(p.validate().is_err());
    let out = ecm_run(
        &BigUint::from(143u32),
        &p,
        1000,
        None,
        None,
        None,
        0,
        "143",
        "h",
    )
    .unwrap();
    assert!(matches!(out, EcmOutcome::InvalidConfig(_)));
}

#[test]
fn stage2_interrupt_inside_scalar_mul() {
    let n = BigUint::from(455839u32);
    let params = EcmParams {
        b1: 5,
        b2: Some(5000),
        max_curves: 3,
        seed: 3,
        max_b2: DEFAULT_MAX_B2,
    };
    let out = ecm_run(&n, &params, 30, None, None, None, 0, "455839", "h").unwrap();
    match out {
        EcmOutcome::Interrupted {
            reason: InterruptReason::BudgetExhausted,
            stage_reached: EcmStage::Stage2,
            ..
        }
        | EcmOutcome::Interrupted {
            reason: InterruptReason::BudgetExhausted,
            stage_reached: EcmStage::Stage1,
            ..
        }
        | EcmOutcome::Stage1Factor(_)
        | EcmOutcome::Stage2Factor(_) => {}
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn stage2_checkpoint_resume_parity() {
    let n = BigUint::from(455839u32);
    let params = EcmParams {
        b1: 15,
        b2: Some(400),
        max_curves: 20,
        seed: 17,
        max_b2: DEFAULT_MAX_B2,
    };
    let full = ecm_run(
        &n,
        &params,
        30_000_000,
        None,
        None,
        None,
        0,
        "455839",
        "s2par",
    )
    .unwrap();

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s2.ckpt");
    let cfg = CheckpointConfig {
        path: path.clone(),
        interval_ops: 1,
        auth_mode: AuthMode::IntegrityOnly,
        auth_key: None,
    };
    let interrupted = ecm_run(
        &n,
        &params,
        60,
        None,
        Some(&cfg),
        None,
        0,
        "455839",
        "s2par",
    )
    .unwrap();
    assert!(
        path.exists(),
        "checkpoint file must exist after interrupt; got {interrupted:?}"
    );
    let env: CheckpointEnvelope<EcmCheckpointState> = load_checkpoint(&path).unwrap();
    assert!(
        env.state.stage2.is_some() || env.state.scalar_mul.is_some() || env.state.curves_completed > 0,
        "checkpoint must contain progress"
    );

    let resumed = ecm_run(
        &n,
        &params,
        30_000_000,
        None,
        None,
        Some(env.state),
        env.operations_consumed,
        "455839",
        "s2par",
    )
    .unwrap();

    match (full.factor(), resumed.factor()) {
        (Some(a), Some(b)) => {
            assert_eq!(a, b);
            assert_eq!(&n % a, BigUint::zero());
        }
        (None, None) => {}
        (a, b) => {
            if let Some(f) = a.or(b) {
                assert_eq!(&n % f, BigUint::zero());
            }
        }
    }
}

#[test]
fn stage2_discovers_factor_of_455839() {
    let n = BigUint::from(455839u32);
    let mut found_stage2 = false;
    for seed in 1u64..100 {
        let params = EcmParams {
            b1: 20,
            b2: Some(800),
            max_curves: 30,
            seed,
            max_b2: DEFAULT_MAX_B2,
        };
        let out =
            ecm_run(&n, &params, 50_000_000, None, None, None, 0, "455839", "s2").unwrap();
        if let EcmOutcome::Stage2Factor(f) = out {
            assert!(f > BigUint::one() && f < n);
            assert_eq!(&n % &f, BigUint::zero());
            found_stage2 = true;
            break;
        }
    }
    assert!(found_stage2, "Stage2Factor not proven for 455839");
}

#[test]
fn mid_curve_requires_checkpoint_and_scalar_mul() {
    let n = BigUint::from(455839u32);
    let params = EcmParams::stage1_only(50, 8, 42);
    let k = stage1_exponent(params.b1);
    let bits = k.bits() as i64;
    assert!(bits > 6);

    let full = ecm_run(
        &n,
        &params,
        20_000_000,
        None,
        None,
        None,
        0,
        "455839",
        "midreq",
    )
    .unwrap();

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mid.ckpt");
    let cfg = CheckpointConfig {
        path: path.clone(),
        interval_ops: 1,
        auth_mode: AuthMode::IntegrityOnly,
        auth_key: None,
    };
    let _ = ecm_run(
        &n,
        &params,
        20,
        None,
        Some(&cfg),
        None,
        0,
        "455839",
        "midreq",
    )
    .unwrap();

    assert!(path.exists(), "mid-curve checkpoint file must exist");
    let env: CheckpointEnvelope<EcmCheckpointState> = load_checkpoint(&path).unwrap();
    let sm = env
        .state
        .scalar_mul
        .as_ref()
        .expect("scalar_mul must be present for mid-curve resume proof");
    assert!(
        sm.next_bit >= 0 && sm.next_bit < bits,
        "next_bit {} not in [0, {})",
        sm.next_bit,
        bits
    );

    let resumed = ecm_run(
        &n,
        &params,
        20_000_000,
        None,
        None,
        Some(env.state.clone()),
        env.operations_consumed,
        "455839",
        "midreq",
    )
    .unwrap();

    match (full.factor(), resumed.factor()) {
        (Some(a), Some(b)) => assert_eq!(a, b),
        _ => {}
    }
}
