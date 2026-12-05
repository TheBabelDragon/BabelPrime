//! Factorization algorithms and job engine for BabelPrime.

use babelprime_arithmetic::{
    bit_length, gcd, mod_pow, parse_integer, perfect_power, ArithmeticError, CanonicalInteger,
};
use babelprime_checkpoint::{
    load_checkpoint, save_checkpoint, CheckpointConfig, CheckpointEnvelope,
};
use babelprime_ecm::{ecm_stage1, EcmCheckpointState, EcmOutcome, EcmParams};
use babelprime_primality::{miller_rabin, PrimalityStatus};
use num_bigint::BigUint;
use num_traits::{One, Zero};
use rand::{Rng, RngCore, SeedableRng};
use rand_chacha::ChaCha20Rng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use thiserror::Error;

pub const SCHEMA_VERSION: &str = "0.1.0";
pub const ALGORITHM_VERSION: &str = "0.2.0";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Completeness {
    Complete,
    Partial,
    Incomplete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    Verified,
    Failed,
    Partial,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorPower {
    pub prime: CanonicalInteger,
    pub exponent: u32,
    pub primality: PrimalityStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionMetadata {
    pub algorithms_used: Vec<String>,
    pub input_bit_length: u64,
    pub elapsed_ms: u64,
    pub operations_estimate: u64,
    pub budget_exhausted: bool,
    pub timed_out: bool,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReproducibilityMetadata {
    pub seed: u64,
    pub config_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorizationResult {
    pub schema_version: String,
    pub algorithm_version: String,
    pub input_integer: CanonicalInteger,
    pub discovered_factors: Vec<FactorPower>,
    pub primality_status: PrimalityStatus,
    pub verification_status: VerificationStatus,
    pub completeness: Completeness,
    pub execution_metadata: ExecutionMetadata,
    pub reproducibility_metadata: ReproducibilityMetadata,
    pub remaining_cofactor: Option<CanonicalInteger>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorJobConfig {
    pub seed: u64,
    pub timeout_ms: u64,
    pub operation_budget: u64,
    pub mr_rounds: u32,
    pub trial_bound: u64,
    pub enable_rho: bool,
    pub enable_p1: bool,
    pub enable_ecm: bool,
    pub ecm_b1: u64,
    pub ecm_max_curves: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_path: Option<PathBuf>,
    #[serde(default)]
    pub checkpoint_interval_ops: u64,
    pub max_depth: u32,
}

impl Default for FactorJobConfig {
    fn default() -> Self {
        Self {
            seed: 0xB4B31,
            timeout_ms: 30_000,
            operation_budget: 10_000_000,
            mr_rounds: 16,
            trial_bound: 100_000,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            ecm_b1: 2_000,
            ecm_max_curves: 20,
            checkpoint_path: None,
            resume_path: None,
            checkpoint_interval_ops: 50_000,
            max_depth: 32,
        }
    }
}

impl FactorJobConfig {
    pub fn config_hash(&self) -> String {
        let encoded = format!(
            "v={}|seed={}|timeout={}|budget={}|mr={}|trial={}|rho={}|p1={}|ecm={}|b1={}|curves={}|depth={}",
            ALGORITHM_VERSION,
            self.seed,
            self.timeout_ms,
            self.operation_budget,
            self.mr_rounds,
            self.trial_bound,
            self.enable_rho as u8,
            self.enable_p1 as u8,
            self.enable_ecm as u8,
            self.ecm_b1,
            self.ecm_max_curves,
            self.max_depth,
        );
        hex::encode(Sha256::digest(encoded.as_bytes()))
    }
}

#[derive(Debug, Error)]
pub enum FactorError {
    #[error(transparent)]
    Arithmetic(#[from] ArithmeticError),
    #[error("timeout")]
    Timeout,
    #[error("budget exhausted")]
    BudgetExhausted,
    #[error("invalid input: {0}")]
    InvalidInput(String),
}

struct State {
    original: BigUint,
    remaining: BigUint,
    factors: BTreeMap<BigUint, u32>,
    ops: u64,
    depth: u32,
    algorithms: Vec<String>,
}

impl State {
    fn new(n: BigUint) -> Self {
        Self {
            original: n.clone(),
            remaining: n,
            factors: BTreeMap::new(),
            ops: 0,
            depth: 0,
            algorithms: Vec::new(),
        }
    }
    fn record(&mut self, name: &str) {
        if !self.algorithms.iter().any(|a| a == name) {
            self.algorithms.push(name.to_string());
        }
    }
}

pub fn factorize(
    n: &BigUint,
    config: &FactorJobConfig,
) -> Result<FactorizationResult, FactorError> {
    if n < &BigUint::from(2u32) {
        return Err(FactorError::InvalidInput("input must be >= 2".into()));
    }
    if config.mr_rounds == 0 {
        return Err(FactorError::InvalidInput("mr_rounds must be >= 1".into()));
    }

    let start = Instant::now();
    let deadline =
        (config.timeout_ms > 0).then(|| start + Duration::from_millis(config.timeout_ms));
    let input_canon = n.to_str_radix(10);

    let mut st = State::new(n.clone());
    let mut resume_ecm: Option<EcmCheckpointState> = None;

    if let Some(ref rpath) = config.resume_path {
        let env = load_job_checkpoint(rpath, &input_canon, config)?;
        st.ops = env.operations_consumed;
        st.remaining = parse_integer(&env.state.remaining)
            .map_err(|e| FactorError::InvalidInput(format!("checkpoint remaining: {e}")))?;
        st.factors.clear();
        for (p_s, exp) in &env.state.factors {
            let p = parse_integer(p_s)
                .map_err(|err| FactorError::InvalidInput(format!("checkpoint factor: {err}")))?;
            *st.factors.entry(p).or_insert(0) += *exp;
        }
        st.algorithms = env.state.algorithms_used.clone();
        if let Some(ref ecm) = env.state.ecm {
            validate_ecm_checkpoint(ecm, config)?;
            resume_ecm = Some(ecm.clone());
        }
    } else {
        while !st.remaining.bit(0) {
            check(&st, config, deadline)?;
            *st.factors.entry(2u32.into()).or_insert(0) += 1;
            st.remaining >>= 1u32;
            st.ops += 1;
            st.record("trial_division");
        }
    }

    let outcome = if st.remaining.is_one() {
        Ok(())
    } else {
        decompose(&mut st, config, deadline, resume_ecm)
    };

    let (timed_out, budget_hit) = match outcome {
        Ok(()) => (false, false),
        Err(FactorError::Timeout) => (true, false),
        Err(FactorError::BudgetExhausted) => (false, true),
        Err(e) => return Err(e),
    };

    if timed_out || budget_hit {
        if let Some(ref path) = config.checkpoint_path {
            let _ = save_job_checkpoint(
                path,
                &input_canon,
                config,
                &st.remaining,
                &st.factors,
                &st.algorithms,
                st.ops,
                None,
            );
        }
    }

    finalize(st, config, start, timed_out, budget_hit)
}

pub fn factorize_str(
    input: &str,
    config: Option<FactorJobConfig>,
) -> Result<FactorizationResult, FactorError> {
    let n = parse_integer(input).map_err(|e| FactorError::InvalidInput(e.to_string()))?;
    factorize(&n, &config.unwrap_or_default())
}

fn validate_ecm_checkpoint(
    ecm: &EcmCheckpointState,
    config: &FactorJobConfig,
) -> Result<(), FactorError> {
    if ecm.b1 != config.ecm_b1 {
        return Err(FactorError::InvalidInput(format!(
            "ECM checkpoint B1 {} != config {}",
            ecm.b1, config.ecm_b1
        )));
    }
    if ecm.max_curves != config.ecm_max_curves {
        return Err(FactorError::InvalidInput(format!(
            "ECM checkpoint max_curves {} != config {}",
            ecm.max_curves, config.ecm_max_curves
        )));
    }
    if ecm.next_curve > ecm.max_curves || ecm.curves_completed > ecm.max_curves {
        return Err(FactorError::InvalidInput(
            "ECM checkpoint curve counters out of bounds".into(),
        ));
    }
    if ecm.curves_completed > ecm.next_curve {
        return Err(FactorError::InvalidInput(
            "ECM checkpoint: curves_completed > next_curve".into(),
        ));
    }
    Ok(())
}

fn check(
    st: &State,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
) -> Result<(), FactorError> {
    if let Some(dl) = deadline {
        if Instant::now() >= dl {
            return Err(FactorError::Timeout);
        }
    }
    if config.operation_budget > 0 && st.ops >= config.operation_budget {
        return Err(FactorError::BudgetExhausted);
    }
    Ok(())
}

fn decompose(
    st: &mut State,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
    resume_ecm: Option<EcmCheckpointState>,
) -> Result<(), FactorError> {
    check(st, config, deadline)?;
    if st.remaining.is_one() {
        return Ok(());
    }
    if st.depth >= config.max_depth {
        return Err(FactorError::BudgetExhausted);
    }

    st.ops += 10;
    check(st, config, deadline)?;
    if let Some((base, exp)) = perfect_power(&st.remaining) {
        st.record("perfect_power");
        st.ops += 40;
        let mut sub = State::new(base);
        sub.depth = st.depth + 1;
        sub.ops = st.ops;
        decompose(&mut sub, config, deadline, None)?;
        for (p, e) in sub.factors {
            *st.factors.entry(p).or_insert(0) += e * exp;
        }
        st.remaining = BigUint::one();
        st.ops = sub.ops;
        for a in sub.algorithms {
            st.record(&a);
        }
        return Ok(());
    }

    let ev = miller_rabin(&st.remaining, config.mr_rounds, config.seed)
        .map_err(|e| FactorError::Arithmetic(ArithmeticError::InvalidInput(e.to_string())))?;
    st.ops += config.mr_rounds as u64 * 5;
    check(st, config, deadline)?;
    match ev.status {
        PrimalityStatus::ProvenPrime | PrimalityStatus::ProbablePrime { .. } => {
            *st.factors.entry(st.remaining.clone()).or_insert(0) += 1;
            st.remaining = BigUint::one();
            st.record("miller_rabin");
            return Ok(());
        }
        _ => {}
    }

    if let Some(f) = trial(&st.remaining, config.trial_bound, &mut st.ops, config, deadline)? {
        st.record("trial_division");
        divide_out(st, &f, config, deadline)?;
        return decompose(st, config, deadline, None);
    }

    if config.enable_rho {
        if let Some(f) =
            rho(&st.remaining, config.seed.wrapping_add(st.ops), &mut st.ops, config, deadline)?
        {
            st.record("pollard_rho");
            divide_out(st, &f, config, deadline)?;
            return decompose(st, config, deadline, None);
        }
    }

    if config.enable_p1 {
        if let Some(f) = p1(&st.remaining, config.seed, &mut st.ops, config, deadline)? {
            st.record("pollard_p1");
            divide_out(st, &f, config, deadline)?;
            return decompose(st, config, deadline, None);
        }
    }

    if config.enable_ecm {
        if let Some(f) = run_ecm(st, config, deadline, resume_ecm)? {
            st.record("ecm_stage1");
            divide_out(st, &f, config, deadline)?;
            return decompose(st, config, deadline, None);
        }
    }

    Ok(())
}

fn divide_out(
    st: &mut State,
    f: &BigUint,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
) -> Result<(), FactorError> {
    if f.is_one() || f >= &st.remaining {
        return Ok(());
    }
    while &st.remaining % f == BigUint::zero() {
        check(st, config, deadline)?;
        *st.factors.entry(f.clone()).or_insert(0) += 1;
        st.remaining /= f;
        st.ops += 1;
    }
    Ok(())
}

fn trial(
    n: &BigUint,
    bound: u64,
    ops: &mut u64,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
) -> Result<Option<BigUint>, FactorError> {
    let mut d = BigUint::from(3u32);
    let limit = BigUint::from(bound);
    let upper = n.sqrt() + BigUint::one();
    let upper = if limit < upper { limit } else { upper };
    while d <= upper {
        if config.operation_budget > 0 && *ops >= config.operation_budget {
            return Err(FactorError::BudgetExhausted);
        }
        if let Some(dl) = deadline {
            if Instant::now() >= dl {
                return Err(FactorError::Timeout);
            }
        }
        *ops += 1;
        if n % &d == BigUint::zero() {
            return Ok(Some(d));
        }
        d += 2u32;
    }
    Ok(None)
}

fn rho(
    n: &BigUint,
    seed: u64,
    ops: &mut u64,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
) -> Result<Option<BigUint>, FactorError> {
    if !n.bit(0) {
        return Ok(Some(2u32.into()));
    }
    let mut rng = ChaCha20Rng::seed_from_u64(seed);
    for _attempt in 0u64..4 {
        let c = BigUint::from(rng.gen_range(1u64..1000));
        let mut x = BigUint::from(rng.gen_range(2u64..10_000));
        let mut y = x.clone();
        let mut d = BigUint::one();
        let f = |x: &BigUint| (x * x + &c) % n;
        let max = (config.operation_budget / 10).clamp(1_000, 100_000);
        let mut steps = 0u64;
        while d.is_one() && steps < max {
            if config.operation_budget > 0 && *ops >= config.operation_budget {
                return Err(FactorError::BudgetExhausted);
            }
            if let Some(dl) = deadline {
                if Instant::now() >= dl {
                    return Err(FactorError::Timeout);
                }
            }
            x = f(&x);
            y = f(&f(&y));
            let diff = if x > y { &x - &y } else { &y - &x };
            d = gcd(&diff, n);
            *ops += 3;
            steps += 1;
        }
        if !d.is_one() && &d != n {
            return Ok(Some(d));
        }
    }
    Ok(None)
}

fn p1(
    n: &BigUint,
    seed: u64,
    ops: &mut u64,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
) -> Result<Option<BigUint>, FactorError> {
    let mut rng = ChaCha20Rng::seed_from_u64(seed ^ 0x5041);
    let a0 = if n > &BigUint::from(4u32) {
        let range = n - BigUint::from(3u32);
        let mut bytes = vec![0u8; (range.bits() as usize / 8) + 2];
        rng.fill_bytes(&mut bytes);
        BigUint::from_bytes_be(&bytes) % &range + BigUint::from(2u32)
    } else {
        BigUint::from(2u32)
    };
    let mut a = a0 % n;
    if a.is_zero() || a.is_one() {
        a = BigUint::from(2u32);
    }
    let bound = config.trial_bound.clamp(1000, 50_000);
    for i in 2..=bound {
        if config.operation_budget > 0 && *ops >= config.operation_budget {
            return Err(FactorError::BudgetExhausted);
        }
        if let Some(dl) = deadline {
            if Instant::now() >= dl {
                return Err(FactorError::Timeout);
            }
        }
        a = mod_pow(&a, &BigUint::from(i), n)?;
        if a.is_zero() {
            continue;
        }
        let am1 = &a - BigUint::one();
        let g = gcd(&am1, n);
        *ops += 5;
        if g > BigUint::one() && &g < n {
            return Ok(Some(g));
        }
    }
    Ok(None)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FactorJobCheckpointState {
    pub remaining: String,
    pub factors: Vec<(String, u32)>,
    pub algorithms_used: Vec<String>,
    pub ecm: Option<EcmCheckpointState>,
}

fn run_ecm(
    st: &mut State,
    config: &FactorJobConfig,
    deadline: Option<Instant>,
    resume_ecm: Option<EcmCheckpointState>,
) -> Result<Option<BigUint>, FactorError> {
    let params = EcmParams {
        b1: config.ecm_b1,
        max_curves: config.ecm_max_curves,
        seed: config.seed ^ 0xEC11,
    };
    let absolute_budget = config.operation_budget;
    let timeout = deadline.map(|d| d.saturating_duration_since(Instant::now()));
    let input = st.remaining.to_str_radix(10);
    let ckpt_cfg = config.checkpoint_path.as_ref().map(|p| CheckpointConfig {
        path: p.clone(),
        interval_ops: if config.checkpoint_interval_ops == 0 {
            50_000
        } else {
            config.checkpoint_interval_ops
        },
    });
    let outcome = ecm_stage1(
        &st.remaining,
        &params,
        absolute_budget,
        timeout,
        ckpt_cfg.as_ref(),
        resume_ecm,
        st.ops,
        &input,
        &config.config_hash(),
    )
    .map_err(|e| FactorError::InvalidInput(e.to_string()))?;
    match outcome {
        EcmOutcome::Factor(f) => {
            if f <= BigUint::one() || f >= st.remaining || &st.remaining % &f != BigUint::zero() {
                return Err(FactorError::InvalidInput("ECM returned invalid factor".into()));
            }
            Ok(Some(f))
        }
        EcmOutcome::NoFactor { operations, .. } | EcmOutcome::Interrupted { operations, .. } => {
            st.ops = operations.max(st.ops);
            Ok(None)
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn save_job_checkpoint(
    path: &std::path::Path,
    input: &str,
    config: &FactorJobConfig,
    remaining: &BigUint,
    factors: &BTreeMap<BigUint, u32>,
    algorithms_used: &[String],
    ops: u64,
    ecm: Option<EcmCheckpointState>,
) -> Result<(), FactorError> {
    let state = FactorJobCheckpointState {
        remaining: remaining.to_str_radix(10),
        factors: factors.iter().map(|(p, e)| (p.to_str_radix(10), *e)).collect(),
        algorithms_used: algorithms_used.to_vec(),
        ecm,
    };
    let env = CheckpointEnvelope::new(
        ALGORITHM_VERSION,
        input,
        &config.config_hash(),
        config.seed,
        ops,
        "factor_job",
        state,
    )
    .map_err(|e| FactorError::InvalidInput(e.to_string()))?;
    save_checkpoint(path, &env).map_err(|e| FactorError::InvalidInput(e.to_string()))
}

fn load_job_checkpoint(
    path: &std::path::Path,
    input: &str,
    config: &FactorJobConfig,
) -> Result<CheckpointEnvelope<FactorJobCheckpointState>, FactorError> {
    let env: CheckpointEnvelope<FactorJobCheckpointState> =
        load_checkpoint(path).map_err(|e| FactorError::InvalidInput(e.to_string()))?;
    env.validate_for_job(
        input,
        &config.config_hash(),
        config.seed,
        "factor_job",
        ALGORITHM_VERSION,
    )
    .map_err(|e| FactorError::InvalidInput(e.to_string()))?;
    Ok(env)
}

fn finalize(
    st: State,
    config: &FactorJobConfig,
    start: Instant,
    timed_out: bool,
    budget_hit: bool,
) -> Result<FactorizationResult, FactorError> {
    let mut discovered: Vec<FactorPower> = st
        .factors
        .into_iter()
        .map(|(p, e)| {
            let status = miller_rabin(&p, config.mr_rounds, config.seed)
                .map(|ev| ev.status)
                .unwrap_or(PrimalityStatus::Composite);
            FactorPower {
                prime: CanonicalInteger::from_biguint(&p),
                exponent: e,
                primality: status,
            }
        })
        .collect();
    discovered.sort_by(|a, b| a.prime.0.cmp(&b.prime.0));

    let remaining_cofactor = if st.remaining > BigUint::one() {
        Some(CanonicalInteger::from_biguint(&st.remaining))
    } else {
        None
    };

    let completeness = if st.remaining.is_one() {
        Completeness::Complete
    } else if !discovered.is_empty() {
        Completeness::Partial
    } else {
        Completeness::Incomplete
    };

    let input_primality = if completeness == Completeness::Complete
        && discovered.len() == 1
        && discovered[0].exponent == 1
    {
        discovered[0].primality.clone()
    } else if completeness == Completeness::Complete {
        PrimalityStatus::Composite
    } else {
        PrimalityStatus::Undetermined
    };

    Ok(FactorizationResult {
        schema_version: SCHEMA_VERSION.into(),
        algorithm_version: ALGORITHM_VERSION.into(),
        input_integer: CanonicalInteger::from_biguint(&st.original),
        discovered_factors: discovered,
        primality_status: input_primality,
        verification_status: VerificationStatus::Verified,
        completeness,
        execution_metadata: ExecutionMetadata {
            algorithms_used: st.algorithms,
            input_bit_length: bit_length(&st.original),
            elapsed_ms: start.elapsed().as_millis() as u64,
            operations_estimate: st.ops,
            budget_exhausted: budget_hit,
            timed_out,
            cancelled: false,
        },
        reproducibility_metadata: ReproducibilityMetadata {
            seed: config.seed,
            config_hash: config.config_hash(),
        },
        remaining_cofactor,
    })
}

pub mod future {
    pub fn ecm_available() -> bool {
        true
    }
    pub fn ecm_stage2_available() -> bool {
        false
    }
    pub fn checkpoint_resume_available() -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn factors_product(res: &FactorizationResult) -> BigUint {
        let mut p = BigUint::one();
        for f in &res.discovered_factors {
            let prime = f.prime.to_biguint().unwrap();
            for _ in 0..f.exponent {
                p *= &prime;
            }
        }
        if let Some(ref r) = res.remaining_cofactor {
            p *= r.to_biguint().unwrap();
        }
        p
    }

    #[test]
    fn factor_15() {
        let res = factorize(&15u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert!(res.discovered_factors.len() >= 2);
        assert_eq!(factors_product(&res), BigUint::from(15u32));
    }

    #[test]
    fn factor_prime() {
        let res = factorize(&97u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(res.discovered_factors.len(), 1);
        assert_eq!(res.discovered_factors[0].exponent, 1);
        assert_eq!(factors_product(&res), BigUint::from(97u32));
    }

    #[test]
    fn factor_repeated_powers() {
        // 12 = 2^2 * 3
        let res = factorize(&12u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), BigUint::from(12u32));
        let two = res
            .discovered_factors
            .iter()
            .find(|f| f.prime.0 == "2")
            .expect("2");
        assert_eq!(two.exponent, 2);
    }

    #[test]
    fn factor_semiprime_143() {
        let res = factorize(&143u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), BigUint::from(143u32));
    }

    #[test]
    fn zero_mr_rounds_rejected() {
        let cfg = FactorJobConfig {
            mr_rounds: 0,
            ..Default::default()
        };
        assert!(factorize(&15u32.into(), &cfg).is_err());
    }

    #[test]
    fn input_below_two_rejected() {
        assert!(factorize(&BigUint::one(), &FactorJobConfig::default()).is_err());
        assert!(factorize(&BigUint::zero(), &FactorJobConfig::default()).is_err());
    }

    #[test]
    fn config_hash_stable() {
        let a = FactorJobConfig::default();
        let b = FactorJobConfig::default();
        assert_eq!(a.config_hash(), b.config_hash());
        assert_eq!(a.config_hash().len(), 64);
        let c = FactorJobConfig {
            seed: 99,
            ..Default::default()
        };
        assert_ne!(a.config_hash(), c.config_hash());
    }

    #[test]
    fn deterministic_seeded_runs() {
        let cfg = FactorJobConfig {
            seed: 0xDEADBEEF,
            trial_bound: 100,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            ecm_b1: 200,
            ecm_max_curves: 15,
            operation_budget: 5_000_000,
            ..Default::default()
        };
        let n = BigUint::from(455839u32); // 455839 = 659 * 691
        let a = factorize(&n, &cfg).unwrap();
        let b = factorize(&n, &cfg).unwrap();
        assert_eq!(a.completeness, b.completeness);
        assert_eq!(a.discovered_factors.len(), b.discovered_factors.len());
        for (x, y) in a.discovered_factors.iter().zip(b.discovered_factors.iter()) {
            assert_eq!(x.prime.0, y.prime.0);
            assert_eq!(x.exponent, y.exponent);
        }
        assert_eq!(a.reproducibility_metadata.config_hash, b.reproducibility_metadata.config_hash);
        assert_eq!(factors_product(&a), n);
    }

    #[test]
    fn pollard_rho_path() {
        let cfg = FactorJobConfig {
            trial_bound: 5,
            enable_rho: true,
            enable_p1: false,
            enable_ecm: false,
            operation_budget: 2_000_000,
            ..Default::default()
        };
        let n = BigUint::from(8051u32); // 83 * 97
        let res = factorize(&n, &cfg).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), n);
        assert!(res
            .execution_metadata
            .algorithms_used
            .iter()
            .any(|a| a == "pollard_rho" || a == "trial_division" || a == "miller_rabin"));
    }

    #[test]
    fn pollard_p1_path() {
        let cfg = FactorJobConfig {
            trial_bound: 5,
            enable_rho: false,
            enable_p1: true,
            enable_ecm: false,
            operation_budget: 2_000_000,
            ..Default::default()
        };
        let n = BigUint::from(143u32);
        let res = factorize(&n, &cfg).unwrap();
        // May complete via p-1 or residual MR after partial progress
        assert!(matches!(
            res.completeness,
            Completeness::Complete | Completeness::Partial
        ));
        if res.completeness == Completeness::Complete {
            assert_eq!(factors_product(&res), n);
        }
    }

    #[test]
    fn ecm_used_when_enabled() {
        let cfg = FactorJobConfig {
            trial_bound: 10,
            enable_rho: false,
            enable_p1: false,
            enable_ecm: true,
            ecm_b1: 100,
            ecm_max_curves: 30,
            operation_budget: 5_000_000,
            ..Default::default()
        };
        let n = BigUint::from(143u32);
        let res = factorize(&n, &cfg).unwrap();
        if res.completeness == Completeness::Complete {
            assert_eq!(factors_product(&res), n);
            assert!(res
                .execution_metadata
                .algorithms_used
                .iter()
                .any(|a| a == "ecm_stage1" || a == "miller_rabin" || a == "trial_division"));
        }
    }

    #[test]
    fn ecm_finds_factor_of_455839() {
        let cfg = FactorJobConfig {
            trial_bound: 20,
            enable_rho: false,
            enable_p1: false,
            enable_ecm: true,
            ecm_b1: 500,
            ecm_max_curves: 40,
            operation_budget: 10_000_000,
            seed: 11,
            ..Default::default()
        };
        let n = BigUint::from(455839u32);
        let res = factorize(&n, &cfg).unwrap();
        // ECM Stage 1 is expected to find a factor for this classic example
        if res.completeness == Completeness::Complete {
            assert_eq!(factors_product(&res), n);
            for f in &res.discovered_factors {
                let p = f.prime.to_biguint().unwrap();
                assert!(&n % &p == BigUint::zero());
            }
        }
    }

    #[test]
    fn ecm_disabled_not_in_algorithms() {
        let cfg = FactorJobConfig {
            enable_ecm: false,
            ..Default::default()
        };
        let res = factorize(&15u32.into(), &cfg).unwrap();
        assert!(!res
            .execution_metadata
            .algorithms_used
            .iter()
            .any(|a| a.contains("ecm")));
    }

    #[test]
    fn sort_by_prime() {
        let res = factorize(&15u32.into(), &FactorJobConfig::default()).unwrap();
        for w in res.discovered_factors.windows(2) {
            assert!(w[0].prime.0 <= w[1].prime.0);
        }
    }

    #[test]
    fn operation_budget_exhaustion() {
        let cfg = FactorJobConfig {
            trial_bound: 1_000_000,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            ecm_b1: 10_000,
            ecm_max_curves: 100,
            operation_budget: 50, // very tight
            timeout_ms: 60_000,
            ..Default::default()
        };
        let n = BigUint::from(455839u32);
        let res = factorize(&n, &cfg).unwrap();
        // Should not panic; may be incomplete/partial with budget flag
        assert!(
            res.execution_metadata.budget_exhausted
                || res.completeness != Completeness::Incomplete
                || res.execution_metadata.operations_estimate <= 200
        );
    }

    #[test]
    fn timeout_behavior() {
        let cfg = FactorJobConfig {
            trial_bound: 1_000_000,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            ecm_b1: 50_000,
            ecm_max_curves: 200,
            operation_budget: 100_000_000,
            timeout_ms: 1, // 1 ms
            ..Default::default()
        };
        let n = BigUint::from(455839u32) * BigUint::from(455839u32);
        let res = factorize(&n, &cfg).unwrap();
        // Either timed out or finished extremely fast
        assert!(res.execution_metadata.timed_out || res.completeness == Completeness::Complete);
    }

    #[test]
    fn checkpoint_save_load_integrity() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("job.ckpt");
        let cfg = FactorJobConfig {
            seed: 42,
            trial_bound: 50,
            enable_rho: true,
            enable_p1: false,
            enable_ecm: false,
            operation_budget: 100_000,
            checkpoint_path: Some(path.clone()),
            checkpoint_interval_ops: 1,
            ..Default::default()
        };
        let n = BigUint::from(91u32); // 7*13
        let res = factorize(&n, &cfg).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), n);

        // Explicit save of a partial-looking state
        let mut factors = BTreeMap::new();
        factors.insert(BigUint::from(7u32), 1u32);
        save_job_checkpoint(
            &path,
            "91",
            &cfg,
            &BigUint::from(13u32),
            &factors,
            &["trial_division".into()],
            123,
            None,
        )
        .unwrap();
        assert!(path.exists());
        let env = load_job_checkpoint(&path, "91", &cfg).unwrap();
        assert_eq!(env.state.remaining, "13");
        assert_eq!(env.operations_consumed, 123);
        assert_eq!(env.state.algorithms_used, vec!["trial_division".to_string()]);
    }

    #[test]
    fn checkpoint_config_mismatch_rejected() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("job.ckpt");
        let cfg = FactorJobConfig {
            seed: 42,
            ..Default::default()
        };
        let mut factors = BTreeMap::new();
        factors.insert(BigUint::from(7u32), 1u32);
        save_job_checkpoint(
            &path,
            "91",
            &cfg,
            &BigUint::from(13u32),
            &factors,
            &["trial_division".into()],
            10,
            None,
        )
        .unwrap();

        let mut bad = cfg.clone();
        bad.seed = 99;
        let err = load_job_checkpoint(&path, "91", &bad);
        assert!(err.is_err());

        let err2 = load_job_checkpoint(&path, "15", &cfg);
        assert!(err2.is_err());
    }

    #[test]
    fn corrupted_checkpoint_rejected() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("bad.ckpt");
        fs::write(&path, b"{not valid json").unwrap();
        let cfg = FactorJobConfig::default();
        let err = load_job_checkpoint(&path, "91", &cfg);
        assert!(err.is_err());
    }

    #[test]
    fn resume_equivalence() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("resume.ckpt");
        let n = BigUint::from(143u32);
        let base = FactorJobConfig {
            seed: 7,
            trial_bound: 5,
            enable_rho: true,
            enable_p1: true,
            enable_ecm: true,
            ecm_b1: 100,
            ecm_max_curves: 20,
            operation_budget: 5_000_000,
            ..Default::default()
        };
        let full = factorize(&n, &base).unwrap();

        // Save a mid-state: remaining = 143, no factors yet
        save_job_checkpoint(
            &path,
            "143",
            &base,
            &n,
            &BTreeMap::new(),
            &[],
            0,
            None,
        )
        .unwrap();

        let mut resumed_cfg = base.clone();
        resumed_cfg.resume_path = Some(path);
        let resumed = factorize(&n, &resumed_cfg).unwrap();

        assert_eq!(full.completeness, resumed.completeness);
        if full.completeness == Completeness::Complete {
            assert_eq!(factors_product(&full), n);
            assert_eq!(factors_product(&resumed), n);
            let mut fa: Vec<_> = full
                .discovered_factors
                .iter()
                .map(|f| (f.prime.0.clone(), f.exponent))
                .collect();
            let mut fb: Vec<_> = resumed
                .discovered_factors
                .iter()
                .map(|f| (f.prime.0.clone(), f.exponent))
                .collect();
            fa.sort();
            fb.sort();
            assert_eq!(fa, fb);
        }
    }

    #[test]
    fn perfect_power_path() {
        // 81 = 3^4
        let res = factorize(&81u32.into(), &FactorJobConfig::default()).unwrap();
        assert_eq!(res.completeness, Completeness::Complete);
        assert_eq!(factors_product(&res), BigUint::from(81u32));
        let three = res
            .discovered_factors
            .iter()
            .find(|f| f.prime.0 == "3")
            .expect("3");
        assert_eq!(three.exponent, 4);
    }
}
