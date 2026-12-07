//! ECM Stage 2: interruptible prime-by-prime Montgomery ladder.
use crate::montgomery::{MontCurve, Point};
use crate::primes::next_prime_after;
use crate::util::{batch_gcd_check, parse_big};
use crate::{
    EcmCheckpointState, EcmError, EcmOutcome, EcmStage, RunCtx, Stage2CheckpointState,
    ECM_ALGORITHM_VERSION, STAGE2_BATCH_LIMIT,
};
use num_bigint::BigUint;
use num_traits::{One, Zero};

/// Stage 2 with incremental primes, in-ladder interrupts, and checkpoint/resume.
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
    let (mut next_prime, mut acc, mut batch) = if let Some(s2) = resume_s2 {
        if s2.modulus != ctx.n.to_str_radix(10) {
            return Ok(Err(EcmOutcome::InvalidConfig("stage2 modulus mismatch".into())));
        }
        if s2.b1 != b1 || s2.b2 != b2 {
            return Ok(Err(EcmOutcome::InvalidConfig("stage2 B1/B2 mismatch".into())));
        }
        if s2.curve_index != curve_index || s2.curve_seed != curve_seed {
            return Ok(Err(EcmOutcome::InvalidConfig(
                "stage2 curve identity mismatch".into(),
            )));
        }
        if s2.algorithm_version != ECM_ALGORITHM_VERSION {
            return Ok(Err(EcmOutcome::InvalidConfig(
                "stage2 algorithm_version mismatch".into(),
            )));
        }
        if s2.a24 != a24.to_str_radix(10) {
            return Ok(Err(EcmOutcome::InvalidConfig("stage2 a24 mismatch".into())));
        }
        let acc = parse_big(&s2.acc)?;
        let mut batch = Vec::with_capacity(s2.batch_z.len());
        for z in &s2.batch_z {
            batch.push(parse_big(z)?);
        }
        *ops = s2.operations.max(*ops);
        (s2.next_prime, acc, batch)
    } else {
        (next_prime_after(b1), BigUint::one(), Vec::new())
    };

    while next_prime <= b2 {
        if let Some(out) = ctx.interrupted(*ops, base_state.curves_completed, EcmStage::Stage2) {
            let s2 = Stage2CheckpointState {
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
                operations: *ops,
                algorithm_version: ECM_ALGORITHM_VERSION.into(),
                checkpoint_schema: babelprime_checkpoint::CHECKPOINT_SCHEMA_VERSION.into(),
            };
            let mut st = base_state.clone();
            st.stage = EcmStage::Stage2;
            st.stage2 = Some(s2);
            st.scalar_mul = None;
            let _ = ctx.write_ckpt(&st, *ops);
            return Ok(Err(out));
        }

        let check =
            |ops_now: u64| ctx.interrupted(ops_now, base_state.curves_completed, EcmStage::Stage2);

        let r = match curve.scalar_mul_interruptible(q, &BigUint::from(next_prime), ops, &check) {
            Ok(pt) => pt,
            Err(out) => {
                let s2 = Stage2CheckpointState {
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
                    operations: *ops,
                    algorithm_version: ECM_ALGORITHM_VERSION.into(),
                    checkpoint_schema: babelprime_checkpoint::CHECKPOINT_SCHEMA_VERSION.into(),
                };
                let mut st = base_state.clone();
                st.stage = EcmStage::Stage2;
                st.stage2 = Some(s2);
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
                let s2 = Stage2CheckpointState {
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
                    operations: *ops,
                    algorithm_version: ECM_ALGORITHM_VERSION.into(),
                    checkpoint_schema: babelprime_checkpoint::CHECKPOINT_SCHEMA_VERSION.into(),
                };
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
