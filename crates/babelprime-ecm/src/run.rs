//! ECM orchestration entry points.
use babelprime_arithmetic::gcd;
use babelprime_checkpoint::CheckpointConfig;
use num_bigint::BigUint;
use num_traits::{One, Zero};
use std::time::{Duration, Instant};

use crate::montgomery::{MontCurve, Point};
use crate::primes::stage1_exponent;
use crate::resume::scalar_mul_resumable;
use crate::stage2::ecm_stage2;
use crate::util::{derive_sigma, parse_big, parse_point, suyama_curve};
use crate::{
    EcmCheckpointState, EcmError, EcmOutcome, EcmParams, EcmStage, RunCtx, ECM_ALGORITHM_VERSION,
};

#[allow(clippy::too_many_arguments)]
pub fn ecm_run(
    n: &BigUint,
    params: &EcmParams,
    op_budget: u64,
    timeout: Option<Duration>,
    checkpoint: Option<&CheckpointConfig>,
    resume: Option<EcmCheckpointState>,
    ops_base: u64,
    input_canonical: &str,
    config_hash: &str,
) -> Result<EcmOutcome, EcmError> {
    if n <= &BigUint::from(2u32) {
        return Ok(EcmOutcome::InvalidConfig("n must be > 2".into()));
    }
    if let Err(e) = params.validate() {
        return Ok(EcmOutcome::InvalidConfig(e.to_string()));
    }

    let start = Instant::now();
    let mut ops = ops_base;
    let mut state = resume.unwrap_or(EcmCheckpointState {
        b1: params.b1,
        b2: params.b2,
        max_curves: params.max_curves,
        next_curve: 0,
        curves_completed: 0,
        stage: EcmStage::Stage1,
        scalar_mul: None,
        stage2: None,
    });

    if state.b1 != params.b1 || state.max_curves != params.max_curves {
        return Ok(EcmOutcome::InvalidConfig("checkpoint B1/max_curves mismatch".into()));
    }
    if state.b2 != params.b2 {
        return Ok(EcmOutcome::InvalidConfig("checkpoint B2 mismatch".into()));
    }

    let k = stage1_exponent(params.b1);
    ops += params.b1 / 10;

    let ctx = RunCtx {
        n,
        params,
        op_budget,
        start,
        timeout,
        checkpoint,
        input_canonical,
        config_hash,
        cancelled: false,
    };

    while state.next_curve < params.max_curves {
        if let Some(out) = ctx.interrupted(ops, state.curves_completed, state.stage) {
            let _ = ctx.write_ckpt(&state, ops);
            return Ok(out);
        }

        let curve_idx = state.next_curve;
        let curve_seed = params.seed ^ (curve_idx as u64).wrapping_mul(0x9E3779B97F4A7C15);

        if let Some(ref s2) = state.stage2 {
            if s2.curve_index != curve_idx {
                return Ok(EcmOutcome::InvalidConfig(
                    "stage2 curve_index vs next_curve mismatch".into(),
                ));
            }
            let a24 = parse_big(&s2.a24)?;
            let q = parse_point(&s2.q_x, &s2.q_z)?;
            let curve = MontCurve { n, a24: a24.clone() };
            let b2 = params.effective_b2().unwrap_or(0);
            let resume_s2 = state.stage2.take();
            match ecm_stage2(
                &curve, &q, params.b1, b2, &mut ops, &ctx, &state, curve_idx, curve_seed, &a24,
                resume_s2,
            )? {
                Ok(Some(f)) => return Ok(EcmOutcome::Stage2Factor(f)),
                Ok(None) => {
                    state.next_curve += 1;
                    state.curves_completed += 1;
                    state.stage = EcmStage::Stage1;
                    state.stage2 = None;
                    continue;
                }
                Err(outcome) => return Ok(outcome),
            }
        }

        let (a24, p0, r0, r1, next_bit, resume_mid) = if let Some(ref sm) = state.scalar_mul {
            if sm.curve_index != curve_idx {
                return Ok(EcmOutcome::InvalidConfig("scalar_mul curve_index mismatch".into()));
            }
            if sm.curve_seed != curve_seed {
                return Ok(EcmOutcome::InvalidConfig("scalar_mul curve_seed mismatch".into()));
            }
            if sm.modulus != n.to_str_radix(10) {
                return Ok(EcmOutcome::InvalidConfig("scalar_mul modulus mismatch".into()));
            }
            if sm.scalar != k.to_str_radix(10) {
                return Ok(EcmOutcome::InvalidConfig("scalar_mul scalar mismatch".into()));
            }
            if sm.algorithm_version != ECM_ALGORITHM_VERSION {
                return Ok(EcmOutcome::InvalidConfig(
                    "scalar_mul algorithm_version mismatch".into(),
                ));
            }
            if sm.stage != EcmStage::Stage1 {
                return Ok(EcmOutcome::InvalidConfig("scalar_mul stage mismatch".into()));
            }
            let a24 = parse_big(&sm.a24)?;
            let r0 = parse_point(&sm.r0_x, &sm.r0_z)?;
            let r1 = parse_point(&sm.r1_x, &sm.r1_z)?;
            let sigma = derive_sigma(n, curve_seed);
            let (a24_fresh, p0) = match suyama_curve(&sigma, n, &mut ops) {
                Ok(v) => v,
                Err(_) => {
                    state.scalar_mul = None;
                    state.next_curve += 1;
                    state.curves_completed += 1;
                    continue;
                }
            };
            if a24_fresh != a24 {
                return Ok(EcmOutcome::InvalidConfig(
                    "resumed a24 does not match recomputed curve".into(),
                ));
            }
            ops = sm.operations.max(ops);
            (a24, p0, r0, r1, sm.next_bit, true)
        } else {
            let sigma = derive_sigma(n, curve_seed);
            ops += 2;
            let (a24, p0) = match suyama_curve(&sigma, n, &mut ops) {
                Ok(v) => v,
                Err(_) => {
                    let g = gcd(&sigma, n);
                    if g > BigUint::one() && &g < n {
                        return Ok(EcmOutcome::Stage1Factor(g));
                    }
                    state.next_curve += 1;
                    state.curves_completed += 1;
                    continue;
                }
            };
            let bits = k.bits() as i64;
            (
                a24,
                p0.clone(),
                Point::infinity(),
                p0,
                if bits > 0 { bits - 1 } else { -1 },
                false,
            )
        };

        let curve = MontCurve { n, a24: a24.clone() };

        if resume_mid {
            state.scalar_mul = None;
        }

        let q = match scalar_mul_resumable(
            &curve, &p0, &k, r0, r1, next_bit, &mut ops, &ctx, &state, curve_idx, curve_seed, &a24,
        )? {
            Ok(pt) => pt,
            Err(outcome) => return Ok(outcome),
        };

        if let Some(out) = ctx.interrupted(ops, state.curves_completed, EcmStage::Stage1) {
            let _ = ctx.write_ckpt(&state, ops);
            return Ok(out);
        }

        if !q.z.is_zero() {
            let g = gcd(&q.z, n);
            ops += 1;
            if g > BigUint::one() && &g < n {
                return Ok(EcmOutcome::Stage1Factor(g));
            }
        }

        if let Some(b2) = params.effective_b2() {
            state.stage = EcmStage::Stage2;
            match ecm_stage2(
                &curve, &q, params.b1, b2, &mut ops, &ctx, &state, curve_idx, curve_seed, &a24,
                None,
            )? {
                Ok(Some(f)) => return Ok(EcmOutcome::Stage2Factor(f)),
                Ok(None) => {}
                Err(outcome) => return Ok(outcome),
            }
        }

        state.next_curve += 1;
        state.curves_completed += 1;
        state.stage = EcmStage::Stage1;
        state.scalar_mul = None;
        state.stage2 = None;
        ctx.maybe_ckpt(&state, ops)?;
    }

    Ok(EcmOutcome::NoFactor {
        curves_tried: state.curves_completed,
        operations: ops,
        stage_reached: if params.effective_b2().is_some() {
            EcmStage::Stage2
        } else {
            EcmStage::Stage1
        },
    })
}

#[allow(clippy::too_many_arguments)]
pub fn ecm_stage1(
    n: &BigUint,
    params: &EcmParams,
    op_budget: u64,
    timeout: Option<Duration>,
    checkpoint: Option<&CheckpointConfig>,
    resume: Option<EcmCheckpointState>,
    ops_base: u64,
    input_canonical: &str,
    config_hash: &str,
) -> Result<EcmOutcome, EcmError> {
    ecm_run(
        n, params, op_budget, timeout, checkpoint, resume, ops_base, input_canonical, config_hash,
    )
}

pub fn try_ecm_factor(
    n: &BigUint,
    params: &EcmParams,
    op_budget: u64,
    timeout: Option<Duration>,
) -> Result<Option<BigUint>, EcmError> {
    match ecm_run(n, params, op_budget, timeout, None, None, 0, &n.to_str_radix(10), "none")? {
        EcmOutcome::Stage1Factor(f) | EcmOutcome::Stage2Factor(f) => Ok(Some(f)),
        _ => Ok(None),
    }
}
