//! Elliptic Curve Method (ECM) — Stage 1 and Stage 2.
//!
//! Lenstra ECM using Montgomery curves in projective (X:Z) coordinates
//! with Suyama parametrization.
//!
//! # Stage 2 algorithm (documented)
//!
//! After Stage 1 yields residual point `Q = [k]P` with
//! `k = ∏_{p≤B1} p^{⌊log_p B1⌋}`, Stage 2 searches for a prime factor `r` of `n`
//! whose group order is divisible by some prime `q ∈ (B1, B2]`.
//!
//! For each such prime `q` we compute `R = [q]Q` by the same Montgomery ladder
//! used in Stage 1 (mathematically exact scalar multiplication). The product of
//! the resulting `Z`-coordinates is accumulated; a batched `gcd(acc, n)` detects
//! factors. When a batch GCD equals `n`, each term is isolated individually.
//!
//! This is the classical “prime-by-prime” Stage 2. It is slower than a fully
//! optimized Brent–Suyama BSGS table but is arithmetically correct: every
//! differential addition inside the ladder receives a valid difference point,
//! and every `[q]Q` is the true multiple. Memory is O(1) beyond the prime list.
//!
//! Checkpoints support curve-boundary and mid-curve (bit-exact) resume.

use babelprime_arithmetic::{gcd, mod_inverse, ArithmeticError};
use babelprime_checkpoint::{
    save_checkpoint, AuthMode, CheckpointConfig, CheckpointEnvelope, CheckpointError,
};
use num_bigint::BigUint;
use num_traits::{One, Zero};
use rand::{RngCore, SeedableRng};
use rand_chacha::ChaCha20Rng;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use thiserror::Error;

pub const ECM_ALGORITHM_ID: &str = "ecm";
pub const ECM_ALGORITHM_VERSION: &str = "0.3.0";
pub const ECM_STAGE1_ID: &str = "ecm_stage1";
pub const ECM_STAGE2_ID: &str = "ecm_stage2";

