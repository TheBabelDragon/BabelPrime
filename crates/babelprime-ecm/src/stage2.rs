//! ECM Stage 2: interruptible prime-by-prime Montgomery ladder.
use crate::montgomery::{MontCurve, Point};
use crate::primes::next_prime_after;
use crate::util::{batch_gcd_check, parse_big, parse_point};
use crate::{
    EcmCheckpointState, EcmError, EcmOutcome, EcmStage, RunCtx, Stage2CheckpointState,
    ECM_ALGORITHM_VERSION, STAGE2_BATCH_LIMIT,
};
use num_bigint::BigUint;
use num_traits::{One, Zero};

#[allow(clippy::too_many_arguments)]
fn make_s2_state(
    ctx: &RunCtx<'_>,
    curve_index: u32,
    curve_seed: u64,
    a24: &BigUint,
    q: &Point,
    next_prime: u64,
    b1: u64,
    b2: u64,
    acc: &BigUint,
    batch: &[BigUint],
    ops: u64,
    ladder: Option<(i64, &Point, &Point)>,
) -> Stage2CheckpointState {
    let (ladder_next_bit, ladder_r0_x, ladder_r0_z, ladder_r1_x, ladder_r1_z) =
        if let Some((nb, r0, r1)) = ladder {
            (
                Some(nb),
                Some(r0.x.to_str_radix(10)),
                Some(r0.z.to_str_radix(10)),
                Some(r1.x.to_str_radix(10)),
                Some(r1.z.to_str_radix(10)),
            )
        } else {
            (None, None, None, None, None)
        };
    Stage2CheckpointState {
        modulus: ctx.n.to_str_radix(10),
        curve_index,
        curve_seed,
        a24: a24.to_str_radix(10),
        q_x: q.x.to_str_radix(10),
        q_z: q.z.to_str_radix(10),
        next_prime,
        b1,
        b2,
        acc: acc.to_str_radix(10),
        batch_z: batch.iter().map(|z| z.to_str_radix(10)).collect(),
        operations: ops,
        algorithm_version: ECM_ALGORITHM_VERSION.into(),
        checkpoint_schema: babelprime_checkpoint::CHECKPOINT_SCHEMA_VERSION.into(),
        ladder_next_bit,
        ladder_r0_x,
        ladder_r0_z,
        ladder_r1_x,
        ladder_r1_z,
    }
}

fn validate_s2(
    s2: &Stage2CheckpointState,
    ctx: &RunCtx<'_>,
    b1: u64,
    b2: u64,
    curve_index: u32,
    curve_seed: u64,
    a24: &BigUint,
) -> Result<(), EcmOutcome> {
    if s2.modulus != ctx.n.to_str_radix(10) {
        return Err(EcmOutcome::InvalidConfig("stage2 modulus mismatch".into()));
    }
    if s2.b1 != b1 || s2.b2 != b2 {
        return Err(EcmOutcome::InvalidConfig("stage2 B1/B2 mismatch".into()));
    }
    if s2.curve_index != curve_index || s2.curve_seed != curve_seed {
        return Err(EcmOutcome::InvalidConfig("stage2 curve identity mismatch".into()));
    }
    if s2.algorithm_version != ECM_ALGORITHM_VERSION {
        return Err(EcmOutcome::InvalidConfig("stage2 algorithm_version mismatch".into()));
    }
    if s2.a24 != a24.to_str_radix(10) {
        return Err(EcmOutcome::InvalidConfig("stage2 a24 mismatch".into()));
    }
    if s2.next_prime <= b1 {
        return Err(EcmOutcome::InvalidConfig("stage2 next_prime out of range".into()));
    }
    Ok(())
}

