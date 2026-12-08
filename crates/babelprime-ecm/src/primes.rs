//! Prime generation and Stage-1 exponent.
use num_bigint::BigUint;
use num_traits::One;

/// Hard ceiling for sieve size to prevent OOM (aligned with DEFAULT_MAX_B1).
pub(crate) const SIEVE_LIMIT: u64 = 1_000_000;

pub(crate) fn stage1_exponent(b1: u64) -> BigUint {
    let mut k = BigUint::one();
    for p in primes_upto(b1.min(SIEVE_LIMIT)) {
        let mut pe = p;
        while pe.saturating_mul(p) <= b1 {
            pe = pe.saturating_mul(p);
        }
        k *= BigUint::from(pe);
    }
    k
}

/// Bounded sieve. `limit` is clamped to SIEVE_LIMIT.
pub(crate) fn primes_upto(limit: u64) -> Vec<u64> {
    let limit = limit.min(SIEVE_LIMIT);
    if limit < 2 {
        return vec![];
    }
    let mut is_prime = vec![true; (limit + 1) as usize];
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
    }
    (2..=limit).filter(|&i| is_prime[i as usize]).collect()
}

/// Incremental next-prime (no full list). Starts search strictly above `after`.
pub(crate) fn next_prime_after(after: u64) -> u64 {
    let mut c = after.saturating_add(1);
    if c < 2 {
        return 2;
    }
    if c == 2 {
        return 2;
    }
    if c.is_multiple_of(2) {
        c += 1;
    }
    loop {
        if is_prime_u64(c) {
            return c;
        }
        c = c.saturating_add(2);
        if c == 0 {
            return u64::MAX;
        }
    }
}

fn is_prime_u64(n: u64) -> bool {
    if n < 2 {
        return false;
    }
    if n == 2 || n == 3 {
        return true;
    }
    if n.is_multiple_of(2) || n.is_multiple_of(3) {
        return false;
    }
    let mut i = 5u64;
    while i.saturating_mul(i) <= n {
        if n.is_multiple_of(i) || n.is_multiple_of(i + 2) {
            return false;
        }
        i = i.saturating_add(6);
    }
    true
}
