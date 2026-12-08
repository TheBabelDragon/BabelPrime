//! Mid-curve Stage-1 scalar multiplication resume.
use crate::montgomery::{MontCurve, Point};
use crate::util::make_scalar_state;
use crate::{EcmCheckpointState, EcmError, EcmOutcome, EcmStage, RunCtx};
use num_bigint::BigUint;

#[allow(clippy::too_many_arguments)]
pub(crate) fn scalar_mul_resumable(
    curve: &MontCurve<'_>,
    p: &Point,
    k: &BigUint,
    mut r0: Point,
    mut r1: Point,
    mut next_bit: i64,
    ops: &mut u64,
    ctx: &RunCtx<'_>,
    base_state: &EcmCheckpointState,
    curve_index: u32,
    curve_seed: u64,
    a24: &BigUint,
) -> Result<Result<Point, EcmOutcome>, EcmError> {
    let bits = k.bits() as i64;
    if next_bit < 0 {
        return Ok(Ok(r0));
    }
    if next_bit >= bits {
        next_bit = bits - 1;
        r0 = Point::infinity();
        r1 = p.clone();
    }

    while next_bit >= 0 {
        if let Some(out) = ctx.interrupted(*ops, base_state.curves_completed, EcmStage::Stage1) {
            let sm =
                make_scalar_state(ctx.n, curve_index, curve_seed, a24, k, next_bit, &r0, &r1, *ops);
            let mut st = base_state.clone();
            st.scalar_mul = Some(sm);
            st.stage = EcmStage::Stage1;
            let _ = ctx.write_ckpt(&st, *ops);
            return Ok(Err(out));
        }

        let i = next_bit as u64;
        if k.bit(i) {
            r0 = curve.add(&r0, &r1, p, ops);
            r1 = curve.double(&r1, ops);
        } else {
            r1 = curve.add(&r0, &r1, p, ops);
            r0 = curve.double(&r0, ops);
        }
        next_bit -= 1;

        if let Some(cfg) = ctx.checkpoint {
            if *ops > 0 && cfg.interval_ops != 0 && ops.is_multiple_of(cfg.interval_ops) {
                let sm = make_scalar_state(
                    ctx.n,
                    curve_index,
                    curve_seed,
                    a24,
                    k,
                    next_bit,
                    &r0,
                    &r1,
                    *ops,
                );
                let mut st = base_state.clone();
                st.scalar_mul = Some(sm);
                ctx.write_ckpt(&st, *ops)?;
            }
        }
    }
    Ok(Ok(r0))
}