/// Stage 2 with incremental primes, mid-prime ladder resume, batched GCD.
#[allow(clippy::too_many_arguments)]
pub(crate) fn ecm_stage2(
    curve: &MontCurve<'_>,
    q: &Point,
    b1: u64,
    b2: u64,
    ops: &mut u64,
    ctx: &RunCtx<'_>,
    base_state: &EcmCheckpointState,
    curve_index: u32,
    curve_seed: u64,
    a24: &BigUint,
    resume_s2: Option<Stage2CheckpointState>,
) -> Result<Result<Option<BigUint>, EcmOutcome>, EcmError> {
    let (mut next_prime, mut acc, mut batch, mut ladder_resume) = if let Some(s2) = resume_s2 {
        if let Err(e) = validate_s2(&s2, ctx, b1, b2, curve_index, curve_seed, a24) {
            return Ok(Err(e));
        }
        let acc = parse_big(&s2.acc)?;
        let mut batch = Vec::with_capacity(s2.batch_z.len());
        for z in &s2.batch_z {
            batch.push(parse_big(z)?);
        }
        *ops = s2.operations.max(*ops);
        let ladder = match (
            s2.ladder_next_bit,
            s2.ladder_r0_x.as_ref(),
            s2.ladder_r0_z.as_ref(),
            s2.ladder_r1_x.as_ref(),
            s2.ladder_r1_z.as_ref(),
        ) {
            (Some(nb), Some(x0), Some(z0), Some(x1), Some(z1)) => {
                let r0 = parse_point(x0, z0)?;
                let r1 = parse_point(x1, z1)?;
                Some((nb, r0, r1))
            }
            (None, None, None, None, None) => None,
            _ => {
                return Ok(Err(EcmOutcome::InvalidConfig(
                    "stage2 incomplete ladder state".into(),
                )));
            }
        };
        (s2.next_prime, acc, batch, ladder)
    } else {
        (next_prime_after(b1), BigUint::one(), Vec::new(), None)
    };

    while next_prime <= b2 {
        if ladder_resume.is_none() {
            if let Some(out) = ctx.interrupted(*ops, base_state.curves_completed, EcmStage::Stage2) {
                let s2 = make_s2_state(
                    ctx, curve_index, curve_seed, a24, q, next_prime, b1, b2, &acc, &batch, *ops,
                    None,
                );
                let mut st = base_state.clone();
                st.stage = EcmStage::Stage2;
                st.stage2 = Some(s2);
                st.scalar_mul = None;
                let _ = ctx.write_ckpt(&st, *ops);
                return Ok(Err(out));
            }
        }

        let check =
            |ops_now: u64| ctx.interrupted(ops_now, base_state.curves_completed, EcmStage::Stage2);

        let resume_arg = ladder_resume.take();
        let r = match curve.scalar_mul_interruptible(
            q,
            &BigUint::from(next_prime),
            ops,
            &check,
            resume_arg,
        ) {
            Ok(pt) => pt,
            Err((out, next_bit, r0, r1)) => {
                let s2 = make_s2_state(
                    ctx,
                    curve_index,
                    curve_seed,
                    a24,
                    q,
                    next_prime,
                    b1,
                    b2,
                    &acc,
                    &batch,
                    *ops,
                    Some((next_bit, &r0, &r1)),
                );
                let mut st = base_state.clone();
                st.stage = EcmStage::Stage2;
                st.stage2 = Some(s2);
                st.scalar_mul = None;
                let _ = ctx.write_ckpt(&st, *ops);
                return Ok(Err(out));
            }
        };

        if !r.z.is_zero() {
            acc = (&acc * &r.z) % ctx.n;
            batch.push(r.z.clone());
            *ops += 1;
        }

        if batch.len() >= STAGE2_BATCH_LIMIT {
            if let Some(f) = batch_gcd_check(&acc, &batch, ctx.n, ops) {
                return Ok(Ok(Some(f)));
            }
            acc = BigUint::one();
            batch.clear();
        }

        let completed = next_prime;
        next_prime = next_prime_after(completed);

        if let Some(cfg) = ctx.checkpoint {
            if *ops > 0 && cfg.interval_ops != 0 && ops.is_multiple_of(cfg.interval_ops) {
                let s2 = make_s2_state(
                    ctx, curve_index, curve_seed, a24, q, next_prime, b1, b2, &acc, &batch, *ops,
                    None,
                );
                let mut st = base_state.clone();
                st.stage = EcmStage::Stage2;
                st.stage2 = Some(s2);
                ctx.write_ckpt(&st, *ops)?;
            }
        }
    }

    if !batch.is_empty() {
        if let Some(f) = batch_gcd_check(&acc, &batch, ctx.n, ops) {
            return Ok(Ok(Some(f)));
        }
    }
    Ok(Ok(None))
}
