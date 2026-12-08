#![allow(clippy::all, unused_imports, dead_code)]
//! Basic single-polynomial Quadratic Sieve (correctness-first).
use babelprime_arithmetic::gcd;
use babelprime_linear_algebra::{BitRow, Gf2Matrix};
use num_bigint::{BigInt, BigUint, Sign};
use num_traits::{One, Signed, Zero};
use std::collections::BTreeSet;
use thiserror::Error;

pub const QS_ALGORITHM_ID: &str = "quadratic_sieve";
pub const QS_ALGORITHM_VERSION: &str = "0.1.0";

#[derive(Debug, Error, PartialEq, Eq)]
pub enum QsError {
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
    #[error("input too small for QS")]
    InputTooSmall,
    #[error("operation budget exhausted")]
    BudgetExhausted,
    #[error("timeout")]
    Timeout,
    #[error("no factor found within resource limits")]
    NoFactor,
    #[error("linear algebra: {0}")]
    LinAlg(String),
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
        if self.sieve_interval == 0 || self.sieve_interval > 5_000_000 {
            return Err(QsError::InvalidConfig("sieve_interval out of range".into()));
        }
        if !(2..=100_000).contains(&self.max_relations) {
            return Err(QsError::InvalidConfig("max_relations out of range".into()));
        }
        if self.operation_budget == 0 {
            return Err(QsError::InvalidConfig("operation_budget must be > 0".into()));
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct QsOutcome {
    pub factor: BigUint,
    pub operations: u64,
}

pub fn legendre(a: &BigUint, p: u64) -> i8 {
    if p < 3 || p % 2 == 0 {
        return 0;
    }
    let aa = a % p;
    if aa.is_zero() {
        return 0;
    }
    let mut base = aa;
    let mut e = (p - 1) / 2;
    let mut r = BigUint::one();
    let pp = BigUint::from(p);
    while e > 0 {
        if e & 1 == 1 {
            r = (&r * &base) % &pp;
        }
        base = (&base * &base) % &pp;
        e >>= 1;
    }
    if r.is_one() {
        1
    } else if r == &pp - 1u32 {
        -1
    } else {
        0
    }
}

fn mod_pow_u64(base: &BigUint, mut exp: u64, m: &BigUint) -> BigUint {
    let mut r = BigUint::one();
    let mut b = base % m;
    while exp > 0 {
        if exp & 1 == 1 {
            r = (&r * &b) % m;
        }
        b = (&b * &b) % m;
        exp >>= 1;
    }
    r
}
fn to_u64(x: &BigUint) -> Option<u64> {
    x.try_into().ok()
}

pub fn tonelli_shanks(a: &BigUint, p: u64) -> Option<u64> {
    if p == 2 {
        return Some(to_u64(&(a % 2u32))?);
    }
    let aa = a % p;
    if aa.is_zero() {
        return Some(0);
    }
    if legendre(a, p) != 1 {
        return None;
    }
    let pp = BigUint::from(p);
    if p % 4 == 3 {
        return to_u64(&mod_pow_u64(&aa, (p + 1) / 4, &pp));
    }
    let mut q = p - 1;
    let mut s = 0u32;
    while q % 2 == 0 {
        q /= 2;
        s += 1;
    }
    let mut z = 2u64;
    while legendre(&BigUint::from(z), p) != -1 {
        z += 1;
        if z > p {
            return None;
        }
    }
    let mut m = s;
    let mut c = mod_pow_u64(&BigUint::from(z), q, &pp);
    let mut r = mod_pow_u64(&aa, (q + 1) / 2, &pp);
    let mut t = mod_pow_u64(&aa, q, &pp);
    loop {
        if t.is_one() {
            return to_u64(&r);
        }
        let mut i = 1u32;
        let mut t2i = (&t * &t) % &pp;
        while i < m {
            if t2i.is_one() {
                break;
            }
            t2i = (&t2i * &t2i) % &pp;
            i += 1;
        }
        if i == m {
            return None;
        }
        let b = mod_pow_u64(&c, 1u64 << (m - i - 1), &pp);
        m = i;
        c = (&b * &b) % &pp;
        r = (&r * &b) % &pp;
        t = (&t * &c) % &pp;
    }
}

pub fn primes_upto(limit: u64) -> Vec<u64> {
    if limit < 2 {
        return vec![];
    }
    let n = (limit + 1) as usize;
    let mut is_p = vec![true; n];
    is_p[0] = false;
    if n > 1 {
        is_p[1] = false;
    }
    let mut p = 2usize;
    while p * p < n {
        if is_p[p] {
            let mut m = p * p;
            while m < n {
                is_p[m] = false;
                m += p;
            }
        }
        p += 1;
    }
    (2..n).filter(|&i| is_p[i]).map(|i| i as u64).collect()
}

#[derive(Debug, Clone)]
pub struct FactorBasePrime {
    pub p: u64,
    pub root1: u64,
    pub root2: u64,
    pub log_score: f32,
}

pub fn build_factor_base(n: &BigUint, bound: u64) -> Result<Vec<FactorBasePrime>, QsError> {
    if bound > 2_000_000 {
        return Err(QsError::InvalidConfig("factor_base_bound too large".into()));
    }
    let mut fb = Vec::new();
    if n.bit(0) {
        fb.push(FactorBasePrime {
            p: 2,
            root1: 1,
            root2: 1,
            log_score: 1.0,
        });
    }
    for p in primes_upto(bound) {
        if p == 2 {
            continue;
        }
        let leg = legendre(n, p);
        if leg == 0 {
            fb.push(FactorBasePrime {
                p,
                root1: 0,
                root2: 0,
                log_score: (p as f32).ln(),
            });
            continue;
        }
        if leg != 1 {
            continue;
        }
        let r = tonelli_shanks(n, p)
            .ok_or_else(|| QsError::InvalidConfig(format!("Tonelli–Shanks failed for p={p}")))?;
        fb.push(FactorBasePrime {
            p,
            root1: r,
            root2: p - r,
            log_score: (p as f32).ln(),
        });
    }
    if fb.len() < 3 {
        return Err(QsError::InvalidConfig("factor base too small".into()));
    }
    Ok(fb)
}

fn bi(u: &BigUint) -> BigInt {
    BigInt::from_biguint(Sign::Plus, u.clone())
}

fn exact_smooth(
    q: &BigInt,
    fb: &[FactorBasePrime],
    ops: &mut u64,
    budget: u64,
) -> Result<Option<Vec<u8>>, QsError> {
    if q.is_zero() {
        return Ok(None);
    }
    let mut exp = vec![0u8; fb.len() + 1];
    let mut v = q.magnitude().clone();
    if q.is_negative() {
        exp[0] = 1;
    }
    for (i, fbp) in fb.iter().enumerate() {
        let p = BigUint::from(fbp.p);
        while (&v % &p).is_zero() {
            if *ops >= budget {
                return Err(QsError::BudgetExhausted);
            }
            *ops += 1;
            v /= &p;
            exp[i + 1] ^= 1;
        }
    }
    Ok(if v.is_one() { Some(exp) } else { None })
}

fn exact_factorization(q: &BigInt, fb: &[FactorBasePrime]) -> Option<(bool, Vec<u32>)> {
    if q.is_zero() {
        return None;
    }
    let neg = q.is_negative();
    let mut v = q.magnitude().clone();
    let mut exps = vec![0u32; fb.len()];
    for (i, fbp) in fb.iter().enumerate() {
        let p = BigUint::from(fbp.p);
        while (&v % &p).is_zero() {
            v /= &p;
            exps[i] += 1;
        }
    }
    if v.is_one() {
        Some((neg, exps))
    } else {
        None
    }
}

pub fn quadratic_sieve(n: &BigUint, params: &QsParams) -> Result<QsOutcome, QsError> {
    params.validate()?;
    if n < &BigUint::from(4u32) {
        return Err(QsError::InputTooSmall);
    }
    if !n.bit(0) {
        return Ok(QsOutcome {
            factor: 2u32.into(),
            operations: 1,
        });
    }
    let mut ops = 0u64;
    let fb = build_factor_base(n, params.factor_base_bound)?;
    for fbp in &fb {
        let p = BigUint::from(fbp.p);
        ops += 1;
        if (n % &p).is_zero() && &p != n {
            return Ok(QsOutcome {
                factor: p,
                operations: ops,
            });
        }
    }
    let sqrt_n = n.sqrt();
    let m = params.sieve_interval as i64;
    let target = (fb.len() + 5).min(params.max_relations);
    let log_n = (n.bits() as f32) * std::f32::consts::LN_2;
    let threshold = log_n * 0.5 - (params.factor_base_bound as f32).ln() * 2.0;
    let mut relations: Vec<(BigUint, Vec<u8>)> = Vec::new();
    let mut full_factors: Vec<(bool, Vec<u32>)> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    for pass in 0..8u32 {
        if relations.len() >= target {
            break;
        }
        if ops >= params.operation_budget {
            return Err(QsError::BudgetExhausted);
        }
        let thr = threshold - pass as f32 * 2.0;
        let width = (2 * m + 1) as usize;
        if width > 12_000_000 {
            return Err(QsError::InvalidConfig("sieve interval too large".into()));
        }
        let mut scores = vec![0.0f32; width];
        for fbp in &fb {
            if fbp.p == 2 {
                for idx in 0..width {
                    let x = idx as i64 - m;
                    let a = bi(&sqrt_n) + x;
                    let q = &a * &a - bi(n);
                    if !q.magnitude().bit(0) {
                        scores[idx] += fbp.log_score;
                    }
                    ops += 1;
                    if ops >= params.operation_budget {
                        return Err(QsError::BudgetExhausted);
                    }
                }
                continue;
            }
            let p = fbp.p as i64;
            let sqrt_mod = to_u64(&(&sqrt_n % fbp.p)).unwrap_or(0) as i64;
            for &root in &[fbp.root1, fbp.root2] {
                let mut x0 = (root as i64 - sqrt_mod) % p;
                if x0 < 0 {
                    x0 += p;
                }
                let mut x = x0;
                while x - p >= -m {
                    x -= p;
                }
                while x < -m {
                    x += p;
                }
                while x <= m {
                    scores[(x + m) as usize] += fbp.log_score;
                    x += p;
                    ops += 1;
                    if ops >= params.operation_budget {
                        return Err(QsError::BudgetExhausted);
                    }
                }
            }
        }
        for idx in 0..width {
            if scores[idx] < thr || relations.len() >= params.max_relations {
                continue;
            }
            let x = idx as i64 - m;
            let a_int = bi(&sqrt_n) + x;
            if a_int <= BigInt::zero() {
                continue;
            }
            let a = a_int.to_biguint().unwrap();
            let q = a_int.pow(2) - bi(n);
            if q.is_zero() {
                let g = gcd(&a, n);
                if !g.is_one() && &g != n {
                    return Ok(QsOutcome {
                        factor: g,
                        operations: ops,
                    });
                }
                continue;
            }
            let id = a.to_str_radix(10);
            if seen.contains(&id) {
                continue;
            }
            if let Some(exp) = exact_smooth(&q, &fb, &mut ops, params.operation_budget)? {
                if let Some(full) = exact_factorization(&q, &fb) {
                    seen.insert(id);
                    relations.push((a, exp));
                    full_factors.push(full);
                }
            }
            if ops >= params.operation_budget {
                return Err(QsError::BudgetExhausted);
            }
        }
    }
    if relations.len() < 2 {
        return Err(QsError::NoFactor);
    }
    let ncols = fb.len() + 1;
    let mut matrix = Gf2Matrix::new(ncols).map_err(|e| QsError::LinAlg(e.to_string()))?;
    for (_, exp) in &relations {
        let mut row = BitRow::zeros(ncols).map_err(|e| QsError::LinAlg(e.to_string()))?;
        for (c, &e) in exp.iter().enumerate() {
            if e & 1 == 1 {
                row.set(c);
            }
        }
        matrix
            .push_row(row)
            .map_err(|e| QsError::LinAlg(e.to_string()))?;
    }
    let deps = matrix
        .find_dependencies(params.max_dependencies)
        .map_err(|e| QsError::LinAlg(e.to_string()))?;
    for dep in deps {
        ops += 10;
        if ops >= params.operation_budget {
            return Err(QsError::BudgetExhausted);
        }
        let mut parity = vec![0u8; ncols];
        for &ri in &dep {
            for (c, &e) in relations[ri].1.iter().enumerate() {
                parity[c] ^= e & 1;
            }
        }
        if parity.iter().any(|&b| b != 0) {
            continue;
        }
        let mut x = BigUint::one();
        for &ri in &dep {
            x = (&x * &relations[ri].0) % n;
        }
        let mut total = vec![0u32; fb.len()];
        for &ri in &dep {
            for (i, &e) in full_factors[ri].1.iter().enumerate() {
                total[i] += e;
            }
        }
        if total.iter().any(|e| e % 2 != 0) {
            continue;
        }
        let mut y = BigUint::one();
        for (i, &e) in total.iter().enumerate() {
            let p = BigUint::from(fb[i].p);
            for _ in 0..(e / 2) {
                y = (&y * &p) % n;
            }
        }
        let xmy = if x >= y { &x - &y } else { &y - &x };
        let g1 = gcd(&xmy, n);
        if !g1.is_one() && &g1 != n && (n % &g1).is_zero() {
            return Ok(QsOutcome {
                factor: g1,
                operations: ops,
            });
        }
        let g2 = gcd(&(&x + &y), n);
        if !g2.is_one() && &g2 != n && (n % &g2).is_zero() {
            return Ok(QsOutcome {
                factor: g2,
                operations: ops,
            });
        }
    }
    Err(QsError::NoFactor)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legendre_basic() {
        assert_eq!(legendre(&BigUint::from(2u32), 7), 1);
        assert_eq!(legendre(&BigUint::from(3u32), 7), -1);
    }
    #[test]
    fn tonelli_shanks_cases() {
        let r = tonelli_shanks(&BigUint::from(2u32), 7).unwrap();
        assert_eq!((r * r) % 7, 2);
    }
    #[test]
    fn factor_base_selection() {
        let fb = build_factor_base(&BigUint::from(10403u32), 50).unwrap();
        assert!(fb.iter().any(|p| p.p == 2));
    }
    #[test]
    fn qs_factors_known_semiprime() {
        let n = BigUint::from(10403u32);
        let p = QsParams {
            factor_base_bound: 30,
            sieve_interval: 2000,
            max_relations: 80,
            operation_budget: 2_000_000,
            max_dependencies: 16,
        };
        let out = quadratic_sieve(&n, &p).expect("QS");
        assert_eq!(&n % &out.factor, BigUint::from(0u32));
    }
    #[test]
    fn qs_deterministic() {
        let n = BigUint::from(2041u32);
        let p = QsParams {
            factor_base_bound: 40,
            sieve_interval: 3000,
            max_relations: 100,
            operation_budget: 2_000_000,
            max_dependencies: 16,
        };
        assert_eq!(
            quadratic_sieve(&n, &p).unwrap().factor,
            quadratic_sieve(&n, &p).unwrap().factor
        );
    }
    #[test]
    fn invalid_config() {
        assert!(QsParams {
            factor_base_bound: 1,
            ..Default::default()
        }
        .validate()
        .is_err());
    }
    #[test]
    fn budget_exhaustion() {
        let n = BigUint::from(10403u32);
        let p = QsParams {
            factor_base_bound: 20,
            sieve_interval: 5000,
            max_relations: 200,
            operation_budget: 5,
            max_dependencies: 4,
        };
        assert!(quadratic_sieve(&n, &p).is_err());
    }
}