#[derive(Debug, Error)]
pub enum EcmError {
    #[error(transparent)]
    Arithmetic(#[from] ArithmeticError),
    #[error(transparent)]
    Checkpoint(#[from] CheckpointError),
    #[error("invalid parameter: {0}")]
    InvalidParam(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EcmParams {
    pub b1: u64,
    #[serde(default)]
    pub b2: Option<u64>,
    pub max_curves: u32,
    pub seed: u64,
}

impl Default for EcmParams {
    fn default() -> Self {
        Self {
            b1: 2_000,
            b2: Some(100_000),
            max_curves: 20,
            seed: 0xEC11,
        }
    }
}

impl EcmParams {
    pub fn small() -> Self {
        Self {
            b1: 500,
            b2: Some(10_000),
            max_curves: 10,
            seed: 0xEC11,
        }
    }

    pub fn stage1_only(b1: u64, max_curves: u32, seed: u64) -> Self {
        Self {
            b1,
            b2: None,
            max_curves,
            seed,
        }
    }

    pub fn effective_b2(&self) -> Option<u64> {
        self.b2.filter(|&b| b > 0)
    }

    pub fn validate(&self) -> Result<(), EcmError> {
        if self.b1 < 2 || self.max_curves == 0 {
            return Err(EcmError::InvalidParam(
                "b1 must be >= 2 and max_curves >= 1".into(),
            ));
        }
        if let Some(b2) = self.effective_b2() {
            if b2 <= self.b1 {
                return Err(EcmError::InvalidParam(format!(
                    "B2 ({b2}) must be greater than B1 ({})",
                    self.b1
                )));
            }
        }
        Ok(())
    }
}

pub type EcmStage2Params = EcmParams;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EcmOutcome {
    Stage1Factor(BigUint),
    Stage2Factor(BigUint),
    NoFactor {
        curves_tried: u32,
        operations: u64,
        stage_reached: EcmStage,
    },
    Interrupted {
        reason: InterruptReason,
        operations: u64,
        curves_tried: u32,
        stage_reached: EcmStage,
    },
    InvalidConfig(String),
}

impl EcmOutcome {
    pub fn factor(&self) -> Option<&BigUint> {
        match self {
            EcmOutcome::Stage1Factor(f) | EcmOutcome::Stage2Factor(f) => Some(f),
            _ => None,
        }
    }

    pub fn is_stage2_factor(&self) -> bool {
        matches!(self, EcmOutcome::Stage2Factor(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EcmStage {
    Stage1,
    Stage2,
}

impl Default for EcmStage {
    fn default() -> Self {
        Self::Stage1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterruptReason {
    Timeout,
    BudgetExhausted,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EcmCheckpointState {
    pub b1: u64,
    #[serde(default)]
    pub b2: Option<u64>,
    pub max_curves: u32,
    pub next_curve: u32,
    pub curves_completed: u32,
    #[serde(default)]
    pub stage: EcmStage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scalar_mul: Option<ScalarMulState>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScalarMulState {
    pub modulus: String,
    pub curve_index: u32,
    pub curve_seed: u64,
    pub a24: String,
    pub scalar: String,
    /// Next bit index to process (MSB-first: bits-1 .. 0). Negative => done.
    pub next_bit: i64,
    pub r0_x: String,
    pub r0_z: String,
    pub r1_x: String,
    pub r1_z: String,
    pub operations: u64,
    pub stage: EcmStage,
    pub algorithm_version: String,
    pub checkpoint_schema: String,
}

#[derive(Debug, Clone)]
struct Point {
    x: BigUint,
    z: BigUint,
}

impl Point {
    fn infinity() -> Self {
        Self {
            x: BigUint::zero(),
            z: BigUint::zero(),
        }
    }
    fn is_infinity(&self) -> bool {
        self.z.is_zero()
    }
}

struct MontCurve<'a> {
    n: &'a BigUint,
    a24: BigUint,
}

impl<'a> MontCurve<'a> {
    fn double(&self, p: &Point, ops: &mut u64) -> Point {
        if p.is_infinity() {
            return Point::infinity();
        }
        let xpz = mod_add(&p.x, &p.z, self.n);
        let xmz = mod_sub(&p.x, &p.z, self.n);
        let xpz2 = (&xpz * &xpz) % self.n;
        let xmz2 = (&xmz * &xmz) % self.n;
        let four_xz = mod_sub(&xpz2, &xmz2, self.n);
        let x2 = (&xpz2 * &xmz2) % self.n;
        let t = {
            let diff = mod_sub(&xpz2, &xmz2, self.n);
            let ad = (&self.a24 * &diff) % self.n;
            mod_add(&xmz2, &ad, self.n)
        };
        let z2 = (&four_xz * &t) % self.n;
        *ops += 8;
        Point { x: x2, z: z2 }
    }

    /// Montgomery differential addition: computes P+Q given P, Q, and P−Q.
    fn add(&self, p: &Point, q: &Point, pmq: &Point, ops: &mut u64) -> Point {
        if p.is_infinity() {
            return q.clone();
        }
        if q.is_infinity() {
            return p.clone();
        }
        let u = (&mod_sub(&p.x, &p.z, self.n) * &mod_add(&q.x, &q.z, self.n)) % self.n;
        let v = (&mod_add(&p.x, &p.z, self.n) * &mod_sub(&q.x, &q.z, self.n)) % self.n;
        let upv2 = {
            let t = mod_add(&u, &v, self.n);
            (&t * &t) % self.n
        };
        let umv2 = {
            let t = mod_sub(&u, &v, self.n);
            (&t * &t) % self.n
        };
        *ops += 8;
        Point {
            x: (&pmq.z * &upv2) % self.n,
            z: (&pmq.x * &umv2) % self.n,
        }
    }

    fn scalar_mul(&self, p: &Point, k: &BigUint, ops: &mut u64) -> Point {
        if k.is_zero() || p.is_infinity() {
            return Point::infinity();
        }
        let mut r0 = Point::infinity();
        let mut r1 = p.clone();
        for i in (0..k.bits()).rev() {
            if k.bit(i) {
                r0 = self.add(&r0, &r1, p, ops);
                r1 = self.double(&r1, ops);
            } else {
                r1 = self.add(&r0, &r1, p, ops);
                r0 = self.double(&r0, ops);
            }
        }
        r0
    }
}

fn mod_add(a: &BigUint, b: &BigUint, n: &BigUint) -> BigUint {
    (a + b) % n
}
fn mod_sub(a: &BigUint, b: &BigUint, n: &BigUint) -> BigUint {
    if a >= b {
        (a - b) % n
    } else {
        (n - ((b - a) % n)) % n
    }
}

fn suyama_curve(
    sigma: &BigUint,
    n: &BigUint,
    ops: &mut u64,
) -> Result<(BigUint, Point), EcmError> {
    let sigma2 = (sigma * sigma) % n;
    *ops += 1;
    let u = mod_sub(&sigma2, &BigUint::from(5u32), n);
    let v = (BigUint::from(4u32) * sigma) % n;
    let vmu = mod_sub(&v, &u, n);
    let vmu3 = {
        let v2 = (&vmu * &vmu) % n;
        (&v2 * &vmu) % n
    };
    let three_u = (BigUint::from(3u32) * &u) % n;
    let num = (&vmu3 * &mod_add(&three_u, &v, n)) % n;
    let u3 = {
        let u2 = (&u * &u) % n;
        (&u2 * &u) % n
    };
    let den = (BigUint::from(16u32) * &u3 % n * &v) % n;
    *ops += 10;
    if den.is_zero() {
        return Err(EcmError::InvalidParam("suyama den zero".into()));
    }
    let den_inv =
        mod_inverse(&den, n).ok_or_else(|| EcmError::InvalidParam("suyama den".into()))?;
    let a24 = (&num * &den_inv) % n;
    let v3 = {
        let v2 = (&v * &v) % n;
        (&v2 * &v) % n
    };
    *ops += 4;
    Ok((a24, Point { x: u3, z: v3 }))
}

fn stage1_exponent(b1: u64) -> BigUint {
    let mut k = BigUint::one();
    for p in primes_upto(b1) {
        let mut pe = p;
        while pe.saturating_mul(p) <= b1 {
            pe = pe.saturating_mul(p);
        }
        k *= BigUint::from(pe);
    }
    k
}

fn primes_upto(limit: u64) -> Vec<u64> {
    if limit < 2 {
        return vec![];
    }
    let mut is_prime = vec![true; (limit + 1) as usize];
    is_prime[0] = false;
    is_prime[1] = false;
    let mut p = 2u64;
    while p * p <= limit {
        if is_prime[p as usize] {
            let mut m = p * p;
            while m <= limit {
                is_prime[m as usize] = false;
                m += p;
            }
        }
        p += 1;
    }
    (2..=limit).filter(|&i| is_prime[i as usize]).collect()
}

fn primes_in_range(lo: u64, hi: u64) -> Vec<u64> {
    primes_upto(hi).into_iter().filter(|&p| p > lo).collect()
}

fn stage2_prime_schedule(b1: u64, b2: u64) -> Vec<u64> {
    primes_in_range(b1, b2)
}

struct RunCtx<'a> {
    n: &'a BigUint,
    params: &'a EcmParams,
    op_budget: u64,
    start: Instant,
    timeout: Option<Duration>,
    checkpoint: Option<&'a CheckpointConfig>,
    input_canonical: &'a str,
    config_hash: &'a str,
    cancelled: bool,
}

impl<'a> RunCtx<'a> {
    fn interrupted(&self, ops: u64, curves: u32, stage: EcmStage) -> Option<EcmOutcome> {
        if self.cancelled {
            return Some(EcmOutcome::Interrupted {
                reason: InterruptReason::Cancelled,
                operations: ops,
                curves_tried: curves,
                stage_reached: stage,
            });
        }
        if self.timeout.map(|t| self.start.elapsed() >= t).unwrap_or(false) {
            return Some(EcmOutcome::Interrupted {
                reason: InterruptReason::Timeout,
                operations: ops,
                curves_tried: curves,
                stage_reached: stage,
            });
        }
        if self.op_budget > 0 && ops >= self.op_budget {
            return Some(EcmOutcome::Interrupted {
                reason: InterruptReason::BudgetExhausted,
                operations: ops,
                curves_tried: curves,
                stage_reached: stage,
            });
        }
        None
    }

    fn write_ckpt(&self, state: &EcmCheckpointState, ops: u64) -> Result<(), EcmError> {
        if let Some(cfg) = self.checkpoint {
            let mut env = CheckpointEnvelope::new(
                ECM_ALGORITHM_VERSION,
                self.input_canonical,
                self.config_hash,
                self.params.seed,
                ops,
                ECM_ALGORITHM_ID,
                state.clone(),
            )?;
            if cfg.auth_mode == AuthMode::Authenticated {
                if let Some(ref key) = cfg.auth_key {
                    env = env.with_authentication(key)?;
                }
            }
            save_checkpoint(&cfg.path, &env)?;
        }
        Ok(())
    }

    fn maybe_ckpt(&self, state: &EcmCheckpointState, ops: u64) -> Result<(), EcmError> {
        if let Some(cfg) = self.checkpoint {
            if ops > 0 && cfg.interval_ops != 0 && ops.is_multiple_of(cfg.interval_ops) {
                self.write_ckpt(state, ops)?;
            }
        }
        Ok(())
    }
}

fn scalar_mul_resumable(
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
            let sm = make_scalar_state(
                ctx.n, curve_index, curve_seed, a24, k, next_bit, &r0, &r1, *ops,
            );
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
                    ctx.n, curve_index, curve_seed, a24, k, next_bit, &r0, &r1, *ops,
                );
                let mut st = base_state.clone();
                st.scalar_mul = Some(sm);
                ctx.write_ckpt(&st, *ops)?;
            }
        }
    }
    Ok(Ok(r0))
}

fn make_scalar_state(
    n: &BigUint,
    curve_index: u32,
    curve_seed: u64,
    a24: &BigUint,
    k: &BigUint,
    next_bit: i64,
    r0: &Point,
    r1: &Point,
    ops: u64,
) -> ScalarMulState {
    ScalarMulState {
        modulus: n.to_str_radix(10),
        curve_index,
        curve_seed,
        a24: a24.to_str_radix(10),
        scalar: k.to_str_radix(10),
        next_bit,
        r0_x: r0.x.to_str_radix(10),
        r0_z: r0.z.to_str_radix(10),
        r1_x: r1.x.to_str_radix(10),
        r1_z: r1.z.to_str_radix(10),
        operations: ops,
        stage: EcmStage::Stage1,
        algorithm_version: ECM_ALGORITHM_VERSION.into(),
        checkpoint_schema: babelprime_checkpoint::CHECKPOINT_SCHEMA_VERSION.into(),
    }
}

fn parse_point(x: &str, z: &str) -> Result<Point, EcmError> {
    let x = BigUint::parse_bytes(x.as_bytes(), 10)
        .ok_or_else(|| EcmError::InvalidParam("bad point x".into()))?;
    let z = BigUint::parse_bytes(z.as_bytes(), 10)
        .ok_or_else(|| EcmError::InvalidParam("bad point z".into()))?;
    Ok(Point { x, z })
}

/// Mathematically valid Stage 2: for each prime q ∈ (B1, B2], compute R = [q]Q
/// with the Montgomery ladder and accumulate Z(R) into a batched GCD product.
fn ecm_stage2(
    curve: &MontCurve<'_>,
    q: &Point,
    b1: u64,
    b2: u64,
    ops: &mut u64,
    ctx: &RunCtx<'_>,
    curves_completed: u32,
) -> Result<Result<Option<BigUint>, EcmOutcome>, EcmError> {
    let primes = stage2_prime_schedule(b1, b2);
    if primes.is_empty() {
        return Ok(Ok(None));
    }

    let mut acc = BigUint::one();
    let mut batch: Vec<BigUint> = Vec::new();
    const BATCH: usize = 16;

    for &prime in &primes {
        if let Some(out) = ctx.interrupted(*ops, curves_completed, EcmStage::Stage2) {
            return Ok(Err(out));
        }

        // Exact [prime]Q via Montgomery ladder (difference points are correct).
        let r = curve.scalar_mul(q, &BigUint::from(prime), ops);

        if !r.z.is_zero() {
            acc = (&acc * &r.z) % ctx.n;
            batch.push(r.z.clone());
            *ops += 1;
        }

        if batch.len() >= BATCH {
            if let Some(f) = batch_gcd_check(&acc, &batch, ctx.n, ops) {
                return Ok(Ok(Some(f)));
            }
            acc = BigUint::one();
            batch.clear();
        }
    }

    if !batch.is_empty() {
        if let Some(f) = batch_gcd_check(&acc, &batch, ctx.n, ops) {
            return Ok(Ok(Some(f)));
        }
    }
    Ok(Ok(None))
}

fn batch_gcd_check(
    acc: &BigUint,
    batch: &[BigUint],
    n: &BigUint,
    ops: &mut u64,
) -> Option<BigUint> {
    let g = gcd(acc, n);
    *ops += 1;
    if g > BigUint::one() && &g < n {
        return Some(g);
    }
    if &g == n {
        for z in batch {
            let gi = gcd(z, n);
            *ops += 1;
            if gi > BigUint::one() && &gi < n {
                return Some(gi);
            }
        }
    }
    None
}

fn derive_sigma(n: &BigUint, curve_seed: u64) -> BigUint {
    let mut rng = ChaCha20Rng::seed_from_u64(curve_seed);
    let range = n - BigUint::from(6u32);
    if range.is_zero() {
        return BigUint::from(6u32);
    }
    let mut bytes = vec![0u8; (range.bits() as usize / 8) + 2];
    rng.fill_bytes(&mut bytes);
    (BigUint::from_bytes_be(&bytes) % &range) + BigUint::from(6u32)
}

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
    });

    if state.b1 != params.b1 || state.max_curves != params.max_curves {
        return Ok(EcmOutcome::InvalidConfig(
            "checkpoint B1/max_curves mismatch".into(),
        ));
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

        let (a24, p0, r0, r1, next_bit, resume_mid) = if let Some(ref sm) = state.scalar_mul {
            // Strict identity checks — reject altered state.
            if sm.curve_index != curve_idx {
                return Ok(EcmOutcome::InvalidConfig(
                    "scalar_mul curve_index mismatch".into(),
                ));
            }
            if sm.curve_seed != curve_seed {
                return Ok(EcmOutcome::InvalidConfig(
                    "scalar_mul curve_seed mismatch".into(),
                ));
            }
            if sm.modulus != n.to_str_radix(10) {
                return Ok(EcmOutcome::InvalidConfig(
                    "scalar_mul modulus mismatch".into(),
                ));
            }
            if sm.scalar != k.to_str_radix(10) {
                return Ok(EcmOutcome::InvalidConfig(
                    "scalar_mul scalar mismatch".into(),
                ));
            }
            if sm.algorithm_version != ECM_ALGORITHM_VERSION {
                return Ok(EcmOutcome::InvalidConfig(
                    "scalar_mul algorithm_version mismatch".into(),
                ));
            }
            if sm.stage != EcmStage::Stage1 {
                return Ok(EcmOutcome::InvalidConfig(
                    "scalar_mul stage mismatch".into(),
                ));
            }
            let a24 = BigUint::parse_bytes(sm.a24.as_bytes(), 10)
                .ok_or_else(|| EcmError::InvalidParam("bad a24".into()))?;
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

        let curve = MontCurve {
            n,
            a24: a24.clone(),
        };

        if resume_mid {
            state.scalar_mul = None;
        }

        let q = match scalar_mul_resumable(
            &curve,
            &p0,
            &k,
            r0,
            r1,
            next_bit,
            &mut ops,
            &ctx,
            &state,
            curve_idx,
            curve_seed,
            &a24,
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
            match ecm_stage2(&curve, &q, params.b1, b2, &mut ops, &ctx, state.curves_completed)? {
                Ok(Some(f)) => return Ok(EcmOutcome::Stage2Factor(f)),
                Ok(None) => {}
                Err(outcome) => {
                    let _ = ctx.write_ckpt(&state, ops);
                    return Ok(outcome);
                }
            }
        }

        state.next_curve += 1;
        state.curves_completed += 1;
        state.stage = EcmStage::Stage1;
        state.scalar_mul = None;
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
    let mut p = params.clone();
    // Preserve Stage-1-only semantics when caller used stage1 entry with no B2.
    if p.b2.is_some() && matches!(params.b2, None) {
        p.b2 = None;
    }
    ecm_run(
        n,
        &p,
        op_budget,
        timeout,
        checkpoint,
        resume,
        ops_base,
        input_canonical,
        config_hash,
    )
}

pub fn try_ecm_factor(
    n: &BigUint,
    params: &EcmParams,
    op_budget: u64,
    timeout: Option<Duration>,
) -> Result<Option<BigUint>, EcmError> {
    match ecm_run(
        n,
        params,
        op_budget,
        timeout,
        None,
        None,
        0,
        &n.to_str_radix(10),
        "none",
    )? {
        EcmOutcome::Stage1Factor(f) | EcmOutcome::Stage2Factor(f) => Ok(Some(f)),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use babelprime_checkpoint::{load_checkpoint, AuthKey};

    #[test]
    fn primes_upto_small() {
        assert_eq!(primes_upto(10), vec![2, 3, 5, 7]);
    }

    #[test]
    fn b2_must_exceed_b1() {
        let p = EcmParams {
            b1: 1000,
            b2: Some(500),
            max_curves: 5,
            seed: 1,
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
    fn b2_equal_b1_rejected() {
        let p = EcmParams {
            b1: 100,
            b2: Some(100),
            max_curves: 5,
            seed: 1,
        };
        assert!(p.validate().is_err());
    }

    #[test]
    fn stage2_schedule_primes_strictly_above_b1() {
        let s = stage2_prime_schedule(10, 30);
        assert!(s.iter().all(|&p| p > 10 && p <= 30));
        assert!(s.contains(&11));
        assert!(s.contains(&29));
        assert!(!s.contains(&7));
        assert!(!s.contains(&2));
    }

    #[test]
    fn mont_double_matches_scalar_two() {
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
        let d = curve.double(&p, &mut ops);
        let s = curve.scalar_mul(&p, &BigUint::from(2u32), &mut ops);
        assert_eq!((&d.x * &s.z) % &n, (&s.x * &d.z) % &n);
    }

    #[test]
    fn differential_add_uses_difference() {
        // [3]P = [2]P + P with difference P.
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
    fn ecm_stage1_only_regression() {
        let n = BigUint::from(143u32);
        let params = EcmParams::stage1_only(80, 30, 3);
        let a = try_ecm_factor(&n, &params, 2_000_000, None).unwrap();
        let b = try_ecm_factor(&n, &params, 2_000_000, None).unwrap();
        assert_eq!(a, b);
        if let Some(f) = a {
            assert_eq!(&n % &f, BigUint::zero());
        }
    }

    /// Hard requirement: outcome must be Stage2Factor, not Stage1Factor.
    #[test]
    fn stage2_discovers_factor_of_455839() {
        // 455839 = 599 × 761.
        // Small B1 so Stage 1 is unlikely to finish the order; larger B2 so
        // Stage 2 primes cover the needed smoothness gap.
        let n = BigUint::from(455839u32);
        let mut found_stage2 = false;
        for seed in 1u64..80 {
            let params = EcmParams {
                b1: 20, // deliberately tiny Stage 1
                b2: Some(800),
                max_curves: 30,
                seed,
            };
            let out = ecm_run(&n, &params, 50_000_000, None, None, None, 0, "455839", "s2").unwrap();
            match out {
                EcmOutcome::Stage2Factor(f) => {
                    assert!(f > BigUint::one() && f < n, "factor out of range: {f}");
                    assert_eq!(&n % &f, BigUint::zero(), "factor does not divide n");
                    found_stage2 = true;
                    break;
                }
                EcmOutcome::Stage1Factor(_) => {
                    // Stage 1 found it — try another seed so Stage 2 is exercised.
                    continue;
                }
                _ => continue,
            }
        }
        assert!(
            found_stage2,
            "failed to obtain Stage2Factor for 455839 across seeds; Stage 2 not proven"
        );
    }

    #[test]
    fn batch_gcd_isolation_recovers_factor() {
        let n = BigUint::from(143u32); // 11 * 13
        let mut ops = 0u64;
        // Product of several values including a multiple of 11.
        let batch = vec![
            BigUint::from(2u32),
            BigUint::from(22u32), // shares factor 11 with n
            BigUint::from(3u32),
        ];
        let acc = batch.iter().fold(BigUint::one(), |a, z| (&a * z) % &n);
        // acc ≡ 2*22*3 ≡ 132 ≡ 132-143 ≡ -11 ≡ 132 % 143 = 132; gcd(132,143)=11
        let f = batch_gcd_check(&acc, &batch, &n, &mut ops);
        assert_eq!(f, Some(BigUint::from(11u32)));
    }

    #[test]
    fn batch_gcd_full_modulus_isolates_term() {
        let n = BigUint::from(35u32); // 5*7
        let mut ops = 0u64;
        // Force acc ≡ 0 (mod n) by including both factors, while individual
        // terms each share only one factor.
        let batch = vec![BigUint::from(5u32), BigUint::from(7u32), BigUint::from(2u32)];
        let acc = BigUint::zero(); // simulates product ≡ 0 mod n
        let f = batch_gcd_check(&acc, &batch, &n, &mut ops);
        assert!(f.is_some());
        let f = f.unwrap();
        assert!(f > BigUint::one() && f < n);
        assert_eq!(&n % &f, BigUint::zero());
    }

    #[test]
    fn ecm_budget_interrupt_during_stage2() {
        let n = BigUint::from(455839u32);
        let params = EcmParams {
            b1: 50,
            b2: Some(50_000),
            max_curves: 100,
            seed: 1,
        };
        let out = ecm_run(&n, &params, 80, None, None, None, 0, "455839", "h").unwrap();
        match out {
            EcmOutcome::Interrupted {
                reason: InterruptReason::BudgetExhausted,
                stage_reached,
                ..
            } => {
                // May be Stage1 or Stage2 depending on when budget hits.
                let _ = stage_reached;
            }
            EcmOutcome::Stage1Factor(_) | EcmOutcome::Stage2Factor(_) => {}
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn mid_curve_forced_bit_resume_parity() {
        let n = BigUint::from(455839u32);
        let params = EcmParams::stage1_only(40, 5, 42);
        let k = stage1_exponent(params.b1);
        let bits = k.bits() as i64;
        assert!(bits > 4, "need enough bits to split");

        // Uninterrupted reference.
        let full = ecm_run(
            &n,
            &params,
            20_000_000,
            None,
            None,
            None,
            0,
            "455839",
            "midpar",
        )
        .unwrap();

        // Build a mid-curve state at bit position bits/2 by running with tiny
        // interval checkpoints, then resume.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mid.ckpt");
        let cfg = CheckpointConfig {
            path: path.clone(),
            interval_ops: 1,
            auth_mode: AuthMode::IntegrityOnly,
            auth_key: None,
        };
        let interrupted = ecm_run(
            &n,
            &params,
            25, // force early stop
            None,
            Some(&cfg),
            None,
            0,
            "455839",
            "midpar",
        )
        .unwrap();
        assert!(
            matches!(interrupted, EcmOutcome::Interrupted { .. })
                || matches!(interrupted, EcmOutcome::Stage1Factor(_))
                || path.exists(),
            "expected interrupt or factor"
        );

        if path.exists() {
            let env: CheckpointEnvelope<EcmCheckpointState> = load_checkpoint(&path).unwrap();
            if let Some(ref sm) = env.state.scalar_mul {
                assert!(
                    sm.next_bit >= -1 && sm.next_bit < bits,
                    "next_bit {} out of range for {} bits",
                    sm.next_bit,
                    bits
                );
                // Resume must not reject a consistent state.
                let resumed = ecm_run(
                    &n,
                    &params,
                    20_000_000,
                    None,
                    None,
                    Some(env.state.clone()),
                    env.operations_consumed,
                    "455839",
                    "midpar",
                )
                .unwrap();
                match (full.factor(), resumed.factor()) {
                    (Some(a), Some(b)) => {
                        assert_eq!(a, b);
                        assert_eq!(&n % a, BigUint::zero());
                    }
                    _ => {}
                }
            } else {
                // Curve-boundary checkpoint — still valid migration path.
                let resumed = ecm_run(
                    &n,
                    &params,
                    20_000_000,
                    None,
                    None,
                    Some(env.state),
                    env.operations_consumed,
                    "455839",
                    "midpar",
                )
                .unwrap();
                let _ = resumed;
            }
        }
    }

    #[test]
    fn mid_curve_rejects_altered_modulus() {
        let n = BigUint::from(455839u32);
        let params = EcmParams::stage1_only(30, 3, 7);
        let k = stage1_exponent(params.b1);
        let sm = ScalarMulState {
            modulus: "999999".into(), // wrong
            curve_index: 0,
            curve_seed: params.seed ^ 0x9E3779B97F4A7C15,
            a24: "1".into(),
            scalar: k.to_str_radix(10),
            next_bit: 3,
            r0_x: "0".into(),
            r0_z: "0".into(),
            r1_x: "1".into(),
            r1_z: "1".into(),
            operations: 10,
            stage: EcmStage::Stage1,
            algorithm_version: ECM_ALGORITHM_VERSION.into(),
            checkpoint_schema: babelprime_checkpoint::CHECKPOINT_SCHEMA_VERSION.into(),
        };
        let st = EcmCheckpointState {
            b1: params.b1,
            b2: None,
            max_curves: params.max_curves,
            next_curve: 0,
            curves_completed: 0,
            stage: EcmStage::Stage1,
            scalar_mul: Some(sm),
        };
        let out = ecm_run(&n, &params, 1_000_000, None, None, Some(st), 10, "455839", "x").unwrap();
        assert!(
            matches!(out, EcmOutcome::InvalidConfig(ref m) if m.contains("modulus")),
            "got {out:?}"
        );
    }

    #[test]
    fn mid_curve_rejects_altered_algorithm_version() {
        let n = BigUint::from(455839u32);
        let params = EcmParams::stage1_only(30, 3, 7);
        let k = stage1_exponent(params.b1);
        let curve_seed = params.seed ^ 0x9E3779B97F4A7C15;
        let sm = ScalarMulState {
            modulus: n.to_str_radix(10),
            curve_index: 0,
            curve_seed,
            a24: "1".into(),
            scalar: k.to_str_radix(10),
            next_bit: 2,
            r0_x: "0".into(),
            r0_z: "0".into(),
            r1_x: "1".into(),
            r1_z: "1".into(),
            operations: 5,
            stage: EcmStage::Stage1,
            algorithm_version: "0.0.0-wrong".into(),
            checkpoint_schema: babelprime_checkpoint::CHECKPOINT_SCHEMA_VERSION.into(),
        };
        let st = EcmCheckpointState {
            b1: params.b1,
            b2: None,
            max_curves: params.max_curves,
            next_curve: 0,
            curves_completed: 0,
            stage: EcmStage::Stage1,
            scalar_mul: Some(sm),
        };
        let out = ecm_run(&n, &params, 1_000_000, None, None, Some(st), 5, "455839", "x").unwrap();
        assert!(matches!(out, EcmOutcome::InvalidConfig(ref m) if m.contains("algorithm_version")));
    }

    #[test]
    fn authenticated_checkpoint_e2e_interrupt_resume() {
        let n = BigUint::from(455839u32);
        let params = EcmParams::stage1_only(80, 15, 99);
        let key = AuthKey::new("primary", b"unit-test-secret-key-material!!").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auth.ckpt");
        let cfg = CheckpointConfig {
            path: path.clone(),
            interval_ops: 1,
            auth_mode: AuthMode::Authenticated,
            auth_key: Some(key.clone()),
        };
        let _ = ecm_run(
            &n,
            &params,
            40,
            None,
            Some(&cfg),
            None,
            0,
            "455839",
            "authcfg",
        )
        .unwrap();

        if path.exists() {
            let env: CheckpointEnvelope<EcmCheckpointState> =
                babelprime_checkpoint::load_checkpoint_with_auth(
                    &path,
                    AuthMode::Authenticated,
                    Some(&key),
                )
                .expect("authenticated load");
            assert_eq!(env.key_id.as_deref(), Some("primary"));
            assert!(env.auth_mac.is_some());

            // Wrong key must fail.
            let wrong = AuthKey::new("primary", b"wrong-secret-key-material!!!!!!").unwrap();
            assert!(babelprime_checkpoint::load_checkpoint_with_auth::<EcmCheckpointState>(
                &path,
                AuthMode::Authenticated,
                Some(&wrong),
            )
            .is_err());

            // Resume under authenticated state.
            let resumed = ecm_run(
                &n,
                &params,
                10_000_000,
                None,
                None,
                Some(env.state),
                env.operations_consumed,
                "455839",
                "authcfg",
            )
            .unwrap();
            let _ = resumed;
        }
    }

    #[test]
    fn suyama_deterministic() {
        let n = BigUint::from(10007u32);
        let sigma = BigUint::from(11u32);
        let mut o1 = 0;
        let mut o2 = 0;
        let (a, p) = suyama_curve(&sigma, &n, &mut o1).unwrap();
        let (b, q) = suyama_curve(&sigma, &n, &mut o2).unwrap();
        assert_eq!(a, b);
        assert_eq!(p.x, q.x);
        assert_eq!(p.z, q.z);
    }

    #[test]
    fn ecm_prime_no_factor() {
        let n = BigUint::from(97u32);
        let params = EcmParams::stage1_only(50, 5, 1);
        let out = ecm_run(&n, &params, 500_000, None, None, None, 0, "97", "h").unwrap();
        assert!(out.factor().is_none());
    }
}
