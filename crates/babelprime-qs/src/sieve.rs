//! Basic single-polynomial Quadratic Sieve implementation.
use babelprime_arithmetic::gcd;
use babelprime_linear_algebra::{BitRow, Gf2Matrix};
use num_bigint::{BigInt, BigUint, Sign};
use num_traits::{One, Signed, Zero};
use std::collections::BTreeSet;
use std::time::Instant;
use thiserror::Error;

pub const QS_ALGORITHM_ID: &str = "quadratic_sieve";
pub const QS_ALGORITHM_VERSION: &str = "0.1.0";

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum QsError {
    #[error("invalid QS configuration: {0}")]
    InvalidConfig(String),
    #[error("operation budget exhausted after {0} operations")]
    BudgetExhausted(u64),
    #[error("QS timed out after {0} operations")]
    Timeout(u64),
    #[error("no factor found after {0} operations")]
    NoFactor(u64),
    #[error("input too small for QS")]
    InputTooSmall,
    #[error("linear algebra: {0}")]
    LinAlg(String),
}

impl QsError {
    /// Operations consumed before this error, if applicable.
    pub fn operations(&self) -> u64 {
        match self {
            QsError::BudgetExhausted(ops) | QsError::Timeout(ops) | QsError::NoFactor(ops) => *ops,
            _ => 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct QsParams {
    pub factor_base_bound: u64,
    pub sieve_interval: u64,
    pub max_relations: usize,
    pub operation_budget: u64,
    pub max_dependencies: usize,
}

impl Default for QsParams {
    fn default() -> Self {
        Self {
            factor_base_bound: 100,
            sieve_interval: 5000,
            max_relations: 200,
            operation_budget: 5_000_000,
            max_dependencies: 32,
        }
    }
}

impl QsParams {
    pub fn validate(&self) -> Result<(), QsError> {
        if self.factor_base_bound < 3 {
            return Err(QsError::InvalidConfig("factor_base_bound must be >= 3".into()));
        }
        if self.sieve_interval == 0 {
            return Err(QsError::InvalidConfig("sieve_interval must be > 0".into()));
        }
        if self.max_relations == 0 {
            return Err(QsError::InvalidConfig("max_relations must be > 0".into()));
        }
        if self.operation_budget == 0 {
            return Err(QsError::InvalidConfig("operation_budget must be > 0".into()));
        }
        // max_dependencies == 0 means collect-only (no dependency search).
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct FactorBasePrime {
    pub p: u64,
    pub root1: u64,
    pub root2: u64,
    pub log_score: f64,
}

#[derive(Debug, Clone)]
pub struct QsOutcome {
    pub factor: BigUint,
    pub operations: u64,
    pub relations_used: usize,
}

pub fn legendre(a: &BigUint, p: u64) -> i8 {
    if p == 2 {
        return if a.bit(0) { 1 } else { 0 };
    }
    let pb = BigUint::from(p);
    if a % &pb == BigUint::zero() {
        return 0;
    }
    let exp = BigUint::from((p - 1) / 2);
    let r = a.modpow(&exp, &pb);
    if r.is_one() {
        1
    } else if r == &pb - BigUint::one() {
        -1
    } else {
        0
    }
}

trait ToU64Ext {
    fn to_u64_ext(&self) -> Option<u64>;
}
impl ToU64Ext for BigUint {
    fn to_u64_ext(&self) -> Option<u64> {
        let bytes = self.to_bytes_le();
        if bytes.len() > 8 {
            return None;
        }
        let mut v = 0u64;
        for (i, b) in bytes.iter().enumerate() {
            v |= (*b as u64) << (8 * i);
        }
        Some(v)
    }
}

pub fn tonelli_shanks(n: &BigUint, p: u64) -> Option<u64> {
    let pb = BigUint::from(p);
    if legendre(n, p) != 1 {
        return None;
    }
    if p % 4 == 3 {
        let exp = BigUint::from((p + 1) / 4);
        return n.modpow(&exp, &pb).to_u64_ext();
    }
    let mut z = BigUint::from(2u32);
    while legendre(&z, p) != -1 {
        z += BigUint::one();
        if z > pb {
            return None;
        }
    }
    let mut m = {
        let mut q = p - 1;
        let mut s = 0u32;
        while q % 2 == 0 {
            q /= 2;
            s += 1;
        }
        s
    };
    let q = {
        let mut qq = p - 1;
        while qq % 2 == 0 {
            qq /= 2;
        }
        BigUint::from(qq)
    };
    let mut c = z.modpow(&q, &pb);
    let mut r = n.modpow(&((&q + BigUint::one()) >> 1u32), &pb);
    let mut t = n.modpow(&q, &pb);
    loop {
        if t.is_one() {
            return r.to_u64_ext();
        }
        let mut i = 1u32;
        let mut t2 = (&t * &t) % &pb;
        while i < m {
            if t2.is_one() {
                break;
            }
            t2 = (&t2 * &t2) % &pb;
            i += 1;
        }
        if i == m {
            return None;
        }
        let mut e = m - i - 1;
        let mut b = c.clone();
        while e > 0 {
            b = (&b * &b) % &pb;
            e -= 1;
        }
        r = (&r * &b) % &pb;
        c = (&b * &b) % &pb;
        t = (&t * &c) % &pb;
        m = i;
    }
}

pub fn primes_upto(limit: u64) -> Vec<u64> {
    if limit < 2 {
        return vec![];
    }
    // Bound allocation: refuse pathological sizes that would OOM or overflow usize.
    let len = match usize::try_from(limit.saturating_add(1)) {
        Ok(n) if n <= 50_000_000 => n, // hard cap ~50M entries
        _ => return vec![],
    };
    let mut is_prime = vec![true; len];
    is_prime[0] = false;
    is_prime[1] = false;
    let mut p = 2u64;
    while p.saturating_mul(p) <= limit {
        if is_prime[p as usize] {
            let mut m = p.saturating_mul(p);
            while m <= limit {
                is_prime[m as usize] = false;
                m = m.saturating_add(p);
            }
        }
        p = p.saturating_add(1);
        if p as usize >= len {
            break;
        }
    }
    (2..=limit).filter(|&i| (i as usize) < len && is_prime[i as usize]).collect()
}

pub fn build_factor_base(n: &BigUint, bound: u64) -> Result<Vec<FactorBasePrime>, QsError> {
    // Bound factor-base construction before allocating the sieve state.
    const MAX_FB_BOUND: u64 = 1_000_000;
    if bound > MAX_FB_BOUND {
        return Err(QsError::InvalidConfig(format!(
            "factor_base_bound {bound} exceeds hard limit {MAX_FB_BOUND}"
        )));
    }
    let primes = primes_upto(bound);
    let mut fb = Vec::new();
    fb.push(FactorBasePrime { p: 2, root1: 0, root2: 0, log_score: 1.0 });
    for &p in primes.iter().skip(1) {
        let leg = legendre(n, p);
        if leg == 1 || leg == 0 {
            let root = if leg == 0 { 0 } else { tonelli_shanks(&(n % p), p).unwrap_or(0) };
            let root2 = if p > 2 { (p - root % p) % p } else { root };
            fb.push(FactorBasePrime { p, root1: root % p, root2, log_score: (p as f64).ln() });
        }
    }
    Ok(fb)
}

pub fn exact_smooth(
    q: &BigInt,
    fb: &[FactorBasePrime],
    ops: &mut u64,
    budget: u64,
) -> Result<Option<Vec<u8>>, QsError> {
    exact_smooth_with_deadline(q, fb, ops, budget, None)
}

pub fn exact_smooth_with_deadline(
    q: &BigInt,
    fb: &[FactorBasePrime],
    ops: &mut u64,
    budget: u64,
    deadline: Option<Instant>,
) -> Result<Option<Vec<u8>>, QsError> {
    *ops = ops.saturating_add(1);
    if *ops > budget {
        return Err(QsError::BudgetExhausted(*ops));
    }
    if let Some(d) = deadline {
        if Instant::now() >= d {
            return Err(QsError::Timeout(*ops));
        }
    }
    let neg = q.sign() == Sign::Minus;
    let mut v = if neg { (-q).to_biguint().unwrap() } else { q.to_biguint().unwrap() };
    if v.is_zero() {
        return Ok(None);
    }
    let mut exp = vec![0u8; fb.len() + 1];
    if neg {
        exp[0] = 1;
    }
    for (i, fbp) in fb.iter().enumerate() {
        let pb = BigUint::from(fbp.p);
        while &v % &pb == BigUint::zero() {
            v /= &pb;
            exp[i + 1] ^= 1;
            *ops = ops.saturating_add(1);
            if *ops > budget {
                return Err(QsError::BudgetExhausted(*ops));
            }
            if let Some(d) = deadline {
                if Instant::now() >= d {
                    return Err(QsError::Timeout(*ops));
                }
            }
        }
    }
    if v.is_one() {
        Ok(Some(exp))
    } else {
        Ok(None)
    }
}

fn isqrt_ceil(n: &BigUint) -> BigUint {
    let s = n.sqrt();
    if &s * &s < *n {
        s + BigUint::one()
    } else {
        s
    }
}

pub fn quadratic_sieve(n: &BigUint, params: &QsParams) -> Result<QsOutcome, QsError> {
    quadratic_sieve_with_deadline(n, params, None)
}

pub fn quadratic_sieve_with_deadline(
    n: &BigUint,
    params: &QsParams,
    deadline: Option<Instant>,
) -> Result<QsOutcome, QsError> {
    params.validate()?;
    if let Some(d) = deadline {
        if Instant::now() >= d {
            return Err(QsError::Timeout(0));
        }
    }
    if n <= &BigUint::one() {
        return Err(QsError::InputTooSmall);
    }
    for &p in &[2u64, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31] {
        let pb = BigUint::from(p);
        if n % &pb == BigUint::zero() && n != &pb {
            return Ok(QsOutcome { factor: pb, operations: 1, relations_used: 0 });
        }
    }
    let fb = build_factor_base(n, params.factor_base_bound)?;
    if fb.len() < 2 {
        return Err(QsError::InvalidConfig("factor base too small".into()));
    }
    let ncols = fb.len() + 1;
    let sqrt_n = isqrt_ceil(n);
    let mut ops = 0u64;
    let mut relations: Vec<(BigInt, Vec<u8>)> = Vec::new();
    let mut seen_x: BTreeSet<String> = BTreeSet::new();
    let half = i64::try_from(params.sieve_interval.min(i64::MAX as u64)).unwrap_or(i64::MAX);
    let mut offset_blocks = 0i64;
    while relations.len() < params.max_relations
        && relations.len() < ncols + params.max_dependencies
    {
        let base_off = offset_blocks * half;
        for dx in -half..=half {
            ops = ops.saturating_add(1);
            if ops > params.operation_budget {
                break;
            }
            if let Some(d) = deadline {
                if Instant::now() >= d {
                    return Err(QsError::Timeout(ops));
                }
            }
            let x_signed = base_off + dx;
            let x = if x_signed >= 0 {
                &sqrt_n + BigUint::from(x_signed as u64)
            } else {
                let mag = (-x_signed) as u64;
                if sqrt_n > BigUint::from(mag) {
                    &sqrt_n - BigUint::from(mag)
                } else {
                    continue;
                }
            };
            let x_key = x.to_str_radix(10);
            if !seen_x.insert(x_key) {
                continue;
            }
            let x2 = BigInt::from(x.clone()) * BigInt::from(x.clone());
            let q = x2 - BigInt::from(n.clone());
            if let Some(exp) =
                exact_smooth_with_deadline(&q, &fb, &mut ops, params.operation_budget, deadline)?
            {
                relations.push((BigInt::from(x), exp));
                if relations.len() >= params.max_relations {
                    break;
                }
            }
        }
        if ops > params.operation_budget {
            break;
        }
        offset_blocks += 1;
        if offset_blocks > 50 {
            break;
        }
    }
    if relations.len() < ncols {
        if ops > params.operation_budget {
            return Err(QsError::BudgetExhausted(ops));
        }
        return Err(QsError::NoFactor(ops));
    }
    if params.max_dependencies == 0 {
        return Err(QsError::NoFactor(ops));
    }
    let mut matrix = Gf2Matrix::new(ncols).map_err(|e| QsError::LinAlg(e.to_string()))?;
    for (_x, exp) in &relations {
        let mut row = BitRow::zeros(ncols).map_err(|e| QsError::LinAlg(e.to_string()))?;
        for (c, &bit) in exp.iter().enumerate() {
            if bit == 1 {
                row.set(c);
            }
        }
        matrix.push_row(row).map_err(|e| QsError::LinAlg(e.to_string()))?;
    }
    let deps = matrix
        .find_dependencies(params.max_dependencies)
        .map_err(|e| QsError::LinAlg(e.to_string()))?;
    for dep in deps {
        let mut x_prod = BigInt::one();
        let mut q_prod = BigInt::one();
        for &i in &dep {
            let (ref x, ref _exp) = relations[i];
            x_prod *= x;
            let x2 = x * x;
            let q = x2 - BigInt::from(n.clone());
            q_prod *= q;
            ops = ops.saturating_add(1);
        }
        let a = x_prod.abs().to_biguint().unwrap_or_default();
        let q_abs = q_prod.abs().to_biguint().unwrap_or_default();
        let b = q_abs.sqrt();
        if &b * &b != q_abs {
            continue;
        }
        let a_bi = BigInt::from(a.clone());
        let b_bi = BigInt::from(b.clone());
        for candidate in [(&a_bi - &b_bi).abs(), &a_bi + &b_bi] {
            if let Some(g_uint) = candidate.to_biguint() {
                let g = gcd(&g_uint, n);
                if g > BigUint::one() && &g < n && n % &g == BigUint::zero() {
                    return Ok(QsOutcome { factor: g, operations: ops, relations_used: dep.len() });
                }
            }
        }
    }
    if ops > params.operation_budget {
        Err(QsError::BudgetExhausted(ops))
    } else {
        Err(QsError::NoFactor(ops))
    }
}
